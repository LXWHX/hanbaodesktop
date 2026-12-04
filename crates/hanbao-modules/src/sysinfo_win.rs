use base64::Engine as _;
use hanbao_core::{DiskVolumeDto, GpuEngineDto, ProcMetricDto};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Wdk::Graphics::Direct3D::*;
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
use windows::Win32::Foundation::{CloseHandle, FILETIME, LUID};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::Performance::*;
use windows::Win32::System::Power::{CallNtPowerInformation, ProcessorInformation};
use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    GetActiveProcessorCount, GetSystemTimes, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL};

const MB: u64 = 1024 * 1024;
const GB_F64: f64 = 1024.0 * 1024.0 * 1024.0;
const ICON_CACHE_LIMIT: usize = 128;

type Interfaces = HashMap<u64, [u64; 2]>;

#[derive(Debug, Default)]
pub struct WinPerfSample {
    pub cpu_percent: Option<f32>,
    pub cpu_cores: Vec<f32>,
    pub cpu_freq_ghz: Option<f32>,
    pub cpu_kernel_percent: Option<f32>,
    pub mem_used_mb: Option<u64>,
    pub mem_total_mb: Option<u64>,
    pub mem_apps_mb: u64,
    pub mem_kernel_mb: u64,
    pub mem_cache_mb: u64,
    pub mem_free_mb: u64,
    pub gpu_percent: Option<f32>,
    pub gpu_name: String,
    pub gpu_temp_c: Option<f32>,
    pub gpu_vram_used_mb: Option<u64>,
    pub gpu_vram_total_mb: Option<u64>,
    pub gpu_shared_used_mb: Option<u64>,
    pub gpu_shared_total_mb: Option<u64>,
    pub gpu_engines: Vec<GpuEngineDto>,
    pub disk_read_kbps: f64,
    pub disk_write_kbps: f64,
    pub disk_active_percent: Option<f32>,
    pub disk_volumes: Vec<DiskVolumeDto>,
    pub net_rx_kbps: Option<f64>,
    pub net_tx_kbps: Option<f64>,
    pub net_link_speed_bps: Option<u64>,
    pub net_total_rx_bytes: Option<u64>,
    pub net_total_tx_bytes: Option<u64>,
    pub procs_refreshed: bool,
    pub top_cpu_procs: Vec<ProcMetricDto>,
    pub top_mem_procs: Vec<ProcMetricDto>,
    pub top_io_procs: Vec<ProcMetricDto>,
}

#[derive(Default)]
pub struct WinPerfSampler {
    cpu: Option<[u64; 2]>,
    cores: Option<Vec<[i64; 3]>>,
    max_mhz: Option<Option<f32>>,
    net: Option<(Instant, Interfaces)>,
    counters: Option<PdhCounters>,
    gpu: Option<GpuSampler>,
    gpu_retry: Option<Instant>,
    processes: Option<(Instant, HashMap<(usize, i64), (i64, u64)>)>,
    process_buffer: Vec<u64>,
    volumes: Option<(Instant, Vec<DiskVolumeDto>)>,
    icon_cache: HashMap<String, (Option<String>, u64)>,
    icon_gen: u64,
}

impl WinPerfSampler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sample(&mut self, now: Instant, refresh_procs: bool) -> WinPerfSample {
        let mut out = WinPerfSample::default();

        // CPU total via GetSystemTimes
        let times = cpu_times();
        out.cpu_percent = self.cpu.zip(times).and_then(|(prev, cur)| cpu_load(prev, cur));
        self.cpu = times;

        // Per-core + kernel% via NtQuerySystemInformation(8)
        let cores = core_times();
        if let (Some(prev), Some(cur)) = (&self.cores, &cores) {
            if prev.len() == cur.len() {
                let (loads, kernel) = core_loads(prev, cur);
                out.cpu_cores = loads;
                out.cpu_kernel_percent = kernel;
            }
        }
        self.cores = cores;

        // PDH counters (disk R/W, idle%, cpu perf%, free+zero mem)
        if self.counters.is_none() {
            self.counters = PdhCounters::open();
        }
        let mut free_bytes: Option<u64> = None;
        if let Some(counters) = &self.counters {
            let [read, write, idle, perf, free] = counters.read();
            if let Some(r) = read {
                out.disk_read_kbps = (r as f64) / 1024.0;
            }
            if let Some(w) = write {
                out.disk_write_kbps = (w as f64) / 1024.0;
            }
            out.disk_active_percent = idle.map(|v| (100.0 - v).clamp(0.0, 100.0));
            let max = *self.max_mhz.get_or_insert_with(max_mhz);
            out.cpu_freq_ghz = max
                .zip(perf)
                .map(|(mhz, pct)| (mhz * pct / 100.0) / 1000.0)
                .filter(|v| *v > 0.0);
            free_bytes = free.map(|b| b as u64);
        }

        // Memory + breakdown
        let mut mem = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if unsafe { GlobalMemoryStatusEx(&mut mem) }.is_ok() {
            let total_bytes = mem.ullTotalPhys;
            let used_bytes = total_bytes.saturating_sub(mem.ullAvailPhys);
            out.mem_used_mb = Some(used_bytes / MB);
            out.mem_total_mb = Some(total_bytes / MB);

            let (mut cache_bytes, mut kernel_bytes) = (None, None);
            let mut pinfo = PERFORMANCE_INFORMATION {
                cb: size_of::<PERFORMANCE_INFORMATION>() as u32,
                ..Default::default()
            };
            if unsafe { GetPerformanceInfo(&mut pinfo, pinfo.cb) }.is_ok() {
                let page = pinfo.PageSize as u64;
                cache_bytes = Some(pinfo.SystemCache as u64 * page);
                kernel_bytes = Some(pinfo.KernelNonpaged as u64 * page);
            }
            let (apps, kernel, cache, free) =
                compute_memory_breakdown_mb(used_bytes, total_bytes, kernel_bytes, cache_bytes, free_bytes);
            out.mem_apps_mb = apps;
            out.mem_kernel_mb = kernel;
            out.mem_cache_mb = cache;
            out.mem_free_mb = free;
        }

        // GPU via DXGI + D3DKMT + PDH GPU Engine
        if self.gpu.is_none() && self.gpu_retry.is_none_or(|t| now >= t) {
            self.gpu = GpuSampler::open();
            self.gpu_retry = Some(now + Duration::from_secs(30));
        }
        if let Some(gpu) = &mut self.gpu {
            if !gpu.read(now, &mut out) {
                self.gpu = None;
            }
        }

        // Network via GetIfTable2
        let next_if = interfaces();
        if let (Some((prev_at, prev)), Some((cur, _))) = (&self.net, &next_if) {
            let secs = now.duration_since(*prev_at).as_secs_f64();
            let [rx, tx] = net_rates(prev, cur, secs);
            out.net_rx_kbps = rx.map(|b| (b as f64) / 1024.0);
            out.net_tx_kbps = tx.map(|b| (b as f64) / 1024.0);
        }
        if let Some((cur, speed)) = &next_if {
            out.net_link_speed_bps = (*speed > 0).then_some(*speed);
            let totals = cur
                .values()
                .fold([0u64, 0u64], |acc, v| [acc[0].saturating_add(v[0]), acc[1].saturating_add(v[1])]);
            out.net_total_rx_bytes = Some(totals[0]);
            out.net_total_tx_bytes = Some(totals[1]);
        }
        self.net = next_if.map(|(map, _)| (now, map));

        // Volumes (refresh every 15s)
        if self
            .volumes
            .as_ref()
            .is_none_or(|(at, _)| now.duration_since(*at) >= Duration::from_secs(15))
        {
            self.volumes = Some((now, read_volumes()));
        }
        out.disk_volumes = self
            .volumes
            .as_ref()
            .map(|(_, v)| v.clone())
            .unwrap_or_default();

        // Merged processes + icons
        if refresh_procs {
            out.procs_refreshed = true;
            self.sample_processes(now, &mut out);
        }

        out
    }

    fn sample_processes(&mut self, now: Instant, out: &mut WinPerfSample) {
        let Some(table) = process_table(&mut self.process_buffer) else {
            return;
        };
        let threads = logical_processors()
            .or_else(|| self.cores.as_ref().map(|c| c.len()))
            .unwrap_or(1)
            .max(1) as f64;
        let elapsed = self
            .processes
            .as_ref()
            .map(|(at, _)| now.duration_since(*at).as_secs_f64());

        struct AggProc {
            name: String,
            cpu_percent: f32,
            memory_bytes: u64,
            io_bps: f64,
            top_pid: usize,
            top_mem: u64,
        }

        let mut merged: HashMap<String, AggProc> = HashMap::new();
        let mut next_times = HashMap::with_capacity(table.len());

        for entry in table {
            let (cpu, io_bps) = match (&self.processes, elapsed) {
                (Some((_, prev)), Some(secs)) if secs > 0.0 && secs <= 12.0 => {
                    match prev.get(&(entry.pid, entry.created)) {
                        Some((prev_cpu, prev_io)) => (
                            entry
                                .cpu
                                .checked_sub(*prev_cpu)
                                .map_or(0.0, |ticks| {
                                    (ticks as f64 / (secs * 1e7 * threads) * 100.0).min(100.0) as f32
                                }),
                            entry
                                .io
                                .checked_sub(*prev_io)
                                .map_or(0.0, |bytes| bytes as f64 / secs),
                        ),
                        None => (0.0, 0.0),
                    }
                }
                _ => (0.0, 0.0),
            };
            next_times.insert((entry.pid, entry.created), (entry.cpu, entry.io));
            if entry.name.is_empty() {
                continue;
            }
            let key = entry.name.to_ascii_lowercase();
            let item = merged.entry(key).or_insert_with(|| AggProc {
                name: entry.name.clone(),
                cpu_percent: 0.0,
                memory_bytes: 0,
                io_bps: 0.0,
                top_pid: entry.pid,
                top_mem: entry.memory,
            });
            item.cpu_percent = (item.cpu_percent + cpu).min(100.0);
            item.memory_bytes = item.memory_bytes.saturating_add(entry.memory);
            item.io_bps += io_bps;
            if item.top_pid == 0 || entry.memory > item.top_mem {
                item.top_pid = entry.pid;
                item.top_mem = entry.memory;
            }
        }

        let warm = elapsed.is_some();
        self.processes = Some((now, next_times));

        let mut list: Vec<(AggProc, usize)> = merged
            .into_values()
            .map(|p| {
                let pid = p.top_pid;
                (p, pid)
            })
            .collect();

        // Top 10 Memory
        list.sort_by(|a, b| b.0.memory_bytes.cmp(&a.0.memory_bytes));
        out.top_mem_procs = list
            .iter()
            .take(10)
            .map(|(p, pid)| ProcMetricDto {
                name: p.name.clone(),
                cpu_percent: p.cpu_percent,
                memory_mb: p.memory_bytes / MB,
                io_kbps: p.io_bps / 1024.0,
                icon_data_url: self.cached_icon(&p.name, *pid),
            })
            .collect();

        if warm {
            // Top 5 Disk I/O
            list.sort_by(|a, b| b.0.io_bps.total_cmp(&a.0.io_bps));
            out.top_io_procs = list
                .iter()
                .filter(|(p, _)| p.io_bps >= 512.0)
                .take(5)
                .map(|(p, pid)| ProcMetricDto {
                    name: p.name.clone(),
                    cpu_percent: p.cpu_percent,
                    memory_mb: p.memory_bytes / MB,
                    io_kbps: p.io_bps / 1024.0,
                    icon_data_url: self.cached_icon(&p.name, *pid),
                })
                .collect();

            // Top 10 CPU
            list.sort_by(|a, b| b.0.cpu_percent.total_cmp(&a.0.cpu_percent));
            out.top_cpu_procs = list
                .iter()
                .filter(|(p, _)| p.cpu_percent > 0.05)
                .take(10)
                .map(|(p, pid)| ProcMetricDto {
                    name: p.name.clone(),
                    cpu_percent: p.cpu_percent,
                    memory_mb: p.memory_bytes / MB,
                    io_kbps: p.io_bps / 1024.0,
                    icon_data_url: self.cached_icon(&p.name, *pid),
                })
                .collect();
        }
    }

    fn cached_icon(&mut self, name: &str, pid: usize) -> Option<String> {
        let key = name.to_ascii_lowercase();
        self.icon_gen = self.icon_gen.wrapping_add(1);
        let gen = self.icon_gen;
        if let Some((cached, last_gen)) = self.icon_cache.get_mut(&key) {
            *last_gen = gen;
            return cached.clone();
        }
        if self.icon_cache.len() >= ICON_CACHE_LIMIT {
            if let Some(oldest) = self
                .icon_cache
                .iter()
                .min_by_key(|(_, (_, g))| *g)
                .map(|(k, _)| k.clone())
            {
                self.icon_cache.remove(&oldest);
            }
        }
        let icon = extract_process_icon_data_url(pid);
        self.icon_cache.insert(key, (icon.clone(), gen));
        icon
    }
}

pub fn compute_memory_breakdown_mb(
    used_bytes: u64,
    total_bytes: u64,
    kernel_bytes: Option<u64>,
    cache_bytes: Option<u64>,
    free_bytes: Option<u64>,
) -> (u64, u64, u64, u64) {
    let used_mb = used_bytes / MB;
    let total_mb = total_bytes / MB;
    let kernel_mb = (kernel_bytes.unwrap_or(0) / MB).min(used_mb);
    let apps_mb = used_mb.saturating_sub(kernel_mb);
    let avail_mb = total_mb.saturating_sub(used_mb);
    let (cache_mb, free_mb) = match free_bytes {
        Some(f) => {
            let fm = (f / MB).min(avail_mb);
            (avail_mb.saturating_sub(fm), fm)
        }
        None => {
            let cm = (cache_bytes.unwrap_or(0) / MB).min(avail_mb);
            (cm, avail_mb.saturating_sub(cm))
        }
    };
    (apps_mb, kernel_mb, cache_mb, free_mb)
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorTimes {
    idle: i64,
    kernel: i64,
    user: i64,
    dpc: i64,
    interrupt: i64,
    count: u32,
}

fn core_times() -> Option<Vec<[i64; 3]>> {
    let mut buffer = vec![ProcessorTimes::default(); 256];
    let mut len = 0u32;
    let status = unsafe {
        NtQuerySystemInformation(
            SYSTEM_INFORMATION_CLASS(8),
            buffer.as_mut_ptr().cast(),
            (buffer.len() * size_of::<ProcessorTimes>()) as u32,
            &mut len,
        )
    };
    if status.0 < 0 {
        return None;
    }
    buffer.truncate(len as usize / size_of::<ProcessorTimes>());
    (!buffer.is_empty()).then(|| buffer.iter().map(|t| [t.idle, t.kernel, t.user]).collect())
}

fn core_loads(prev: &[[i64; 3]], cur: &[[i64; 3]]) -> (Vec<f32>, Option<f32>) {
    let (mut kernel_busy, mut all) = (0i64, 0i64);
    let loads = prev
        .iter()
        .zip(cur)
        .map(|(a, b)| {
            let idle = (b[0] - a[0]).max(0);
            let kernel = (b[1] - a[1]).max(0);
            let total = kernel + (b[2] - a[2]).max(0);
            kernel_busy += (kernel - idle).max(0);
            all += total;
            if total > 0 {
                (100.0 * (total - idle).max(0) as f64 / total as f64) as f32
            } else {
                0.0
            }
        })
        .collect();
    (
        loads,
        (all > 0).then(|| (100.0 * kernel_busy as f64 / all as f64) as f32),
    )
}

fn max_mhz() -> Option<f32> {
    let count = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .max(1)
        * 2;
    let mut info = vec![[0u32; 6]; count];
    let status = unsafe {
        CallNtPowerInformation(
            ProcessorInformation,
            None,
            0,
            Some(info.as_mut_ptr().cast()),
            (info.len() * size_of::<[u32; 6]>()) as u32,
        )
    };
    if status.0 < 0 {
        return None;
    }
    info.iter()
        .map(|p| p[1])
        .max()
        .filter(|m| *m > 0)
        .map(|m| m as f32)
}

fn extract_process_icon_data_url(pid: usize) -> Option<String> {
    if pid <= 4 {
        return None;
    }
    let path = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid as u32).ok()?;
        let mut name = [0u16; 1024];
        let mut length = name.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(name.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        result.ok()?;
        PathBuf::from(String::from_utf16_lossy(&name[..length as usize]))
    };
    shell_icon_png_data_url(&path)
}

fn shell_icon_png_data_url(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    const SIZE: i32 = 24;
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    let mut info = SHFILEINFOW::default();
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            Default::default(),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if ok == 0 || info.hIcon.is_invalid() {
        return None;
    }
    let hicon = info.hIcon;
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let rgba = unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            let _ = DestroyIcon(hicon);
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIZE,
                biHeight: -SIZE,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0);
        let mut out = None;
        if let Ok(bmp) = bmp {
            if !bits.is_null() {
                let n = (SIZE * SIZE) as usize;
                let dst = std::slice::from_raw_parts_mut(bits as *mut u8, n * 4);
                dst.fill(0);
                let old = SelectObject(dc, HGDIOBJ(bmp.0));
                let _ = DrawIconEx(dc, 0, 0, hicon, SIZE, SIZE, 0, None, DI_NORMAL);
                SelectObject(dc, old);
                let src = std::slice::from_raw_parts(bits as *const u8, n * 4);
                out = Some(src.to_vec());
            }
            let _ = DeleteObject(HGDIOBJ(bmp.0));
        }
        let _ = DeleteDC(dc);
        let _ = DestroyIcon(hicon);
        out
    }?;

    let mut pixels = rgba;
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
    }

    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, SIZE as u32, SIZE as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&pixels).ok()?;
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
    Some(format!("data:image/png;base64,{b64}"))
}

struct ProcessEntry {
    pid: usize,
    created: i64,
    cpu: i64,
    memory: u64,
    io: u64,
    name: String,
}

#[cfg(target_pointer_width = "64")]
fn process_table(buffer: &mut Vec<u64>) -> Option<Vec<ProcessEntry>> {
    const MISMATCH: i32 = 0xC000_0004_u32 as i32;
    if buffer.is_empty() {
        buffer.resize(64 * 1024, 0);
    }
    let mut len = 0u32;
    let mut done = false;
    for _ in 0..4 {
        let status = unsafe {
            NtQuerySystemInformation(
                SYSTEM_INFORMATION_CLASS(5),
                buffer.as_mut_ptr().cast(),
                (buffer.len() * 8) as u32,
                &mut len,
            )
        };
        if status.0 == MISMATCH {
            buffer.resize((len as usize / 8 + 8 * 1024).max(buffer.len() * 2), 0);
            continue;
        }
        if status.0 < 0 {
            return None;
        }
        done = true;
        break;
    }
    if !done {
        return None;
    }
    let bytes = unsafe {
        std::slice::from_raw_parts(
            buffer.as_ptr().cast::<u8>(),
            (len as usize).min(buffer.len() * 8),
        )
    };
    let read = |at: usize, offset: usize, width: usize| -> Option<u64> {
        let slice = bytes.get(at + offset..at + offset + width)?;
        let mut raw = [0u8; 8];
        raw[..width].copy_from_slice(slice);
        Some(u64::from_le_bytes(raw))
    };
    let mut entries = Vec::with_capacity(512);
    let mut at = 0usize;
    loop {
        let next = read(at, 0, 4)? as usize;
        let pid = read(at, 80, 8)? as usize;
        if pid != 0 {
            let chars = read(at, 56, 2)? as usize / 2;
            let pointer = read(at, 64, 8)? as usize as *const u16;
            let start = bytes.as_ptr() as usize;
            let inside =
                (pointer as usize) >= start && (pointer as usize) + chars * 2 <= start + bytes.len();
            let name = if !inside || chars == 0 {
                String::new()
            } else {
                String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(pointer, chars) })
            };
            let name = match name.len().checked_sub(4) {
                Some(cut)
                    if name
                        .get(cut..)
                        .is_some_and(|ext| ext.eq_ignore_ascii_case(".exe")) =>
                {
                    name[..cut].to_string()
                }
                _ => name,
            };
            entries.push(ProcessEntry {
                pid,
                created: read(at, 32, 8)? as i64,
                cpu: read(at, 40, 8)? as i64 + read(at, 48, 8)? as i64,
                memory: read(at, 8, 8)?,
                io: read(at, 0xE8, 8)? + read(at, 0xF0, 8)?,
                name,
            });
        }
        if next == 0 {
            break;
        }
        at += next;
    }
    Some(entries)
}

#[cfg(not(target_pointer_width = "64"))]
fn process_table(_: &mut Vec<u64>) -> Option<Vec<ProcessEntry>> {
    None
}

fn read_volumes() -> Vec<DiskVolumeDto> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .filter_map(|i| {
            let letter = (b'A' + i) as char;
            let root: Vec<u16> = format!("{letter}:\\").encode_utf16().chain([0]).collect();
            if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != 3 {
                return None;
            }
            let (mut total, mut free) = (0u64, 0u64);
            unsafe { GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), None, Some(&mut total), Some(&mut free)) }
                .ok()?;
            (total > 0).then(|| DiskVolumeDto {
                letter: letter.to_string(),
                used_gb: total.saturating_sub(free) as f64 / GB_F64,
                total_gb: total as f64 / GB_F64,
            })
        })
        .collect()
}

fn cpu_times() -> Option<[u64; 2]> {
    let (mut idle, mut kernel, mut user) = Default::default();
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    let ticks = |v: FILETIME| u64::from(v.dwHighDateTime) << 32 | u64::from(v.dwLowDateTime);
    Some([ticks(idle), ticks(kernel) + ticks(user)])
}

fn cpu_load(prev: [u64; 2], cur: [u64; 2]) -> Option<f32> {
    let total = cur[1].checked_sub(prev[1])?;
    let busy = total.checked_sub(cur[0].checked_sub(prev[0])?)?;
    (total > 0).then(|| (100.0 * busy as f32 / total as f32).clamp(0.0, 100.0))
}

fn logical_processors() -> Option<usize> {
    const ALL_PROCESSOR_GROUPS: u16 = 0xffff;
    let count = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
    (count > 0).then_some(count as usize)
}

fn interfaces() -> Option<(Interfaces, u64)> {
    let mut table = std::ptr::null_mut();
    unsafe { GetIfTable2(&mut table) }.ok().ok()?;
    let rows = unsafe {
        std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize)
    };
    let mut counters = HashMap::new();
    let mut speed = 0u64;
    for row in rows {
        if row.OperStatus == IfOperStatusUp
            && row.InterfaceAndOperStatusFlags._bitfield & 3 == 1
            && row.Type != 24
        {
            counters.insert(unsafe { row.InterfaceLuid.Value }, [row.InOctets, row.OutOctets]);
            if row.ReceiveLinkSpeed < u64::MAX {
                speed = speed.max(row.ReceiveLinkSpeed);
            }
        }
    }
    unsafe { FreeMibTable(table.cast()) };
    Some((counters, speed))
}

fn net_rates(prev: &Interfaces, cur: &Interfaces, secs: f64) -> [Option<f32>; 2] {
    if secs <= 0.0 || secs > 12.0 {
        return [None; 2];
    }
    std::array::from_fn(|i| {
        let mut changes = cur
            .iter()
            .filter_map(|(key, bytes)| bytes[i].checked_sub(prev.get(key)?[i]))
            .peekable();
        changes.peek()?;
        Some((changes.map(|n| n as f64).sum::<f64>() / secs) as f32)
    })
}

struct PdhCounters {
    query: isize,
    counters: [isize; 5],
}

impl PdhCounters {
    fn open() -> Option<Self> {
        let mut c = Self {
            query: 0,
            counters: [0; 5],
        };
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut c.query) } != 0 {
            return None;
        }
        let names = [
            w!("\\PhysicalDisk(_Total)\\Disk Read Bytes/sec"),
            w!("\\PhysicalDisk(_Total)\\Disk Write Bytes/sec"),
            w!("\\PhysicalDisk(_Total)\\% Idle Time"),
            w!("\\Processor Information(_Total)\\% Processor Performance"),
            w!("\\Memory\\Free & Zero Page List Bytes"),
        ];
        for (slot, name) in c.counters.iter_mut().zip(names) {
            unsafe { PdhAddEnglishCounterW(c.query, name, 0, slot) };
        }
        unsafe { PdhCollectQueryData(c.query) };
        Some(c)
    }

    fn read(&self) -> [Option<f32>; 5] {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return [None; 5];
        }
        self.counters.map(|c| {
            let mut v = PDH_FMT_COUNTERVALUE::default();
            if c == 0
                || unsafe { PdhGetFormattedCounterValue(c, PDH_FMT_DOUBLE, None, &mut v) } != 0
                || v.CStatus > 1
            {
                return None;
            }
            let rate = unsafe { v.Anonymous.doubleValue } as f32;
            (rate.is_finite() && rate >= 0.0).then_some(rate)
        })
    }
}

impl Drop for PdhCounters {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}

fn query_stat(
    luid: LUID,
    kind: D3DKMT_QUERYSTATISTICS_TYPE,
    index: u32,
) -> Option<D3DKMT_QUERYSTATISTICS_RESULT> {
    let mut q = D3DKMT_QUERYSTATISTICS {
        Type: kind,
        AdapterLuid: luid,
        ..Default::default()
    };
    if kind == D3DKMT_QUERYSTATISTICS_NODE {
        q.Anonymous.QueryNode.NodeId = index;
    }
    if kind == D3DKMT_QUERYSTATISTICS_SEGMENT {
        q.Anonymous.QuerySegment.SegmentId = index;
    }
    unsafe { D3DKMTQueryStatistics(&raw mut q) }
        .is_ok()
        .then_some(q.QueryResult)
}

fn engine_active(luid: LUID) -> bool {
    let Some(info) = query_stat(luid, D3DKMT_QUERYSTATISTICS_ADAPTER, 0) else {
        return false;
    };
    let nodes = unsafe { info.AdapterInformation.NodeCount };
    (0..nodes).any(|i| {
        query_stat(luid, D3DKMT_QUERYSTATISTICS_NODE, i)
            .is_some_and(|r| unsafe { r.NodeInformation.GlobalInformation.RunningTime } > 0)
    })
}

fn luid_key(luid: LUID) -> String {
    format!("luid_0x{:08x}_0x{:08x}", luid.HighPart as u32, luid.LowPart)
}

fn engine_counter_luids() -> Option<HashSet<String>> {
    let path = w!("\\GPU Engine(*)\\Running Time");
    let mut len = 0u32;
    let status = unsafe { PdhExpandWildCardPathW(PCWSTR::null(), path, PWSTR::null(), &mut len, 0) };
    if (status != PDH_MORE_DATA && status != 0) || len == 0 {
        return None;
    }
    let mut buffer = vec![0u16; len as usize + 2];
    len = buffer.len() as u32;
    if unsafe { PdhExpandWildCardPathW(PCWSTR::null(), path, PWSTR(buffer.as_mut_ptr()), &mut len, 0) }
        != 0
    {
        return None;
    }
    let luids: HashSet<String> = buffer
        .split(|&c| c == 0)
        .filter_map(|p| {
            let p = String::from_utf16_lossy(p).to_ascii_lowercase();
            let start = p.find("luid_0x")?;
            p.get(start..start + "luid_0x00000000_0x00000000".len())
                .map(str::to_string)
        })
        .collect();
    (!luids.is_empty()).then_some(luids)
}

struct EngineCounter {
    query: isize,
    counter: isize,
    luid: String,
    buffer: Vec<u64>,
}

impl EngineCounter {
    fn open(luid: LUID) -> Option<Self> {
        let mut c = Self {
            query: 0,
            counter: 0,
            luid: luid_key(luid),
            buffer: Vec::new(),
        };
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut c.query) } != 0 {
            return None;
        }
        if unsafe {
            PdhAddEnglishCounterW(
                c.query,
                w!("\\GPU Engine(*)\\Utilization Percentage"),
                0,
                &mut c.counter,
            )
        } != 0
        {
            return None;
        }
        unsafe { PdhCollectQueryData(c.query) };
        Some(c)
    }

    fn samples(&mut self) -> Option<Vec<(String, f64)>> {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        let (mut bytes, mut count) = (0u32, 0u32);
        let status = unsafe {
            PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None)
        };
        if status != PDH_MORE_DATA || bytes == 0 {
            return None;
        }
        self.buffer.resize((bytes as usize).div_ceil(8), 0);
        let items = self
            .buffer
            .as_mut_ptr()
            .cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        if unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                Some(items),
            )
        } != 0
        {
            return None;
        }
        let items = unsafe { std::slice::from_raw_parts(items, count as usize) };
        Some(
            items
                .iter()
                .filter(|i| i.FmtValue.CStatus <= 1)
                .filter_map(|i| {
                    Some((
                        unsafe { i.szName.to_string() }.ok()?,
                        unsafe { i.FmtValue.Anonymous.doubleValue },
                    ))
                })
                .collect(),
        )
    }

    fn read(&mut self) -> Option<(f32, Vec<GpuEngineDto>)> {
        let samples = self.samples()?;
        engine_loads(samples.iter().map(|(n, v)| (n.as_str(), *v)), &self.luid)
    }
}

impl Drop for EngineCounter {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}

fn engine_kind(engtype: &str) -> Option<&'static str> {
    match engtype {
        "3d" => Some("3D"),
        "videodecode" => Some("视频解码"),
        "videoencode" => Some("视频编码"),
        "videoprocessing" => Some("视频处理"),
        "copy" => Some("复制"),
        t if t.starts_with("compute") => Some("计算"),
        _ => None,
    }
}

fn engine_loads<'a>(
    samples: impl Iterator<Item = (&'a str, f64)>,
    luid: &str,
) -> Option<(f32, Vec<GpuEngineDto>)> {
    let mut engines: BTreeMap<(u32, u32), (String, f64)> = BTreeMap::new();
    for (name, value) in samples {
        let name = name.to_ascii_lowercase();
        let Some(rest) = name.find(luid).map(|i| &name[i + luid.len()..]) else {
            continue;
        };
        let mut parts = rest.trim_start_matches('_').split('_');
        let (Some("phys"), Some(phys), Some("eng"), Some(eng), Some("engtype")) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            continue;
        };
        let (Ok(phys), Ok(eng)) = (phys.parse::<u32>(), eng.parse::<u32>()) else {
            continue;
        };
        let engtype = parts.collect::<Vec<_>>().join("_");
        let entry = engines.entry((phys, eng)).or_insert_with(|| (engtype, 0.0));
        if value.is_finite() && value > 0.0 {
            entry.1 += value;
        }
    }
    if engines.is_empty() {
        return None;
    }
    let mut kinds: Vec<GpuEngineDto> = Vec::new();
    let mut total = 0.0f32;
    for (engtype, load) in engines.values() {
        let load = load.clamp(0.0, 100.0) as f32;
        total = total.max(load);
        let Some(kind) = engine_kind(engtype) else {
            continue;
        };
        match kinds.iter_mut().find(|k| k.name == kind) {
            Some(existing) => existing.percent = existing.percent.max(load),
            None => kinds.push(GpuEngineDto {
                name: kind.to_string(),
                percent: load,
            }),
        }
    }
    Some((total, kinds))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct GpuCandidate {
    dedicated: u64,
    counters: bool,
    active: bool,
    outputs: bool,
}

fn pick_gpu(candidates: &[GpuCandidate]) -> Option<usize> {
    (0..candidates.len()).max_by_key(|&i| {
        let c = &candidates[i];
        (c.dedicated, c.counters, c.active, c.outputs, std::cmp::Reverse(i))
    })
}

struct GpuSampler {
    luid: LUID,
    handle: Option<u32>,
    nodes: u32,
    segments: u32,
    capacity: u64,
    shared: u64,
    engines: Vec<Option<&'static str>>,
    name: String,
    previous: Option<(Instant, Vec<i64>)>,
    counter: Option<EngineCounter>,
}

impl GpuSampler {
    fn open() -> Option<Self> {
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
        let adapters: Vec<(DXGI_ADAPTER_DESC1, bool)> = (0..)
            .map_while(|i| unsafe { factory.EnumAdapters1(i) }.ok())
            .filter_map(|a| {
                Some((
                    unsafe { a.GetDesc1() }.ok()?,
                    unsafe { a.EnumOutputs(0) }.is_ok(),
                ))
            })
            .filter(|(d, _)| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
            .collect();
        let counted = engine_counter_luids();
        let candidates: Vec<GpuCandidate> = adapters
            .iter()
            .map(|(d, outputs)| GpuCandidate {
                dedicated: d.DedicatedVideoMemory as u64,
                counters: counted
                    .as_ref()
                    .is_none_or(|luids| luids.contains(&luid_key(d.AdapterLuid))),
                active: engine_active(d.AdapterLuid),
                outputs: *outputs,
            })
            .collect();
        let chosen = pick_gpu(&candidates)?;
        let desc = adapters[chosen].0;
        let name = String::from_utf16_lossy(
            &desc.Description[..desc
                .Description
                .iter()
                .position(|&n| n == 0)
                .unwrap_or(desc.Description.len())],
        );
        let mut gpu = Self {
            luid: desc.AdapterLuid,
            handle: None,
            nodes: 0,
            segments: 0,
            capacity: desc.DedicatedVideoMemory as u64,
            shared: desc.SharedSystemMemory as u64,
            engines: Vec::new(),
            name,
            previous: None,
            counter: EngineCounter::open(desc.AdapterLuid),
        };
        let info = unsafe { gpu.stat(D3DKMT_QUERYSTATISTICS_ADAPTER, 0)?.AdapterInformation };
        gpu.nodes = info.NodeCount;
        gpu.segments = info.NbSegments;
        let mut open = D3DKMT_OPENADAPTERFROMLUID {
            AdapterLuid: gpu.luid,
            hAdapter: 0,
        };
        if unsafe { D3DKMTOpenAdapterFromLuid(&mut open) }.is_ok() {
            gpu.handle = Some(open.hAdapter);
            gpu.engines = (0..gpu.nodes).map(|i| gpu.engine(i)).collect();
        }
        Some(gpu)
    }

    fn engine(&self, node: u32) -> Option<&'static str> {
        let mut meta = D3DKMT_NODEMETADATA {
            NodeOrdinalAndAdapterIndex: node,
            ..Default::default()
        };
        let mut q = D3DKMT_QUERYADAPTERINFO {
            hAdapter: self.handle?,
            Type: KMTQAITYPE_NODEMETADATA,
            pPrivateDriverData: (&raw mut meta).cast(),
            PrivateDriverDataSize: size_of_val(&meta) as u32,
        };
        unsafe { D3DKMTQueryAdapterInfo(&mut q) }.is_ok().then_some(())?;
        let (kind, name) = (meta.NodeData.EngineType, meta.NodeData.FriendlyName);
        let friendly = String::from_utf16_lossy(
            &name[..name.iter().position(|&n| n == 0).unwrap_or(name.len())],
        );
        match kind {
            DXGK_ENGINE_TYPE_3D => Some("3D"),
            DXGK_ENGINE_TYPE_VIDEO_DECODE => Some("视频解码"),
            DXGK_ENGINE_TYPE_VIDEO_ENCODE => Some("视频编码"),
            DXGK_ENGINE_TYPE_VIDEO_PROCESSING => Some("视频处理"),
            DXGK_ENGINE_TYPE_COPY => Some("复制"),
            DXGK_ENGINE_TYPE_OTHER if friendly.to_lowercase().starts_with("compute") => {
                Some("计算")
            }
            _ => None,
        }
    }

    fn stat(
        &self,
        kind: D3DKMT_QUERYSTATISTICS_TYPE,
        index: u32,
    ) -> Option<D3DKMT_QUERYSTATISTICS_RESULT> {
        query_stat(self.luid, kind, index)
    }

    fn read(&mut self, now: Instant, out: &mut WinPerfSample) -> bool {
        let times: Option<Vec<i64>> = (0..self.nodes)
            .map(|i| {
                Some(unsafe {
                    self.stat(D3DKMT_QUERYSTATISTICS_NODE, i)?
                        .NodeInformation
                        .GlobalInformation
                        .RunningTime
                })
            })
            .collect();
        let Some(times) = times else {
            return false;
        };
        if let Some((at, prev)) = &self.previous {
            let interval = now.duration_since(*at).as_secs_f64();
            if interval > 0.0 && interval <= 12.0 {
                let loads: Vec<Option<f32>> = times
                    .iter()
                    .zip(prev)
                    .map(|(a, b)| {
                        a.checked_sub(*b)
                            .filter(|n| *n >= 0)
                            .map(|ticks| (ticks as f64 / (1e5 * interval)).clamp(0.0, 100.0) as f32)
                    })
                    .collect();
                out.gpu_percent = loads.iter().flatten().copied().reduce(f32::max);
                for (load, kind) in loads.iter().zip(&self.engines) {
                    let (Some(load), Some(kind)) = (load, kind) else {
                        continue;
                    };
                    match out.gpu_engines.iter_mut().find(|k| k.name == *kind) {
                        Some(existing) => existing.percent = existing.percent.max(*load),
                        None => out.gpu_engines.push(GpuEngineDto {
                            name: (*kind).to_string(),
                            percent: *load,
                        }),
                    }
                }
            }
        }
        self.previous = Some((now, times));
        if let Some((total, kinds)) = self.counter.as_mut().and_then(EngineCounter::read) {
            out.gpu_percent = Some(total);
            out.gpu_engines = kinds;
        }
        out.gpu_name = self.name.clone();

        if self.capacity > 0 {
            let used = (0..self.segments)
                .map(|i| Some(unsafe { self.stat(D3DKMT_QUERYSTATISTICS_SEGMENT, i)?.SegmentInformation }))
                .try_fold(0u64, |total, seg| {
                    let s = seg?;
                    Some(total + if s.Aperture == 0 { s.BytesResident } else { 0 })
                });
            out.gpu_vram_used_mb = used.map(|b| b / MB);
            out.gpu_vram_total_mb = Some(self.capacity / MB);
        }
        if self.shared > 0 {
            let used = (0..self.segments)
                .map(|i| Some(unsafe { self.stat(D3DKMT_QUERYSTATISTICS_SEGMENT, i)?.SegmentInformation }))
                .try_fold(0u64, |total, seg| {
                    let s = seg?;
                    Some(total + if s.Aperture != 0 { s.BytesResident } else { 0 })
                });
            out.gpu_shared_used_mb = used.map(|b| b / MB);
            out.gpu_shared_total_mb = Some(self.shared / MB);
        }
        if let Some(handle) = self.handle {
            let mut perf = D3DKMT_ADAPTER_PERFDATA::default();
            let mut q = D3DKMT_QUERYADAPTERINFO {
                hAdapter: handle,
                Type: KMTQAITYPE_ADAPTERPERFDATA,
                pPrivateDriverData: (&raw mut perf).cast(),
                PrivateDriverDataSize: size_of_val(&perf) as u32,
            };
            if unsafe { D3DKMTQueryAdapterInfo(&mut q) }.is_ok()
                && (1..1300).contains(&perf.Temperature)
            {
                out.gpu_temp_c = Some(perf.Temperature as f32 / 10.0);
            }
        }
        true
    }
}

impl Drop for GpuSampler {
    fn drop(&mut self) {
        if let Some(h) = self.handle {
            let _ = unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: h }) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_breakdown_sums_match_used_and_available() {
        let gb = 1024 * MB;
        for (free, cache) in [
            (Some(gb), Some(9 * gb)),
            (Some(20 * gb), None),
            (None, Some(9 * gb)),
            (None, Some(gb)),
            (Some(0), None),
        ] {
            let (apps, kernel, c, f) =
                compute_memory_breakdown_mb(12 * gb, 16 * gb, Some(gb), cache, free);
            assert_eq!(apps + kernel, 12 * 1024);
            assert_eq!(c + f, 4 * 1024);
        }
    }

    #[test]
    fn core_loads_computes_per_core_and_kernel_percent() {
        let (cores, kernel) = core_loads(&[[0, 0, 0], [0, 0, 0]], &[[50, 80, 20], [100, 100, 0]]);
        assert_eq!(cores, vec![50.0, 0.0]);
        assert_eq!(kernel, Some(15.0));
    }

    #[test]
    fn engine_loads_parses_and_sums_per_engine() {
        let luid = "luid_0x00000000_0x00010375";
        let samples = [
            ("pid_100_luid_0x00000000_0x00010375_phys_0_eng_0_engtype_3D", 50.0),
            ("pid_200_luid_0x00000000_0x00010375_phys_0_eng_0_engtype_3D", 31.0),
            ("pid_200_luid_0x00000000_0x00010375_phys_0_eng_1_engtype_VideoDecode", 10.5),
            ("pid_300_luid_0x00000000_0x00010375_phys_0_eng_2_engtype_Copy", 2.0),
            ("pid_300_luid_0x00000000_0x00010375_phys_0_eng_5_engtype_Compute_0", 0.0),
            ("pid_100_luid_0x00000000_0x0001c4b0_phys_0_eng_0_engtype_3D", 99.0),
        ];
        let (total, kinds) = engine_loads(samples.into_iter(), luid).unwrap();
        assert_eq!(total, 81.0);
        assert_eq!(
            kinds,
            vec![
                GpuEngineDto { name: "3D".into(), percent: 81.0 },
                GpuEngineDto { name: "视频解码".into(), percent: 10.5 },
                GpuEngineDto { name: "复制".into(), percent: 2.0 },
                GpuEngineDto { name: "计算".into(), percent: 0.0 },
            ]
        );
    }

    #[test]
    fn pick_gpu_prefers_dedicated_and_active_counters() {
        let card = |dedicated: u64, active: bool, outputs: bool| GpuCandidate {
            dedicated,
            counters: true,
            active,
            outputs,
        };
        let copy = |dedicated: u64| GpuCandidate {
            dedicated,
            counters: false,
            active: true,
            outputs: false,
        };
        assert_eq!(
            pick_gpu(&[copy(128), copy(128), card(128, true, false)]),
            Some(2)
        );
        assert_eq!(
            pick_gpu(&[card(128, true, true), card(4096, false, false)]),
            Some(1)
        );
        assert_eq!(pick_gpu(&[]), None);
    }

    #[test]
    fn live_sampler_smoke_test() {
        let mut sampler = WinPerfSampler::new();
        let _ = sampler.sample(Instant::now(), true);
        std::thread::sleep(Duration::from_millis(350));
        let second = sampler.sample(Instant::now(), true);
        assert!(second.cpu_percent.is_some());
        assert!(second.mem_total_mb.is_some_and(|t| t > 0));
        assert!(!second.disk_volumes.is_empty());
        assert!(!second.top_mem_procs.is_empty());
    }
}

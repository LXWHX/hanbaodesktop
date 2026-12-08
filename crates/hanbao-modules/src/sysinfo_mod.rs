use crate::registry::{BoxModuleFuture, Module, ModuleContext};
#[cfg(not(windows))]
use hanbao_core::{DiskVolumeDto, GpuEngineDto};
use hanbao_core::{ModuleCategory, ModuleManifest, ProcMetricDto, SysinfoPayload};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
#[cfg(not(windows))]
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate};
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, Networks, RefreshKind, System};
use tokio_util::sync::CancellationToken;
use tracing::info;

const HISTORY_LEN: usize = 60;

pub struct SysinfoModule;

impl SysinfoModule {
    pub fn new() -> Self {
        Self
    }
}

impl Default for SysinfoModule {
    fn default() -> Self {
        Self::new()
    }
}

fn push_bounded<T>(deque: &mut VecDeque<T>, val: T, max_len: usize) {
    if deque.len() >= max_len {
        deque.pop_front();
    }
    deque.push_back(val);
}

impl Module for SysinfoModule {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: "sysinfo".to_string(),
            name: "系统性能监控".to_string(),
            description: "采集 CPU / GPU / 内存 / 磁盘 / 网络与进程排行，并在高负载时触发汉堡工作状态"
                .to_string(),
            category: ModuleCategory::System,
            icon: "activity".to_string(),
            default_enabled: false,
            requires_permissions: vec![],
            phase: "Phase 0".to_string(),
            coming_soon: false,
            overhead_hint: "2s 采样 · < 0.2% CPU".to_string(),
        }
    }

    fn start(
        &self,
        settings: serde_json::Value,
        ctx: Arc<ModuleContext>,
        cancel: CancellationToken,
    ) -> BoxModuleFuture {
        let interval_ms = settings
            .get("interval_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(2000)
            .clamp(500, 10_000);

        Box::pin(async move {
            let mut sys = System::new_with_specifics(
                RefreshKind::nothing()
                    .with_cpu(CpuRefreshKind::everything())
                    .with_memory(MemoryRefreshKind::everything()),
            );
            sys.refresh_cpu_usage();
            let mut networks = Networks::new_with_refreshed_list();

            #[cfg(windows)]
            let mut win_sampler = crate::sysinfo_win::WinPerfSampler::new();

            let mut cpu_history: VecDeque<f32> = VecDeque::with_capacity(HISTORY_LEN);
            let mut mem_history: VecDeque<f32> = VecDeque::with_capacity(HISTORY_LEN);
            let mut gpu_history: VecDeque<f32> = VecDeque::with_capacity(HISTORY_LEN);
            let mut disk_read_history: VecDeque<f64> = VecDeque::with_capacity(HISTORY_LEN);
            let mut disk_write_history: VecDeque<f64> = VecDeque::with_capacity(HISTORY_LEN);
            let mut net_history: VecDeque<f64> = VecDeque::with_capacity(HISTORY_LEN);
            let mut net_rx_history: VecDeque<f64> = VecDeque::with_capacity(HISTORY_LEN);
            let mut net_tx_history: VecDeque<f64> = VecDeque::with_capacity(HISTORY_LEN);
            let mut core_peak_window: VecDeque<(Instant, Vec<f32>)> = VecDeque::with_capacity(16);

            let mut top_cpu_procs: Vec<ProcMetricDto> = Vec::new();
            let mut top_mem_procs: Vec<ProcMetricDto> = Vec::new();
            let mut top_io_procs: Vec<ProcMetricDto> = Vec::new();
            let mut tick_count: u64 = 0;
            let mut high_mem_ticks: u32 = 0;

            let mut ticker = tokio::time::interval(Duration::from_millis(interval_ms));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            info!("sysinfo sampling loop started ({} ms)", interval_ms);
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => {
                        info!("sysinfo sampling loop stopped");
                        break;
                    }
                    _ = ticker.tick() => {
                        tick_count += 1;
                        let now = Instant::now();
                        let refresh_procs = tick_count == 1 || tick_count % 2 == 0;

                        #[cfg(windows)]
                        let win_sample = win_sampler.sample(now, refresh_procs);

                        sys.refresh_cpu_usage();
                        sys.refresh_memory();
                        networks.refresh(true);

                        let fallback_cpu = sys.global_cpu_usage().clamp(0.0, 100.0);
                        let fallback_cores: Vec<f32> = sys
                            .cpus()
                            .iter()
                            .map(|c| c.cpu_usage().clamp(0.0, 100.0))
                            .collect();
                        #[cfg(not(windows))]
                        let core_count = fallback_cores.len().max(1) as f32;

                        let fallback_total_mb = sys.total_memory() / (1024 * 1024);
                        let fallback_used_mb = sys.used_memory() / (1024 * 1024);

                        let mut rx_bytes = 0u64;
                        let mut tx_bytes = 0u64;
                        for (_name, data) in &networks {
                            rx_bytes = rx_bytes.saturating_add(data.received());
                            tx_bytes = tx_bytes.saturating_add(data.transmitted());
                        }
                        let secs = (interval_ms as f64 / 1000.0).max(0.2);
                        let fallback_rx_kbps = (rx_bytes as f64 / 1024.0) / secs;
                        let fallback_tx_kbps = (tx_bytes as f64 / 1024.0) / secs;

                        #[cfg(windows)]
                        let (
                            cpu,
                            cpu_cores,
                            cpu_freq_ghz,
                            cpu_kernel_percent,
                            used_mb,
                            total_mb,
                            mem_apps_mb,
                            mem_kernel_mb,
                            mem_cache_mb,
                            mem_free_mb,
                            gpu_percent,
                            gpu_name,
                            gpu_temp_c,
                            gpu_vram_used_mb,
                            gpu_vram_total_mb,
                            gpu_shared_used_mb,
                            gpu_shared_total_mb,
                            gpu_engines,
                            disk_read_kbps,
                            disk_write_kbps,
                            disk_active_percent,
                            disk_volumes,
                            net_rx_kbps,
                            net_tx_kbps,
                            net_link_speed_bps,
                            net_total_rx_bytes,
                            net_total_tx_bytes,
                        ) = {
                            let cpu = win_sample.cpu_percent.unwrap_or(fallback_cpu).clamp(0.0, 100.0);
                            let cpu_cores = if win_sample.cpu_cores.is_empty() {
                                fallback_cores
                            } else {
                                win_sample.cpu_cores
                            };
                            let total_mb = win_sample.mem_total_mb.unwrap_or(fallback_total_mb);
                            let used_mb = win_sample.mem_used_mb.unwrap_or(fallback_used_mb);
                            if win_sample.procs_refreshed {
                                if !win_sample.top_mem_procs.is_empty() {
                                    top_mem_procs = win_sample.top_mem_procs;
                                }
                                if !win_sample.top_cpu_procs.is_empty() {
                                    top_cpu_procs = win_sample.top_cpu_procs;
                                }
                                top_io_procs = win_sample.top_io_procs;
                            }
                            (
                                cpu,
                                cpu_cores,
                                win_sample.cpu_freq_ghz,
                                win_sample.cpu_kernel_percent,
                                used_mb,
                                total_mb,
                                win_sample.mem_apps_mb,
                                win_sample.mem_kernel_mb,
                                win_sample.mem_cache_mb,
                                win_sample.mem_free_mb,
                                win_sample.gpu_percent,
                                win_sample.gpu_name,
                                win_sample.gpu_temp_c,
                                win_sample.gpu_vram_used_mb,
                                win_sample.gpu_vram_total_mb,
                                win_sample.gpu_shared_used_mb,
                                win_sample.gpu_shared_total_mb,
                                win_sample.gpu_engines,
                                win_sample.disk_read_kbps,
                                win_sample.disk_write_kbps,
                                win_sample.disk_active_percent,
                                win_sample.disk_volumes,
                                win_sample.net_rx_kbps.unwrap_or(fallback_rx_kbps),
                                win_sample.net_tx_kbps.unwrap_or(fallback_tx_kbps),
                                win_sample.net_link_speed_bps,
                                win_sample.net_total_rx_bytes,
                                win_sample.net_total_tx_bytes,
                            )
                        };

                        #[cfg(not(windows))]
                        let (
                            cpu,
                            cpu_cores,
                            cpu_freq_ghz,
                            cpu_kernel_percent,
                            used_mb,
                            total_mb,
                            mem_apps_mb,
                            mem_kernel_mb,
                            mem_cache_mb,
                            mem_free_mb,
                            gpu_percent,
                            gpu_name,
                            gpu_temp_c,
                            gpu_vram_used_mb,
                            gpu_vram_total_mb,
                            gpu_shared_used_mb,
                            gpu_shared_total_mb,
                            gpu_engines,
                            disk_read_kbps,
                            disk_write_kbps,
                            disk_active_percent,
                            disk_volumes,
                            net_rx_kbps,
                            net_tx_kbps,
                            net_link_speed_bps,
                            net_total_rx_bytes,
                            net_total_tx_bytes,
                        ) = {
                            if refresh_procs {
                                sys.refresh_processes_specifics(
                                    ProcessesToUpdate::All,
                                    true,
                                    ProcessRefreshKind::nothing().with_cpu().with_memory(),
                                );
                                let mut procs: Vec<ProcMetricDto> = sys
                                    .processes()
                                    .values()
                                    .filter(|p| p.pid().as_u32() != 0)
                                    .map(|p| ProcMetricDto {
                                        name: p.name().to_string_lossy().to_string(),
                                        cpu_percent: (p.cpu_usage() / core_count).clamp(0.0, 100.0),
                                        memory_mb: p.memory() / (1024 * 1024),
                                        io_kbps: 0.0,
                                        icon_data_url: None,
                                    })
                                    .collect();
                                procs.sort_by(|a, b| {
                                    b.cpu_percent
                                        .partial_cmp(&a.cpu_percent)
                                        .unwrap_or(std::cmp::Ordering::Equal)
                                });
                                top_cpu_procs = procs.iter().take(10).cloned().collect();
                                procs.sort_by(|a, b| b.memory_mb.cmp(&a.memory_mb));
                                top_mem_procs = procs.into_iter().take(10).collect();
                            }
                            let _ = &mut top_io_procs;
                            (
                                fallback_cpu,
                                fallback_cores,
                                None::<f32>,
                                None::<f32>,
                                fallback_used_mb,
                                fallback_total_mb,
                                fallback_used_mb,
                                0u64,
                                0u64,
                                fallback_total_mb.saturating_sub(fallback_used_mb),
                                None::<f32>,
                                String::new(),
                                None::<f32>,
                                None::<u64>,
                                None::<u64>,
                                None::<u64>,
                                None::<u64>,
                                Vec::<GpuEngineDto>::new(),
                                0.0f64,
                                0.0f64,
                                None::<f32>,
                                Vec::<DiskVolumeDto>::new(),
                                fallback_rx_kbps,
                                fallback_tx_kbps,
                                None::<u64>,
                                None::<u64>,
                                None::<u64>,
                            )
                        };

                        let mem_pct = if total_mb > 0 {
                            ((used_mb as f64 / total_mb as f64) * 100.0).clamp(0.0, 100.0) as f32
                        } else {
                            0.0
                        };

                        // 10s rolling per-core peaks
                        core_peak_window.push_back((now, cpu_cores.clone()));
                        while core_peak_window
                            .front()
                            .is_some_and(|(at, _)| now.saturating_duration_since(*at) > Duration::from_secs(10))
                        {
                            core_peak_window.pop_front();
                        }
                        let mut cpu_cores_peak = cpu_cores.clone();
                        for (_, sample_cores) in &core_peak_window {
                            if sample_cores.len() == cpu_cores_peak.len() {
                                for (p, &v) in cpu_cores_peak.iter_mut().zip(sample_cores.iter()) {
                                    *p = p.max(v);
                                }
                            }
                        }

                        push_bounded(&mut cpu_history, cpu, HISTORY_LEN);
                        push_bounded(&mut mem_history, mem_pct, HISTORY_LEN);
                        if let Some(gpu) = gpu_percent {
                            push_bounded(&mut gpu_history, gpu.clamp(0.0, 100.0), HISTORY_LEN);
                        }
                        push_bounded(&mut disk_read_history, disk_read_kbps, HISTORY_LEN);
                        push_bounded(&mut disk_write_history, disk_write_kbps, HISTORY_LEN);
                        push_bounded(&mut net_rx_history, net_rx_kbps, HISTORY_LEN);
                        push_bounded(&mut net_tx_history, net_tx_kbps, HISTORY_LEN);
                        push_bounded(&mut net_history, net_rx_kbps + net_tx_kbps, HISTORY_LEN);

                        let timestamp_ms = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0);

                        let payload = SysinfoPayload {
                            cpu_percent: cpu,
                            memory_used_mb: used_mb,
                            memory_total_mb: total_mb,
                            memory_percent: mem_pct,
                            timestamp_ms,
                            cpu_cores,
                            cpu_cores_peak,
                            cpu_freq_ghz,
                            cpu_kernel_percent,
                            cpu_history: cpu_history.iter().copied().collect(),
                            mem_history: mem_history.iter().copied().collect(),
                            mem_apps_mb,
                            mem_kernel_mb,
                            mem_cache_mb,
                            mem_free_mb,
                            gpu_percent,
                            gpu_name,
                            gpu_temp_c,
                            gpu_vram_used_mb,
                            gpu_vram_total_mb,
                            gpu_shared_used_mb,
                            gpu_shared_total_mb,
                            gpu_engines,
                            gpu_history: gpu_history.iter().copied().collect(),
                            disk_read_kbps,
                            disk_write_kbps,
                            disk_active_percent,
                            disk_read_history: disk_read_history.iter().copied().collect(),
                            disk_write_history: disk_write_history.iter().copied().collect(),
                            disk_volumes,
                            net_rx_kbps,
                            net_tx_kbps,
                            net_history: net_history.iter().copied().collect(),
                            net_rx_history: net_rx_history.iter().copied().collect(),
                            net_tx_history: net_tx_history.iter().copied().collect(),
                            net_link_speed_bps,
                            net_total_rx_bytes,
                            net_total_tx_bytes,
                            top_cpu_procs: top_cpu_procs.clone(),
                            top_mem_procs: top_mem_procs.clone(),
                            top_io_procs: top_io_procs.clone(),
                        };
                        if let Ok(json) = serde_json::to_value(&payload) {
                            ctx.emit_data("sysinfo", json);
                        }
                        ctx.feed_cpu_to_pet_mapper(cpu);
                        if mem_pct > 90.0 {
                            high_mem_ticks = high_mem_ticks.saturating_add(1);
                            if high_mem_ticks >= 5 {
                                ctx.trigger_pet_action_with_cd(
                                    "sysinfo_mem_sweat",
                                    "emote",
                                    Some("sweat"),
                                    None,
                                    60,
                                );
                            }
                        } else {
                            high_mem_ticks = 0;
                        }
                    }
                }
            }
        })
    }
}

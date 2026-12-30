use super::hid_win32::{HidDeviceInfo, HidHandle};
use super::types::{classify_device_kind, RawBatterySample};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const LOGITECH_VID: u16 = 0x046D;
const SWIDS: [u8; 6] = [0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F];
const F_ROOT: u16 = 0x0000;
const F_INFO: u16 = 0x0003;
const F_NAME: u16 = 0x0005;
const F_UNIFIED: u16 = 0x1004;
const F_STATUS: u16 = 0x1000;
const F_VOLTAGE: u16 = 0x1001;
const F_ADC: u16 = 0x1F20;

const ERR_OLD_PROTOCOL: u8 = 0x01;
const ERR_CONNECT_FAIL: u8 = 0x04;
const ERR_EMPTY_SLOT: u8 = 0x08;
const ERR_UNREACHABLE: u8 = 0x09;

const REG_BATTERY_CHARGE: u8 = 0x0D;
const REG_BATTERY_STATUS: u8 = 0x07;

const MAX_BATTERY_MV: u16 = 5000;
const ASLEEP_KEEP: Duration = Duration::from_secs(300);

const RECEIVER_PIDS: &[u16] = &[
    0xC548, // Bolt
    0xC52B, 0xC532, // Unifying
    0xC52F, 0xC518, 0xC51A, 0xC51B, 0xC521, 0xC525, 0xC526, // Nano
    0xC52E, 0xC531, 0xC534, 0xC535, 0xC537, // Nano/early Lightspeed
    0xC539, 0xC53A, 0xC53D, 0xC53F, 0xC541, 0xC543, 0xC545, 0xC547, // Lightspeed
    0xC54D, 0xC54F, // PRO X2 / PRO X3 Lightspeed
];

const PRO_X3_IDS: &[u16] = &[0xC54F, 0xC0A9];

const HEADSET_PIDS: &[(u16, &str)] = &[
    (0x0A66, "Logitech G533"),
    (0x0AC4, "Logitech G535"),
    (0x0A5C, "Logitech G633"),
    (0x0A89, "Logitech G635"),
    (0x0A5B, "Logitech G933"),
    (0x0A87, "Logitech G935"),
    (0x0AB5, "Logitech G733"),
    (0x0AFE, "Logitech G733"),
    (0x0B1F, "Logitech G733"),
    (0x0AA7, "Logitech G PRO"),
    (0x0AAA, "Logitech G PRO X"),
    (0x0ABA, "Logitech G PRO X"),
    (0x0AFB, "Logitech G PRO X 2"),
    (0x0AFC, "Logitech G PRO X 2"),
];

const VOLTAGE_CURVE: &[(u16, u8)] = &[
    (4186, 100),
    (4067, 90),
    (3989, 80),
    (3922, 70),
    (3859, 60),
    (3811, 50),
    (3778, 40),
    (3751, 30),
    (3717, 20),
    (3671, 10),
    (3646, 5),
    (3579, 2),
    (3500, 0),
];

const HEADSET_CURVE: &[(u16, u8)] = &[
    (4175, 100),
    (3817, 50),
    (3766, 30),
    (3730, 20),
    (3664, 5),
    (3310, 0),
];

#[derive(Debug, Clone)]
struct CachedReading {
    sample: RawBatterySample,
    seen_at: Instant,
}

pub struct LogitechProvider {
    swid_idx: usize,
    cached: HashMap<String, CachedReading>,
}

impl Default for LogitechProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl LogitechProvider {
    pub fn new() -> Self {
        Self {
            swid_idx: 0,
            cached: HashMap::new(),
        }
    }

    fn next_swid(&mut self) -> u8 {
        let s = SWIDS[self.swid_idx % SWIDS.len()];
        self.swid_idx = self.swid_idx.wrapping_add(1);
        s
    }

    pub fn probe(&mut self, hid_devices: &[HidDeviceInfo], abort: &AtomicBool) -> Vec<RawBatterySample> {
        let now = Instant::now();
        let mut live_ids = HashSet::new();
        let mut results = Vec::new();

        // Group relevant Logitech HID interfaces by (pid, physical/receiver bucket)
        let mut receivers_long: HashMap<u16, HidDeviceInfo> = HashMap::new();
        let mut receivers_short: HashMap<u16, HidDeviceInfo> = HashMap::new();
        let mut direct_long: HashMap<u16, HidDeviceInfo> = HashMap::new();
        let mut direct_short: HashMap<u16, HidDeviceInfo> = HashMap::new();
        let mut headsets: HashMap<u16, HidDeviceInfo> = HashMap::new();

        for dev in hid_devices {
            if dev.vendor_id != LOGITECH_VID {
                continue;
            }
            let pid = dev.product_id;
            let prod_lower = dev.product_string.to_ascii_lowercase();
            let is_receiver = RECEIVER_PIDS.contains(&pid) || prod_lower.contains("receiver");
            let is_headset = HEADSET_PIDS.iter().any(|(p, _)| *p == pid)
                || (dev.usage_page == 0xFF43 && dev.usage == 0x0202);

            if pid == 0x0AC4 && dev.usage_page == 0x000C && dev.usage == 0x0001 {
                headsets.entry(pid).or_insert_with(|| dev.clone());
                continue;
            }

            if is_headset && dev.usage_page == 0xFF43 && dev.usage == 0x0202 {
                headsets.entry(pid).or_insert_with(|| dev.clone());
                continue;
            }

            let is_long = (dev.usage_page == 0xFF00 && dev.usage == 0x0002)
                || (PRO_X3_IDS.contains(&pid) && dev.usage_page == 0xFF43 && dev.usage == 0x0302);
            let is_short = dev.usage_page == 0xFF00 && dev.usage == 0x0001;

            // Shared/unverified receiver PIDs (0xC53F, 0xC543) require strict HID++ report lengths
            // before probing to avoid sending Logitech packets to unrelated hardware.
            if matches!(pid, 0xC53F | 0xC543) {
                if dev.usage_page != 0xFF00 || dev.output_report_len < 7 || dev.input_report_len < 7 {
                    continue;
                }
            }

            if is_receiver {
                if is_long {
                    receivers_long.entry(pid).or_insert_with(|| dev.clone());
                } else if is_short {
                    receivers_short.entry(pid).or_insert_with(|| dev.clone());
                }
            } else if !dev.is_bluetooth {
                if is_long {
                    direct_long.entry(pid).or_insert_with(|| dev.clone());
                } else if is_short {
                    direct_short.entry(pid).or_insert_with(|| dev.clone());
                }
            }
        }

        // 1. Receivers (slots 1..=6)
        let mut rx_pids: HashSet<u16> = receivers_long.keys().copied().collect();
        rx_pids.extend(receivers_short.keys().copied());
        for pid in rx_pids {
            if abort.load(Ordering::Relaxed) {
                break;
            }
            let long_info = receivers_long.get(&pid);
            let short_info = receivers_short.get(&pid);
            let long_handle = long_info.and_then(|i| HidHandle::open_rw(&i.path));
            let short_handle = short_info.and_then(|i| HidHandle::open_rw(&i.path));

            for slot in 1..=6u8 {
                if abort.load(Ordering::Relaxed) {
                    break;
                }
                if let Some(sample) = self.query_slot(
                    pid,
                    slot,
                    long_info,
                    long_handle.as_ref(),
                    short_info,
                    short_handle.as_ref(),
                ) {
                    live_ids.insert(sample.id.clone());
                    // Clear stale reading when the slot's reported device changes.
                    if self
                        .cached
                        .get(&sample.id)
                        .is_some_and(|c| c.sample.name != sample.name)
                    {
                        self.cached.remove(&sample.id);
                    }
                    self.cached.insert(
                        sample.id.clone(),
                        CachedReading {
                            sample: sample.clone(),
                            seen_at: now,
                        },
                    );
                    results.push(sample);
                }
            }
        }

        // 2. Direct USB devices (slot 0xFF)
        let mut direct_pids: HashSet<u16> = direct_long.keys().copied().collect();
        direct_pids.extend(direct_short.keys().copied());
        for pid in direct_pids {
            if abort.load(Ordering::Relaxed) {
                break;
            }
            let long_info = direct_long.get(&pid);
            let short_info = direct_short.get(&pid);
            let long_handle = long_info.and_then(|i| HidHandle::open_rw(&i.path));
            let short_handle = short_info.and_then(|i| HidHandle::open_rw(&i.path));
            if let Some(sample) = self.query_slot(
                pid,
                0xFF,
                long_info,
                long_handle.as_ref(),
                short_info,
                short_handle.as_ref(),
            ) {
                live_ids.insert(sample.id.clone());
                self.cached.insert(
                    sample.id.clone(),
                    CachedReading {
                        sample: sample.clone(),
                        seen_at: now,
                    },
                );
                results.push(sample);
            }
        }

        // 3. Wireless headsets
        for (pid, info) in headsets {
            if abort.load(Ordering::Relaxed) {
                break;
            }
            let Some(handle) = HidHandle::open_rw(&info.path) else {
                continue;
            };
            let sample = if pid == 0x0AC4 && info.usage_page == 0x000C {
                self.query_g535_headset(pid, &info, &handle)
            } else {
                self.query_slot(pid, 0xFF, Some(&info), Some(&handle), None, None)
            };
            if let Some(sample) = sample {
                live_ids.insert(sample.id.clone());
                self.cached.insert(
                    sample.id.clone(),
                    CachedReading {
                        sample: sample.clone(),
                        seen_at: now,
                    },
                );
                results.push(sample);
            }
        }

        // Keep recently-seen asleep devices up to ASLEEP_KEEP
        self.cached.retain(|id, entry| {
            if live_ids.contains(id) {
                return true;
            }
            if now.duration_since(entry.seen_at) <= ASLEEP_KEEP {
                let mut stale = entry.sample.clone();
                stale.connected = true;
                results.push(stale);
                true
            } else {
                false
            }
        });

        results
    }

    fn query_g535_headset(
        &mut self,
        pid: u16,
        info: &HidDeviceInfo,
        handle: &HidHandle,
    ) -> Option<RawBatterySample> {
        let out_len = info.output_report_len.max(20);
        let in_len = info.input_report_len.max(20);
        let mut req = vec![0u8; out_len];
        req[0] = 0x11;
        req[1] = 0xFF;
        req[2] = 0x05; // sub-id
        req[3] = 0x0D; // charge register
        handle.drain_input(in_len, 4);
        if !handle.write_report(&req, 200) {
            return None;
        }
        let deadline = Instant::now() + Duration::from_millis(600);
        while Instant::now() < deadline {
            let Some(resp) = handle.read_report(in_len, 150) else {
                break;
            };
            if resp.len() >= 7 && resp[0] == 0x11 && resp[1] == 0xFF && resp[2] == 0x05 && resp[3] == 0x0D {
                if let Some((pct, charging)) = parse_headset_voltage(&resp) {
                    let name = headset_name(pid, &info.product_string);
                    return Some(RawBatterySample {
                        id: format!("logi:{:04X}:FF", pid),
                        name,
                        kind: "headphones".to_string(),
                        percent: pct,
                        charging,
                        connected: true,
                        source: "Logitech HID++".to_string(),
                        native_est_mins: None,
                        priority: 90,
                    });
                }
            }
        }
        None
    }

    fn query_slot(
        &mut self,
        pid: u16,
        slot: u8,
        long_info: Option<&HidDeviceInfo>,
        long_handle: Option<&HidHandle>,
        short_info: Option<&HidDeviceInfo>,
        short_handle: Option<&HidHandle>,
    ) -> Option<RawBatterySample> {
        if let (Some(info), Some(handle)) = (long_info, long_handle) {
            let out_len = info.output_report_len.max(20);
            let in_len = info.input_report_len.max(20);
            // Ping / find first supported battery feature
            let mut old_proto = false;
            for &feat in &[F_UNIFIED, F_STATUS, F_VOLTAGE, F_ADC] {
                match self.find_feature(handle, out_len, in_len, slot, feat) {
                    FeatureLookup::Found(idx) => {
                        let func = if feat == F_UNIFIED { 1 } else { 0 };
                        if let Some(params) = self.hidpp_request(handle, out_len, in_len, 0x11, slot, idx, func, &[]) {
                            if let Some((pct, charging)) = parse_battery(feat, params) {
                                let (name, dev_type) = self.read_name_and_type(handle, out_len, in_len, slot, pid, &info.product_string);
                                let unit_id = self.read_unit_id(handle, out_len, in_len, slot);
                                let id = unit_id
                                    .map(|u| format!("logi:{}", u))
                                    .unwrap_or_else(|| format!("logi:{:04X}:{:02X}", pid, slot));
                                let kind = dev_type
                                    .unwrap_or_else(|| classify_device_kind(&name).to_string());
                                return Some(RawBatterySample {
                                    id,
                                    name,
                                    kind,
                                    percent: pct,
                                    charging,
                                    connected: true,
                                    source: "Logitech HID++".to_string(),
                                    native_est_mins: None,
                                    priority: 95,
                                });
                            }
                        }
                    }
                    FeatureLookup::OldProtocol => {
                        old_proto = true;
                        break;
                    }
                    FeatureLookup::SlotEmptyOrOff => return None,
                    FeatureLookup::NotFound => continue,
                }
            }

            if old_proto {
                if let (Some(s_info), Some(s_handle)) = (short_info, short_handle) {
                    return self.query_hidpp10(pid, slot, s_info, s_handle);
                }
            }
        }

        if let (Some(s_info), Some(s_handle)) = (short_info, short_handle) {
            return self.query_hidpp10(pid, slot, s_info, s_handle);
        }

        None
    }

    fn query_hidpp10(
        &mut self,
        pid: u16,
        slot: u8,
        info: &HidDeviceInfo,
        handle: &HidHandle,
    ) -> Option<RawBatterySample> {
        let out_len = info.output_report_len.max(7);
        let in_len = info.input_report_len.max(7);
        // Try register 0x0D (battery charge)
        if let Some(params) = self.hidpp10_read_reg(handle, out_len, in_len, slot, REG_BATTERY_CHARGE) {
            let pct = params[0];
            if (1..=100).contains(&pct) {
                let charging = matches!(params.get(2).copied().unwrap_or(0), 0x50 | 0x90);
                let name = if pid == 0xC525 {
                    "Logitech MX Revolution".to_string()
                } else if !info.product_string.is_empty() && !info.product_string.to_ascii_lowercase().contains("receiver") {
                    info.product_string.clone()
                } else {
                    format!("Logitech 设备 ({:02X})", slot)
                };
                return Some(RawBatterySample {
                    id: format!("logi10:{:04X}:{:02X}", pid, slot),
                    kind: classify_device_kind(&name).to_string(),
                    name,
                    percent: pct,
                    charging,
                    connected: true,
                    source: "Logitech HID++ 1.0".to_string(),
                    native_est_mins: None,
                    priority: 90,
                });
            }
        }
        // Fallback register 0x07 (battery status levels)
        if let Some(params) = self.hidpp10_read_reg(handle, out_len, in_len, slot, REG_BATTERY_STATUS) {
            let pct = match params[0] {
                7 => Some(90),
                5 => Some(50),
                3 => Some(20),
                1 => Some(5),
                _ => None,
            };
            if let Some(pct) = pct {
                let charging = matches!(params.get(1).copied().unwrap_or(0), 0x21 | 0x22);
                let name = if pid == 0xC525 {
                    "Logitech MX Revolution".to_string()
                } else {
                    format!("Logitech 设备 ({:02X})", slot)
                };
                return Some(RawBatterySample {
                    id: format!("logi10:{:04X}:{:02X}", pid, slot),
                    kind: classify_device_kind(&name).to_string(),
                    name,
                    percent: pct,
                    charging,
                    connected: true,
                    source: "Logitech HID++ 1.0".to_string(),
                    native_est_mins: None,
                    priority: 88,
                });
            }
        }
        None
    }

    fn hidpp10_read_reg(
        &self,
        handle: &HidHandle,
        out_len: usize,
        in_len: usize,
        slot: u8,
        reg: u8,
    ) -> Option<[u8; 3]> {
        let mut req = vec![0u8; out_len];
        req[0] = 0x10;
        req[1] = slot;
        req[2] = 0x81;
        req[3] = reg;
        handle.drain_input(in_len, 4);
        if !handle.write_report(&req, 200) {
            return None;
        }
        let deadline = Instant::now() + Duration::from_millis(450);
        while Instant::now() < deadline {
            let Some(resp) = handle.read_report(in_len, 120) else {
                break;
            };
            if resp.len() >= 7 && resp[1] == slot && resp[2] == 0x81 && resp[3] == reg {
                return Some([resp[4], resp[5], resp[6]]);
            }
        }
        None
    }

    fn find_feature(
        &mut self,
        handle: &HidHandle,
        out_len: usize,
        in_len: usize,
        slot: u8,
        feature_id: u16,
    ) -> FeatureLookup {
        let hi = (feature_id >> 8) as u8;
        let lo = (feature_id & 0xFF) as u8;
        let swid = self.next_swid();
        let mut req = vec![0u8; out_len];
        req[0] = 0x11;
        req[1] = slot;
        req[2] = (F_ROOT >> 8) as u8;
        req[3] = swid;
        req[4] = hi;
        req[5] = lo;
        handle.drain_input(in_len, 4);
        if !handle.write_report(&req, 200) {
            return FeatureLookup::SlotEmptyOrOff;
        }
        let deadline = Instant::now() + Duration::from_millis(550);
        while Instant::now() < deadline {
            let Some(resp) = handle.read_report(in_len, 140) else {
                break;
            };
            if resp.len() < 6 || resp[1] != slot {
                continue;
            }
            // Error reply
            if (resp[0] == 0x10 && resp[2] == 0x8F && resp[4] == swid)
                || (resp[0] == 0x11 && resp[2] == 0xFF && resp[4] == swid)
            {
                return match resp[5] {
                    ERR_OLD_PROTOCOL => FeatureLookup::OldProtocol,
                    ERR_EMPTY_SLOT | ERR_UNREACHABLE | ERR_CONNECT_FAIL => FeatureLookup::SlotEmptyOrOff,
                    _ => FeatureLookup::NotFound,
                };
            }
            if resp[0] == 0x11 && resp[2] == 0x00 && resp[3] == swid {
                let idx = resp[4];
                if idx == 0 {
                    return FeatureLookup::NotFound;
                }
                return FeatureLookup::Found(idx);
            }
        }
        FeatureLookup::NotFound
    }

    fn hidpp_request(
        &mut self,
        handle: &HidHandle,
        out_len: usize,
        in_len: usize,
        report_id: u8,
        slot: u8,
        feature_idx: u8,
        function_id: u8,
        params: &[u8],
    ) -> Option<Vec<u8>> {
        let swid = self.next_swid();
        let fn_swid = ((function_id & 0x0F) << 4) | (swid & 0x0F);
        let mut req = vec![0u8; out_len];
        req[0] = report_id;
        req[1] = slot;
        req[2] = feature_idx;
        req[3] = fn_swid;
        for (i, b) in params.iter().enumerate() {
            if 4 + i < req.len() {
                req[4 + i] = *b;
            }
        }
        handle.drain_input(in_len, 4);
        if !handle.write_report(&req, 200) {
            return None;
        }
        let deadline = Instant::now() + Duration::from_millis(550);
        while Instant::now() < deadline {
            let Some(resp) = handle.read_report(in_len, 140) else {
                break;
            };
            if resp.len() < 5 || resp[1] != slot {
                continue;
            }
            if (resp[0] == 0x10 && resp[2] == 0x8F && resp[3] == feature_idx && resp[4] == fn_swid)
                || (resp[0] == 0x11 && resp[2] == 0xFF && resp[3] == feature_idx && resp[4] == fn_swid)
            {
                return None;
            }
            if resp[0] == report_id && resp[2] == feature_idx && resp[3] == fn_swid {
                return Some(resp[4..].to_vec());
            }
        }
        None
    }

    fn read_name_and_type(
        &mut self,
        handle: &HidHandle,
        out_len: usize,
        in_len: usize,
        slot: u8,
        pid: u16,
        fallback_product: &str,
    ) -> (String, Option<String>) {
        if let FeatureLookup::Found(name_idx) = self.find_feature(handle, out_len, in_len, slot, F_NAME) {
            let len_opt = self
                .hidpp_request(handle, out_len, in_len, 0x11, slot, name_idx, 0, &[])
                .and_then(|p| p.first().copied())
                .map(|l| l.min(48) as usize);

            let dev_type = self
                .hidpp_request(handle, out_len, in_len, 0x11, slot, name_idx, 2, &[])
                .and_then(|p| p.first().copied())
                .and_then(|t| match t {
                    0 | 2 => Some("keyboard".to_string()),
                    3 | 4 | 5 => Some("mouse".to_string()),
                    _ => None,
                });

            if let Some(total_len) = len_opt.filter(|&l| l > 0) {
                let mut name_bytes = Vec::with_capacity(total_len);
                let mut offset = 0usize;
                while offset < total_len {
                    let Some(chunk) = self.hidpp_request(
                        handle,
                        out_len,
                        in_len,
                        0x11,
                        slot,
                        name_idx,
                        1,
                        &[offset as u8],
                    ) else {
                        break;
                    };
                    if chunk.is_empty() {
                        break;
                    }
                    let take = (total_len - offset).min(chunk.len());
                    name_bytes.extend_from_slice(&chunk[..take]);
                    offset += take;
                }
                let raw = String::from_utf8_lossy(&name_bytes)
                    .trim_matches(char::from(0))
                    .trim()
                    .to_string();
                if !raw.is_empty() {
                    let prefixed = if raw.to_ascii_lowercase().contains("logitech") {
                        raw
                    } else {
                        format!("Logitech {}", raw)
                    };
                    return (prefixed, dev_type);
                }
            }
        }
        (headset_name(pid, fallback_product), None)
    }

    fn read_unit_id(
        &mut self,
        handle: &HidHandle,
        out_len: usize,
        in_len: usize,
        slot: u8,
    ) -> Option<String> {
        let FeatureLookup::Found(info_idx) = self.find_feature(handle, out_len, in_len, slot, F_INFO) else {
            return None;
        };
        let p = self.hidpp_request(handle, out_len, in_len, 0x11, slot, info_idx, 0, &[])?;
        if p.len() < 5 {
            return None;
        }
        let unit = &p[1..5];
        if unit.iter().all(|&b| b == 0) {
            return None;
        }
        Some(unit.iter().map(|b| format!("{:02X}", b)).collect())
    }
}

enum FeatureLookup {
    Found(u8),
    NotFound,
    OldProtocol,
    SlotEmptyOrOff,
}

fn headset_name(pid: u16, fallback_product: &str) -> String {
    if let Some((_, name)) = HEADSET_PIDS.iter().find(|(p, _)| *p == pid) {
        return (*name).to_string();
    }
    if !fallback_product.trim().is_empty() && !fallback_product.to_ascii_lowercase().contains("receiver") {
        return fallback_product.trim().to_string();
    }
    format!("Logitech 设备 ({:04X})", pid)
}

pub fn voltage_to_percent(mv: u16) -> u8 {
    if mv >= VOLTAGE_CURVE[0].0 {
        return 100;
    }
    for pair in VOLTAGE_CURVE.windows(2) {
        let (hi_mv, hi_p) = pair[0];
        let (lo_mv, lo_p) = pair[1];
        if mv >= lo_mv {
            let ratio = (mv - lo_mv) as f32 / (hi_mv - lo_mv) as f32;
            return (lo_p as f32 + ratio * (hi_p - lo_p) as f32).round() as u8;
        }
    }
    0
}

pub fn headset_voltage_to_percent(mv: u16) -> u8 {
    if mv >= HEADSET_CURVE[0].0 {
        return 100;
    }
    for pair in HEADSET_CURVE.windows(2) {
        let (hi_mv, hi_p) = pair[0];
        let (lo_mv, lo_p) = pair[1];
        if mv >= lo_mv {
            let ratio = (mv - lo_mv) as f32 / (hi_mv - lo_mv) as f32;
            return (lo_p as f32 + ratio * (hi_p - lo_p) as f32).round() as u8;
        }
    }
    0
}

pub fn parse_headset_voltage(resp: &[u8]) -> Option<(u8, bool)> {
    if resp.len() < 7 {
        return None;
    }
    let mv = ((resp[4] as u16) << 8) | (resp[5] as u16);
    if !(2500..=MAX_BATTERY_MV).contains(&mv) {
        return None;
    }
    Some((headset_voltage_to_percent(mv), resp[6] == 0x03))
}

pub fn parse_battery(feature: u16, p: Vec<u8>) -> Option<(u8, bool)> {
    if p.len() < 3 {
        return None;
    }
    match feature {
        F_UNIFIED => {
            let charging = matches!(p[2], 1 | 2 | 3 | 4);
            if p[0] > 0 && p[0] <= 100 {
                return Some((p[0], charging));
            }
            if p[0] == 0 {
                let approx = match p[1] {
                    8 => Some(90),
                    4 => Some(50),
                    2 => Some(20),
                    1 => Some(5),
                    _ => None,
                }?;
                return Some((approx, charging));
            }
            None
        }
        F_STATUS => {
            if p[0] == 0 || p[0] > 100 {
                return None;
            }
            Some((p[0], matches!(p[2], 1 | 2 | 3 | 4)))
        }
        F_VOLTAGE | F_ADC => {
            if feature == F_ADC && (p[2] & 0x01) == 0 {
                return None;
            }
            let mv = ((p[0] as u16) << 8) | (p[1] as u16);
            if !(2500..=MAX_BATTERY_MV).contains(&mv) {
                return None;
            }
            let charging = if feature == F_VOLTAGE {
                (p[2] & 0x80) != 0
            } else {
                (p[2] & 0x02) != 0
            };
            Some((voltage_to_percent(mv), charging))
        }
        _ => None,
    }
}

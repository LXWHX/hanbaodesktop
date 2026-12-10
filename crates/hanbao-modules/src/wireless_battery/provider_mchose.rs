use super::hid_win32::{HidDeviceInfo, HidHandle};
use super::types::RawBatterySample;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const REALTEK_VID: u16 = 0x5253;
const NEW_VID: u16 = 0x3837;
const G7_VID: u16 = 0xA8A5;
const G7_PID: u16 = 0x2255;
const A5_VID: u16 = 0x2023;
const V9_PRO_VID: u16 = 0x291D;
const V9_PRO_PID: u16 = 0x385D;
const KB_VID: u16 = 0x41E4;
const K99_PID: u16 = 0x3033;

const CONFIG_PAGE: u16 = 0xFF01;
const SHORT_REPORT: u8 = 0x11;
const SHORT_LEN: usize = 20;
const LONG_REPORT: u8 = 0x12;
const LONG_LEN: usize = 64;
const CMD_STATUS: u8 = 0x06;

const HEADSET_DONGLE_PID: u16 = 0x6008;
const HEADSET_BODY_PID: u16 = 0x600A;
const X9_PID: u16 = 0x6045;
const X9_CABLE_PID: u16 = 0x6044;

const ASLEEP_KEEP: Duration = Duration::from_secs(300);

#[derive(Debug, Clone)]
struct CachedReading {
    sample: RawBatterySample,
    seen_at: Instant,
}

pub struct MchoseProvider {
    cached: HashMap<String, CachedReading>,
}

impl Default for MchoseProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl MchoseProvider {
    pub fn new() -> Self {
        Self {
            cached: HashMap::new(),
        }
    }

    pub fn probe(&mut self, hid_devices: &[HidDeviceInfo], abort: &AtomicBool) -> Vec<RawBatterySample> {
        let mut results: HashMap<String, RawBatterySample> = HashMap::new();
        let mut present_keys: HashSet<String> = HashSet::new();

        // Group relevant HID collections by (vid, pid)
        let mut groups: HashMap<(u16, u16), Vec<&HidDeviceInfo>> = HashMap::new();
        for dev in hid_devices {
            if matches!(
                dev.vendor_id,
                REALTEK_VID | NEW_VID | G7_VID | A5_VID | V9_PRO_VID | KB_VID
            ) {
                groups
                    .entry((dev.vendor_id, dev.product_id))
                    .or_default()
                    .push(dev);
            }
        }

        for ((vid, pid), cols) in &groups {
            if abort.load(Ordering::Relaxed) {
                break;
            }
            if *vid == NEW_VID && *pid == X9_CABLE_PID {
                // X9 on cable drops radio link and has no battery query; keep cached X9 reading if present.
                present_keys.insert(mchose_device_key(NEW_VID, X9_PID));
                continue;
            }
            if *vid == G7_VID && *pid != G7_PID {
                continue;
            }
            if *vid == A5_VID && !matches!(*pid, 0xF013 | 0xF015 | 0xF019) {
                continue;
            }
            if *vid == V9_PRO_VID && *pid != V9_PRO_PID {
                continue;
            }
            if *vid == KB_VID && !matches!(*pid, 0x2001 | 0x2004) {
                continue;
            }

            let product = cols
                .iter()
                .map(|c| c.product_string.trim())
                .find(|s| !s.is_empty())
                .unwrap_or("");

            if *vid == KB_VID {
                let key = format!("mchose_kb:{:04x}", pid);
                present_keys.insert(key.clone());
                let name = match *pid {
                    0x2001 => "MCHOSE K87",
                    0x2004 => "MCHOSE G98 Pro",
                    _ => product,
                };
                if let Some((level, charging)) = probe_kb_41e4(cols, abort) {
                    insert_preferring_charging(
                        &mut results,
                        RawBatterySample {
                            id: key,
                            name: name.to_string(),
                            kind: "keyboard".to_string(),
                            percent: level,
                            charging,
                            connected: true,
                            source: "MCHOSE HID".to_string(),
                            native_est_mins: None,
                            priority: 92,
                        },
                    );
                }
                continue;
            }

            if *vid == NEW_VID && *pid == K99_PID {
                let key = format!("mchose_k99:{:04x}", pid);
                present_keys.insert(key.clone());
                let name = if product.is_empty() {
                    "MCHOSE K99 V3 / G75 V2"
                } else {
                    product
                };
                if let Some((level, charging)) = probe_k99(cols, abort) {
                    insert_preferring_charging(
                        &mut results,
                        RawBatterySample {
                            id: key,
                            name: name.to_string(),
                            kind: "keyboard".to_string(),
                            percent: level,
                            charging,
                            connected: true,
                            source: "MCHOSE HID".to_string(),
                            native_est_mins: None,
                            priority: 92,
                        },
                    );
                }
                continue;
            }

            if *vid == V9_PRO_VID && *pid == V9_PRO_PID {
                let key = "mchose_v9:291d:385d".to_string();
                present_keys.insert(key.clone());
                let name = if product.is_empty() {
                    "MCHOSE V9 Pro"
                } else {
                    product
                };
                if let Some((Some(level), charging)) = probe_headset_55(cols, *pid, true, abort) {
                    insert_preferring_charging(
                        &mut results,
                        RawBatterySample {
                            id: key,
                            name: name.to_string(),
                            kind: "headphones".to_string(),
                            percent: level,
                            charging,
                            connected: true,
                            source: "MCHOSE HID".to_string(),
                            native_est_mins: None,
                            priority: 92,
                        },
                    );
                }
                continue;
            }

            let is_headset = *vid == NEW_VID
                && matches!(*pid, HEADSET_DONGLE_PID | HEADSET_BODY_PID | X9_PID);
            if *vid == NEW_VID
                && !is_headset
                && !matches!(*pid, 0x100A | 0x100B | 0x4018 | 0x1018)
            {
                continue;
            }

            let key = mchose_device_key(*vid, *pid);
            present_keys.insert(key.clone());

            let sample_res: Option<(u8, bool, String, &'static str)> = if *vid == G7_VID {
                probe_g7(cols, abort).map(|(lvl, chg)| {
                    let name = if product.is_empty() {
                        "MCHOSE G7".to_string()
                    } else {
                        product.to_string()
                    };
                    (lvl, chg, name, "mouse")
                })
            } else if *vid == A5_VID {
                probe_a5(cols, abort).map(|(lvl, chg)| {
                    let name = a5_display_name(*pid, product);
                    (lvl, chg, name, "mouse")
                })
            } else if is_headset {
                let only_65 = *pid == X9_PID;
                probe_headset_55(cols, *pid, only_65, abort).and_then(|(lvl_opt, chg)| {
                    let lvl = lvl_opt?;
                    let name = if product.is_empty() {
                        if *pid == X9_PID {
                            "MCHOSE X9".to_string()
                        } else {
                            "MCHOSE V9 Turbo+".to_string()
                        }
                    } else {
                        product.to_string()
                    };
                    Some((lvl, chg, name, "headphones"))
                })
            } else if *vid == NEW_VID && *pid == 0x1018 {
                probe_mc_0900(cols, abort).map(|(lvl, chg)| {
                    let name = if product.is_empty() {
                        "MCHOSE K7 V2 Ultra+".to_string()
                    } else {
                        product.to_string()
                    };
                    (lvl, chg, name, "mouse")
                })
            } else {
                // RealTek inverted 0x06 status protocol (0x5253 family + 0x3837 100A/100B/4018)
                probe_realtek(*vid, *pid, cols, abort).map(|(lvl, chg, model)| {
                    let name = if model == 0x0031 {
                        "MCHOSE M7 Ultra".to_string()
                    } else if !product.is_empty() {
                        product.to_string()
                    } else {
                        "MCHOSE Mouse".to_string()
                    };
                    (lvl, chg, name, "mouse")
                })
            };

            if let Some((percent, charging, name, kind)) = sample_res {
                insert_preferring_charging(
                    &mut results,
                    RawBatterySample {
                        id: key,
                        name,
                        kind: kind.to_string(),
                        percent,
                        charging,
                        connected: true,
                        source: "MCHOSE HID".to_string(),
                        native_est_mins: None,
                        priority: 92,
                    },
                );
            }
        }

        let now = Instant::now();
        for (key, sample) in &results {
            self.cached.insert(
                key.clone(),
                CachedReading {
                    sample: sample.clone(),
                    seen_at: now,
                },
            );
        }

        let mut out: Vec<RawBatterySample> = results.into_values().collect();
        self.cached.retain(|key, cached| {
            if out.iter().any(|s| &s.id == key) {
                return true;
            }
            if !present_keys.contains(key) || now.duration_since(cached.seen_at) >= ASLEEP_KEEP {
                return false;
            }
            let mut stale = cached.sample.clone();
            stale.connected = false;
            out.push(stale);
            true
        });

        out
    }
}

fn insert_preferring_charging(map: &mut HashMap<String, RawBatterySample>, sample: RawBatterySample) {
    match map.get(&sample.id) {
        Some(existing) if existing.charging && !sample.charging => {}
        _ => {
            map.insert(sample.id.clone(), sample);
        }
    }
}

pub fn mchose_device_key(vid: u16, pid: u16) -> String {
    if vid == REALTEK_VID {
        return "mchose:5253".to_string();
    }
    if pid == HEADSET_DONGLE_PID || pid == HEADSET_BODY_PID {
        return format!("mchose:{:04x}:{:04x}", vid, HEADSET_DONGLE_PID);
    }
    if pid == X9_PID {
        return format!("mchose:{:04x}:{:04x}", vid, X9_PID);
    }
    format!("mchose:{:04x}", vid)
}

fn a5_display_name(pid: u16, product: &str) -> String {
    if !product.is_empty() {
        return product.to_string();
    }
    match pid {
        0xF013 => "MCHOSE A5 Pro Max (1K)".to_string(),
        0xF015 => "MCHOSE A5 Pro Max (4K)".to_string(),
        0xF019 => "MCHOSE A5 Pro Max".to_string(),
        _ => "MCHOSE A5 Pro Max".to_string(),
    }
}

// ============================================================================
// 1. RealTek Inverted Feature Protocol (0x5253 family & 0x3837 100A/100B/4018)
// ============================================================================

pub fn make_realtek_request(cmd: u8, report_id: u8, payload_len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload_len + 1);
    out.push(report_id);
    for i in 0..payload_len {
        let b = if i == 0 { cmd } else { 0x00 };
        out.push(b ^ 0xFF);
    }
    out
}

pub fn parse_realtek_status(resp: &[u8]) -> Option<(u8, bool, u16)> {
    if resp.len() < 13 {
        return None;
    }
    if resp[0] != SHORT_REPORT && resp[0] != LONG_REPORT {
        return None;
    }
    if resp[1] != (CMD_STATUS ^ 0xFF) {
        return None;
    }
    let pay: Vec<u8> = resp[2..].iter().map(|b| b ^ 0xFF).collect();
    if pay.len() < 11 {
        return None;
    }
    let vid = u16::from_le_bytes([pay[0], pay[1]]);
    if vid != REALTEK_VID && vid != NEW_VID {
        return None;
    }
    let model = u16::from_le_bytes([pay[2], pay[3]]);
    let level = pay[9];
    let charge = pay[10];
    if level > 100 {
        return None;
    }
    Some((level, charge != 0, model))
}

fn probe_realtek(
    vid: u16,
    _pid: u16,
    cols: &[&HidDeviceInfo],
    abort: &AtomicBool,
) -> Option<(u8, bool, u16)> {
    let mut candidates: Vec<&HidDeviceInfo> = if vid == NEW_VID {
        cols.iter()
            .copied()
            .filter(|d| {
                d.interface_number.unwrap_or(2) == 2
                    && d.usage_page == CONFIG_PAGE
                    && d.usage == 0x0001
            })
            .collect()
    } else {
        cols.iter()
            .copied()
            .filter(|d| d.usage_page >= 0xFF00)
            .collect()
    };
    candidates.sort_by_key(|d| (d.usage_page != CONFIG_PAGE, d.usage != 0x0001));

    for dev in candidates {
        if abort.load(Ordering::Relaxed) {
            return None;
        }
        let Some(handle) = HidHandle::open_rw(&dev.path) else {
            continue;
        };
        for &(report, len) in &[(SHORT_REPORT, SHORT_LEN), (LONG_REPORT, LONG_LEN)] {
            let req = make_realtek_request(CMD_STATUS, report, len);
            for _attempt in 0..4 {
                if abort.load(Ordering::Relaxed) {
                    return None;
                }
                if !handle.set_feature(&req) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(85));
                if let Some(resp) = handle.get_feature(report, len + 1) {
                    if let Some(parsed) = parse_realtek_status(&resp) {
                        return Some(parsed);
                    }
                }
            }
        }
    }
    None
}

// ============================================================================
// 2. MCHOSE K7 V2 Ultra+ (0x3837:0x1018) 0x4D 0x0900
// ============================================================================

pub fn make_mc_request() -> Vec<u8> {
    let mut req = vec![0x4D, 0x01, 0x01, 0x00, 0x00, 0x09, 0x00, 0x00, 0x08];
    req.resize(64, 0);
    req
}

pub fn parse_mc_info(resp: &[u8]) -> Option<(u8, bool)> {
    if resp.len() < 10 || resp.len() > 64 {
        return None;
    }
    if &resp[0..3] != [0x4D, 0x01, 0x01] || &resp[4..6] != [0x00, 0x09] {
        return None;
    }
    let len = resp[3] as usize;
    let end = 8usize.checked_add(len)?;
    if len == 0 || end >= resp.len() {
        return None;
    }
    let xor = resp[2..end].iter().fold(0u8, |acc, &b| acc ^ b);
    if resp[end] != xor || resp[end + 1..].iter().any(|&b| b != 0) {
        return None;
    }
    let payload = &resp[8..end];
    if payload.len() < 13 || payload[0] == 0xFF || &payload[0..2] != [0x37, 0x38] {
        return None;
    }
    let charge = payload[11];
    let level = payload[12];
    if (charge != 0 && charge != 1) || level == 0 || level > 100 {
        return None;
    }
    Some((level, charge == 1))
}

fn probe_mc_0900(cols: &[&HidDeviceInfo], abort: &AtomicBool) -> Option<(u8, bool)> {
    let target = cols.iter().copied().find(|d| {
        d.interface_number.unwrap_or(2) == 2 && d.usage_page == CONFIG_PAGE && d.usage == 0x0001
    })?;
    let handle = HidHandle::open_rw(&target.path)?;
    let req = make_mc_request();
    let read_len = target.input_report_len.max(64);
    for _ in 0..3 {
        if abort.load(Ordering::Relaxed) {
            return None;
        }
        handle.drain_input(read_len, 4);
        if !handle.write_report(&req, 200) {
            return None;
        }
        for _ in 0..5 {
            let Some(resp) = handle.read_report(read_len, 150) else {
                break;
            };
            if let Some(parsed) = parse_mc_info(&resp) {
                return Some(parsed);
            }
        }
    }
    None
}

// ============================================================================
// 3. MCHOSE G7 (0xA8A5:0x2255)
// ============================================================================

pub fn make_g7_request() -> Vec<u8> {
    let mut req = vec![0x00, 0x55, 0x30, 0xA5, 0x0B, 0x2E, 0x01, 0x01, 0x01];
    req.resize(65, 0);
    req
}

pub fn parse_g7(resp: &[u8]) -> Option<(u8, bool)> {
    if resp.len() < 10 {
        return None;
    }
    let slice = if resp[0] == 0x00 && resp.len() >= 11 && &resp[1..3] == [0xAA, 0x30] {
        &resp[1..]
    } else if &resp[0..2] == [0xAA, 0x30] {
        resp
    } else {
        return None;
    };
    if slice.len() <= 9 {
        return None;
    }
    let level = slice[8];
    if level > 100 {
        return None;
    }
    Some((level, slice[9] != 0))
}

fn probe_g7(cols: &[&HidDeviceInfo], abort: &AtomicBool) -> Option<(u8, bool)> {
    let target = cols
        .iter()
        .copied()
        .find(|d| d.usage_page == CONFIG_PAGE && d.output_report_len >= 65)
        .or_else(|| cols.iter().copied().find(|d| d.usage_page == CONFIG_PAGE))?;
    let handle = HidHandle::open_rw(&target.path)?;
    let mut req = make_g7_request();
    if target.output_report_len > req.len() {
        req.resize(target.output_report_len, 0);
    }
    handle.drain_input(target.input_report_len.max(65), 4);
    if !handle.write_report(&req, 200) {
        return None;
    }
    let read_len = target.input_report_len.max(65);
    for _ in 0..16 {
        if abort.load(Ordering::Relaxed) {
            return None;
        }
        if let Some(resp) = handle.read_report(read_len, 30) {
            if let Some(parsed) = parse_g7(&resp) {
                return Some(parsed);
            }
        }
    }
    None
}

// ============================================================================
// 4. MCHOSE A5 Pro Max (0x2023:0xF013/0xF015/0xF019)
// ============================================================================

pub fn make_a5_request() -> Vec<u8> {
    let mut req = vec![0x00, 0x00, 0x00, 0x02, 0x02, 0x00, 0x83];
    req.resize(65, 0);
    req
}

pub fn parse_a5(resp: &[u8]) -> Option<(u8, bool)> {
    if resp.len() < 9 {
        return None;
    }
    let at = if resp[0] == 0xA1 {
        0
    } else if resp[1] == 0xA1 {
        1
    } else {
        return None;
    };
    if resp.len() < at + 8 {
        return None;
    }
    if resp[at + 4] != 0x00 || resp[at + 5] != 0x83 {
        return None;
    }
    let level = resp[at + 7];
    if level > 100 {
        return None;
    }
    Some((level, resp[at + 6] > 0))
}

fn probe_a5(cols: &[&HidDeviceInfo], abort: &AtomicBool) -> Option<(u8, bool)> {
    let target = cols
        .iter()
        .copied()
        .find(|d| d.usage_page == 0xFFFF && d.feature_report_len >= 64)
        .or_else(|| cols.iter().copied().find(|d| d.usage_page == 0xFFFF))?;
    let handle = HidHandle::open_rw(&target.path)?;
    let req = make_a5_request();
    if !handle.set_feature(&req) {
        return None;
    }
    std::thread::sleep(Duration::from_millis(34));
    let feat_len = target.feature_report_len.max(65);
    for attempt in 0..8 {
        if abort.load(Ordering::Relaxed) {
            return None;
        }
        if attempt == 3 {
            if !handle.set_feature(&req) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(34));
        }
        if let Some(resp) = handle.get_feature(0x00, feat_len) {
            if let Some(parsed) = parse_a5(&resp) {
                return Some(parsed);
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    None
}

// ============================================================================
// 5. MCHOSE Headsets (V9 Turbo+, X9, V9 Pro)
// ============================================================================

pub fn make_headset_aa_request() -> Vec<u8> {
    let mut req = vec![0x55, 0xAA, 0x01, 0x00, 0x01, 0x00, 0x01, 0x0B, 0x00];
    req.resize(64, 0);
    req
}

pub fn make_headset_65_request() -> Vec<u8> {
    let mut req = vec![0x55, 0x65, 0x01];
    req.resize(64, 0);
    req
}

fn audio_checksum_ok(frame: &[u8]) -> bool {
    if frame.len() < 8 {
        return false;
    }
    let flags = frame[2];
    let length = frame[3] as usize;
    if length < 1 || frame.len() < 7 + length {
        return false;
    }
    let mut acc = flags ^ (length as u8) ^ frame[4] ^ frame[5] ^ frame[6];
    for &b in &frame[7..(7 + length - 1)] {
        acc ^= b;
    }
    let expected = if flags == 1 { acc } else { 0 };
    frame[7 + length - 1] == expected
}

pub fn parse_headset_aa(resp: &[u8]) -> Option<(Option<u8>, bool)> {
    if resp.len() < 11 || resp[0] != 0x55 || resp[1] != 0xAA {
        return None;
    }
    if resp[5] != 0x00 || resp[6] != 0x01 || resp[7] != 0x0B {
        return None;
    }
    if !audio_checksum_ok(&resp[1..]) {
        return None;
    }
    let len = resp[4] as usize;
    if len < 3 || resp.len() < 8 + len - 1 {
        return None;
    }
    let payload = &resp[8..8 + len - 1];
    if payload[0] == 0 {
        return Some((None, false));
    }
    let percent = payload[1] & 0x7F;
    if percent > 100 {
        return None;
    }
    Some((Some(percent), (payload[1] >> 7) == 1))
}

pub fn parse_headset_65(resp: &[u8], v9_pro_mode: bool) -> Option<(Option<u8>, bool)> {
    if resp.len() < 4 || resp[0] != 0x55 || resp[1] != 0x65 {
        return None;
    }
    let level = resp[2];
    let state = resp[3];
    if v9_pro_mode {
        if level > 100 {
            return None;
        }
        return Some((Some(level), state == 0x00));
    }
    if state == 26 {
        return Some((None, false));
    }
    if !matches!(state, 2 | 3 | 4) || level > 100 {
        return None;
    }
    Some((Some(level), state == 3))
}

fn probe_headset_55(
    cols: &[&HidDeviceInfo],
    pid: u16,
    only_65: bool,
    abort: &AtomicBool,
) -> Option<(Option<u8>, bool)> {
    let mut candidates: Vec<&HidDeviceInfo> = if pid == X9_PID {
        cols.iter()
            .copied()
            .filter(|d| d.usage_page == 0xFF90 && d.usage == 0x0001)
            .collect()
    } else {
        cols.iter()
            .copied()
            .filter(|d| d.usage_page >= 0xFF00)
            .collect()
    };
    candidates.sort_by_key(|d| d.usage_page != 0xFF00);

    let v9_pro = pid == V9_PRO_PID;
    let aa_req = make_headset_aa_request();
    let s65_req = make_headset_65_request();

    for dev in candidates {
        if abort.load(Ordering::Relaxed) {
            return None;
        }
        let Some(handle) = HidHandle::open_rw(&dev.path) else {
            continue;
        };
        let read_len = dev.input_report_len.max(64);
        if !only_65 {
            for _ in 0..2 {
                if !handle.write_report(&aa_req, 200) {
                    break;
                }
                if let Some(resp) = handle.read_report(read_len, 350) {
                    if let Some(parsed) = parse_headset_aa(&resp) {
                        return Some(parsed);
                    }
                }
            }
        }
        for _ in 0..2 {
            if !handle.write_report(&s65_req, 200) {
                break;
            }
            for _ in 0..3 {
                let Some(resp) = handle.read_report(read_len, 300) else {
                    break;
                };
                if let Some(parsed) = parse_headset_65(&resp, v9_pro) {
                    return Some(parsed);
                }
            }
        }
    }
    None
}

// ============================================================================
// 6. MCHOSE Keyboards K87 / G98 Pro (0x41E4:0x2001/0x2004)
// ============================================================================

pub fn make_kb_41e4_request() -> Vec<u8> {
    let mut req = vec![0x13, 0x4A, 0x01];
    req.resize(19, 0);
    let sum: u8 = req.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
    req.push(sum);
    req
}

pub fn parse_kb_41e4_reply(resp: &[u8]) -> Option<(u8, bool)> {
    if resp.len() < 20 || &resp[0..4] != [0x13, 0x4A, 0x01, 0x00] {
        return None;
    }
    let slice = &resp[0..20];
    let sum: u8 = slice[..19].iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
    if slice[19] != sum {
        return None;
    }
    let level = slice[5];
    if level > 100 {
        return None;
    }
    let charge_state = (slice[6] >> 4) & 0x0F;
    Some((level, charge_state == 1))
}

fn probe_kb_41e4(cols: &[&HidDeviceInfo], abort: &AtomicBool) -> Option<(u8, bool)> {
    let target = cols.iter().copied().find(|d| {
        d.interface_number.unwrap_or(1) == 1 && d.usage_page == 0xFF02 && d.usage == 0x0002
    })?;
    let handle = HidHandle::open_rw(&target.path)?;
    let mut req = make_kb_41e4_request();
    if target.output_report_len > req.len() {
        req.resize(target.output_report_len, 0);
    }
    let read_len = target.input_report_len.max(20);
    for _ in 0..3 {
        if abort.load(Ordering::Relaxed) {
            return None;
        }
        handle.drain_input(read_len, 4);
        if !handle.write_report(&req, 150) {
            return None;
        }
        for _ in 0..2 {
            let Some(resp) = handle.read_report(read_len, 100) else {
                break;
            };
            if let Some(parsed) = parse_kb_41e4_reply(&resp) {
                return Some(parsed);
            }
        }
    }
    None
}

// ============================================================================
// 7. MCHOSE K99 V3 / G75 V2 (0x3837:0x3033)
// ============================================================================

pub fn make_k99_request() -> Vec<u8> {
    let mut req = vec![0x00, 0x55, 0x05, 0x00, 56, 56, 0x00, 0x00, 0x00];
    req.resize(65, 0);
    req
}

pub fn parse_k99_reply(resp: &[u8]) -> Option<(u8, bool)> {
    if resp.is_empty() {
        return None;
    }
    let b = if resp.len() >= 65 && resp[0] == 0x00 && resp[1] == 0xAA {
        &resp[1..]
    } else {
        resp
    };
    const PAYLOAD_AT: usize = 8;
    const BATTERY_AT: usize = 32;
    const SIZE: usize = 56;
    if b.len() < PAYLOAD_AT + SIZE || b[0] != 0xAA || b[1] != 0x05 {
        return None;
    }
    let size = b[4] as usize;
    let offset = u16::from_le_bytes([b[5], b[6]]);
    if size < BATTERY_AT + 1 || offset != 0 || PAYLOAD_AT + size > b.len() {
        return None;
    }
    let mut csum: u8 = b[4]
        .wrapping_add(b[5])
        .wrapping_add(b[6])
        .wrapping_add(b[7]);
    for &byte in &b[PAYLOAD_AT..(PAYLOAD_AT + size)] {
        csum = csum.wrapping_add(byte);
    }
    if csum != b[3] {
        return None;
    }
    let raw = b[PAYLOAD_AT + BATTERY_AT];
    let level = raw & 0x7F;
    if level > 100 {
        return None;
    }
    Some((level, (raw & 0x80) != 0))
}

fn probe_k99(cols: &[&HidDeviceInfo], abort: &AtomicBool) -> Option<(u8, bool)> {
    let target = cols
        .iter()
        .copied()
        .find(|d| d.usage_page == 0x0001 && d.usage == 0x0000 && d.output_report_len >= 64)
        .or_else(|| {
            cols.iter()
                .copied()
                .find(|d| d.usage_page == 0xFF31 && d.usage == 0x0074)
        })?;
    let handle = HidHandle::open_rw(&target.path)?;
    let mut req = make_k99_request();
    if target.output_report_len == 64 {
        req.remove(0);
    } else if target.output_report_len > req.len() {
        req.resize(target.output_report_len, 0);
    }
    let read_len = target.input_report_len.max(65);
    for _ in 0..3 {
        if abort.load(Ordering::Relaxed) {
            return None;
        }
        handle.drain_input(read_len, 4);
        if !handle.write_report(&req, 200) {
            return None;
        }
        for _ in 0..3 {
            let Some(resp) = handle.read_report(read_len, 180) else {
                break;
            };
            if let Some(parsed) = parse_k99_reply(&resp) {
                return Some(parsed);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn realtek_request_and_parse_roundtrip() {
        let req = make_realtek_request(CMD_STATUS, SHORT_REPORT, SHORT_LEN);
        assert_eq!(req.len(), 21);
        assert_eq!(req[0], 0x11);
        assert_eq!(req[1], 0x06 ^ 0xFF);
        assert_eq!(req[2], 0xFF);

        // Simulated 0x3837:100A A7 V2 Pro reply (85%, not charging)
        let resp = [
            0x11, 0xf9, 0xc8, 0xc7, 0xe7, 0xbf, 0xfa, 0xd5, 0xfd, 0xfb, 0xf6, 0xaa, 0xff, 0xa8,
            0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        ];
        assert_eq!(parse_realtek_status(&resp), Some((85, false, 0x4018)));
    }

    #[test]
    fn mc_0900_request_and_parse_valid() {
        let req = make_mc_request();
        assert_eq!(req.len(), 64);
        assert_eq!(&req[0..9], &[0x4D, 0x01, 0x01, 0x00, 0x00, 0x09, 0x00, 0x00, 0x08]);

        let mut resp = vec![0u8; 64];
        resp[0] = 0x4D;
        resp[1] = 0x01;
        resp[2] = 0x01;
        resp[3] = 13;
        resp[4] = 0x00;
        resp[5] = 0x09;
        resp[8] = 0x37;
        resp[9] = 0x38;
        resp[8 + 11] = 1; // charging
        resp[8 + 12] = 85;
        let end = 8 + 13;
        resp[end] = resp[2..end].iter().fold(0u8, |a, &b| a ^ b);
        assert_eq!(parse_mc_info(&resp), Some((85, true)));
    }

    #[test]
    fn g7_and_a5_parse_correctly() {
        let g7 = [0xAA, 0x30, 0xA5, 0x0B, 0x0A, 0x01, 0x01, 0x01, 0x2E, 0x00, 0x00];
        assert_eq!(parse_g7(&g7), Some((46, false)));
        let g7_chg = [0x00, 0xAA, 0x30, 0xA5, 0x3C, 0x0A, 0x01, 0x01, 0x01, 0x2E, 0x01, 0x00];
        assert_eq!(parse_g7(&g7_chg), Some((46, true)));

        let a5 = [0x00, 0xA1, 0x02, 0x02, 0x00, 0x00, 0x83, 0x01, 0x4B];
        assert_eq!(parse_a5(&a5), Some((75, true)));
    }

    #[test]
    fn kb_41e4_and_k99_parse_correctly() {
        let req = make_kb_41e4_request();
        assert_eq!(req.len(), 20);
        assert_eq!(req[19], 0x5E);

        let mut kb = [0u8; 20];
        kb[0..7].copy_from_slice(&[0x13, 0x4A, 0x01, 0x00, 0x02, 0x64, 0x01]);
        kb[19] = kb[..19].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        assert_eq!(parse_kb_41e4_reply(&kb), Some((100, false)));

        kb[6] = 0x10;
        kb[19] = kb[..19].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        assert_eq!(parse_kb_41e4_reply(&kb), Some((100, true)));

        let mut k99 = vec![0u8; 65];
        k99[0] = 0x00;
        k99[1] = 0xAA;
        k99[2] = 0x05;
        k99[5] = 56;
        k99[9 + 32] = 0x80 | 90; // 90%, charging
        let mut csum = 56u8;
        for &byte in &k99[9..(9 + 56)] {
            csum = csum.wrapping_add(byte);
        }
        k99[4] = csum;
        assert_eq!(parse_k99_reply(&k99), Some((90, true)));
    }

    #[test]
    fn headset_65_parses_v9_and_x9() {
        assert_eq!(
            parse_headset_65(&[0x55, 0x65, 40, 2], false),
            Some((Some(40), false))
        );
        assert_eq!(
            parse_headset_65(&[0x55, 0x65, 88, 3], false),
            Some((Some(88), true))
        );
        assert_eq!(
            parse_headset_65(&[0x55, 0x65, 0, 26], false),
            Some((None, false))
        );
        assert_eq!(
            parse_headset_65(&[0x55, 0x65, 60, 0], true),
            Some((Some(60), true))
        );
    }
}

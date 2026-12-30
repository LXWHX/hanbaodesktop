use super::hid_win32::{HidDeviceInfo, HidHandle};
use super::types::RawBatterySample;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const COMPX_REPORT_ID: u8 = 0x08;
const COMPX_LEN: usize = 17;
const COMPX_CHECKSUM_BASE: u8 = 0x55;
const COMPX_CMD_POWER: u8 = 0x04;

const BITMOUSE_VID: u16 = 0x373B;
const BITMOUSE_PID: u16 = 0x1216;
const BITMOUSE_MARKER: u8 = 0x72;
const BITMOUSE_CMD_BATTERY: u8 = 7;
const BITMOUSE_CMD_CHARGING: u8 = 15;

const ATK_NEARLINK_VID: u16 = 0x373B;
const ATK_NEARLINK_CMD_POWER: u8 = 0x1A;

const ATK_KB_VID: u16 = 0x320F;
const ATK_KB_DONGLE_PID: u16 = 0x5088;
const ATK_KB_WIRED_PID: u16 = 0x5055;
const ATK_KB_REPORT_ID: u8 = 0x04;
const ATK_KB_CMD_BATTERY: u8 = 0x1A;

const ASLEEP_KEEP: Duration = Duration::from_secs(600);

struct CompxProduct {
    vid: u16,
    pid: u16,
    name: &'static str,
    kind: &'static str,
    /// Optional canonical key when cable & dongle share one device entry.
    canonical_key: Option<&'static str>,
}

const COMPX_PRODUCTS: &[CompxProduct] = &[
    // ATK / VXE / VGN
    CompxProduct { vid: 0x3554, pid: 0xF58F, name: "ATK VXE R1 SE+ (wired)", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF58A, name: "VXE R1 Pro / Pro Max", kind: "mouse", canonical_key: Some("compx:3554f58a") },
    CompxProduct { vid: 0x3554, pid: 0xF58C, name: "VXE R1 Pro Max", kind: "mouse", canonical_key: Some("compx:3554f58a") },
    CompxProduct { vid: 0x3554, pid: 0xF505, name: "VGN Dragonfly 4K", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF506, name: "VGN Dragonfly 4K (wired)", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x373B, pid: 0x11B6, name: "ATK A9 Ultimate (wired)", kind: "mouse", canonical_key: Some("compx:373b11d9") },
    CompxProduct { vid: 0x373B, pid: 0x11D9, name: "ATK A9 Ultimate", kind: "mouse", canonical_key: Some("compx:373b11d9") },
    CompxProduct { vid: 0x373B, pid: 0x10C9, name: "ATK A9 SE", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x373B, pid: 0x1085, name: "ATK VXE R1 SE+", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x373B, pid: 0x101A, name: "ATK X1 Pro", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x373B, pid: 0x101B, name: "ATK Fire X 8K", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x373B, pid: 0x1273, name: "VXE R1 Pro Max", kind: "mouse", canonical_key: Some("compx:3554f58a") },
    CompxProduct { vid: 0x373B, pid: 0x1278, name: "ATK 8K 2.4G", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x373B, pid: 0x12E9, name: "ATK A9 Mini+", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x258A, pid: 0x01BB, name: "2.4G 键盘接收器", kind: "keyboard", canonical_key: None },
    CompxProduct { vid: 0x258A, pid: 0x024F, name: "VGN V98 Pro V3", kind: "keyboard", canonical_key: None },
    // Pulsar / Lamzu / Hitscan / Scyrox / Zaopin / Teevolution / Redragon / Cougar / G-Wolves / HECATE / Corsair
    CompxProduct { vid: 0x3554, pid: 0xF5F7, name: "Scyrox 8K", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF5F6, name: "Scyrox (wired)", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF5DF, name: "Cougar Revenger Pro 4K", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF5DE, name: "Cougar Revenger Pro 4K (wired)", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF5DC, name: "Cougar Revenger Pro", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF508, name: "Pulsar X2 V2 Mini", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF507, name: "Pulsar X2 V2 Mini (wired)", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF50D, name: "Lamzu Atlantis V2", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF5D5, name: "Redragon M991 / K1NG Max", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF55D, name: "Redragon M916 Pro / M913", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF55E, name: "Redragon M991 (wired)", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xFA09, name: "Compx 2.4G Keyboard", kind: "keyboard", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF520, name: "Teevolution Terra Pro (1K)", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF523, name: "Teevolution Terra Pro", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF526, name: "Zaopin Z2 4K (wired)", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3554, pid: 0xF527, name: "Zaopin Z2 4K", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x35BB, pid: 0xD3FA, name: "HECATE Mouse (wired)", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x35BB, pid: 0xD3FC, name: "HECATE Mouse (wired)", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x35BB, pid: 0xD3FD, name: "HECATE Mouse (wired)", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x1B1C, pid: 0x2B2A, name: "Corsair Sabre v2 Pro Ultralight", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3770, pid: 0x0300, name: "Hitscan Hyperlight (8K)", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3770, pid: 0x0200, name: "Hitscan Hyperlight", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3770, pid: 0x0100, name: "Hitscan Hyperlight (wired)", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3710, pid: 0x5406, name: "Pulsar X2 CrazyLight", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3710, pid: 0x3414, name: "Pulsar X2 CrazyLight (wired)", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x3710, pid: 0x3510, name: "Pulsar X2N CrazyLight (wired)", kind: "mouse", canonical_key: None },
    CompxProduct { vid: 0x33E4, pid: 0x3854, name: "G-Wolves 8K Mouse", kind: "mouse", canonical_key: None },
];

#[derive(Debug, Clone)]
struct CachedReading {
    sample: RawBatterySample,
    seen_at: Instant,
}

pub struct CompxAtkProvider {
    seq: u16,
    cached: HashMap<String, CachedReading>,
}

impl Default for CompxAtkProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl CompxAtkProvider {
    pub fn new() -> Self {
        Self {
            seq: 0,
            cached: HashMap::new(),
        }
    }

    fn next_seq(&mut self) -> u16 {
        self.seq = self.seq.wrapping_add(1);
        if self.seq == 0 {
            self.seq = 1;
        }
        self.seq
    }

    pub fn probe(&mut self, hid_devices: &[HidDeviceInfo], abort: &AtomicBool) -> Vec<RawBatterySample> {
        let mut results: HashMap<String, RawBatterySample> = HashMap::new();
        let mut present_keys: HashSet<String> = HashSet::new();

        // Group HID devices by (vid, pid)
        let mut groups: HashMap<(u16, u16), Vec<&HidDeviceInfo>> = HashMap::new();
        for dev in hid_devices {
            groups
                .entry((dev.vendor_id, dev.product_id))
                .or_default()
                .push(dev);
        }

        // 1. CompX report-8 mice & keyboards
        for prod in COMPX_PRODUCTS {
            if abort.load(Ordering::Relaxed) {
                break;
            }
            let Some(cols) = groups.get(&(prod.vid, prod.pid)) else {
                continue;
            };
            let key = prod
                .canonical_key
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("compx:{:04x}{:04x}", prod.vid, prod.pid));
            present_keys.insert(key.clone());

            let product_str = cols
                .iter()
                .map(|c| c.product_string.trim())
                .find(|s| !s.is_empty())
                .unwrap_or("");
            let name = if prod.vid == 0x3554
                && prod.pid == 0xF5D5
                && product_str.to_ascii_uppercase().contains("TSG")
            {
                "Taidu TSG808".to_string()
            } else {
                prod.name.to_string()
            };

            if let Some((percent, charging)) = probe_compx(cols, abort) {
                insert_preferring_charging(
                    &mut results,
                    RawBatterySample {
                        id: key,
                        name,
                        kind: prod.kind.to_string(),
                        percent,
                        charging,
                        connected: true,
                        source: "CompX HID".to_string(),
                        native_est_mins: None,
                        priority: 92,
                    },
                );
            }
        }

        // 2. ATK/VXE BitMouse NK (373B:1216)
        if !abort.load(Ordering::Relaxed) {
            if let Some(cols) = groups.get(&(BITMOUSE_VID, BITMOUSE_PID)) {
                let key = "atk_bitmouse:373b1216".to_string();
                present_keys.insert(key.clone());
                let product_str = cols
                    .iter()
                    .map(|c| c.product_string.trim())
                    .find(|s| !s.is_empty())
                    .unwrap_or("");
                let name = if !product_str.is_empty() && !product_str.eq_ignore_ascii_case("NK mouse NANO dongle") {
                    product_str.to_string()
                } else {
                    "ATK / VXE NK Mouse".to_string()
                };
                if let Some((percent, charging)) = probe_bitmouse(cols, abort) {
                    insert_preferring_charging(
                        &mut results,
                        RawBatterySample {
                            id: key,
                            name,
                            kind: "mouse".to_string(),
                            percent,
                            charging,
                            connected: true,
                            source: "ATK NearLink HID".to_string(),
                            native_est_mins: None,
                            priority: 92,
                        },
                    );
                }
            }
        }

        // 3. ATK X1 Ultimate Nearlink 8K (373B:108C / 108B)
        for &(pid, default_name, report_id, usage_page) in &[
            (0x108C_u16, "ATK X1 Ultimate", 0x05_u8, 0xFFB3_u16),
            (0x108B_u16, "ATK X1 Ultimate", 0x04_u8, 0xFFB2_u16),
        ] {
            if abort.load(Ordering::Relaxed) {
                break;
            }
            let Some(cols) = groups.get(&(ATK_NEARLINK_VID, pid)) else {
                continue;
            };
            let key = "atk_nearlink:373b108c".to_string();
            present_keys.insert(key.clone());
            let seq = self.next_seq();
            if let Some((percent, charging)) = probe_atk_nearlink(cols, seq, report_id, usage_page) {
                insert_preferring_charging(
                    &mut results,
                    RawBatterySample {
                        id: key,
                        name: default_name.to_string(),
                        kind: "mouse".to_string(),
                        percent,
                        charging,
                        connected: true,
                        source: "ATK NearLink HID".to_string(),
                        native_est_mins: None,
                        priority: 92,
                    },
                );
            }
        }

        // 4. ATK V75X / VGN N75 PRO (320F:5088 / 5055)
        for &(pid, wired) in &[(ATK_KB_WIRED_PID, true), (ATK_KB_DONGLE_PID, false)] {
            if abort.load(Ordering::Relaxed) {
                break;
            }
            let Some(cols) = groups.get(&(ATK_KB_VID, pid)) else {
                continue;
            };
            let matching: Vec<&HidDeviceInfo> = cols
                .iter()
                .copied()
                .filter(|d| {
                    if d.usage_page != 0xFF1C || d.usage != 0x0092 {
                        return false;
                    }
                    let p = d.product_string.trim();
                    if wired {
                        p.eq_ignore_ascii_case("ATK V75X")
                    } else {
                        p.eq_ignore_ascii_case("ATK V75X 2.4G Dongle")
                            || p.eq_ignore_ascii_case("VGN N75 PRO 2.4G Dongle")
                            || p.eq_ignore_ascii_case("VGN V98 PRO 2.4G Dongle")
                    }
                })
                .collect();
            if matching.is_empty() {
                continue;
            }
            let prod_str = matching[0].product_string.trim();
            let is_v98_pro = prod_str.eq_ignore_ascii_case("VGN V98 PRO 2.4G Dongle");
            let (key, name) = if is_v98_pro {
                ("atk_keyboard:320f:5088:vgn-v98-pro".to_string(), "VGN V98 Pro".to_string())
            } else if prod_str.to_ascii_lowercase().contains("vgn n75") {
                ("atk_keyboard:320f:5088:vgn-n75-pro".to_string(), "VGN N75 PRO".to_string())
            } else {
                ("atk_keyboard:320f:5088".to_string(), "ATK V75X".to_string())
            };
            present_keys.insert(key.clone());
            // Clear stale reading if the same key ever reports a different device name.
            if self.cached.get(&key).is_some_and(|c| c.sample.name != name) {
                self.cached.remove(&key);
            }
            let seq = self.next_seq();
            let probe_res = if is_v98_pro {
                probe_v98_pro_keyboard(&matching, seq)
            } else {
                probe_atk_keyboard(&matching, seq)
            };
            if let Some((percent, charging)) = probe_res {
                insert_preferring_charging(
                    &mut results,
                    RawBatterySample {
                        id: key,
                        name,
                        kind: "keyboard".to_string(),
                        percent,
                        charging,
                        connected: true,
                        source: if is_v98_pro {
                            "VGN Evision HID".to_string()
                        } else {
                            "ATK Keyboard HID".to_string()
                        },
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

// ============================================================================
// 1. CompX 17-byte Report-8 Protocol
// ============================================================================

pub fn compx_checksum(payload: &[u8]) -> u8 {
    let sum = payload.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
    COMPX_CHECKSUM_BASE.wrapping_sub(sum)
}

pub fn make_compx_power_request() -> Vec<u8> {
    let mut frame = vec![0u8; COMPX_LEN];
    frame[0] = COMPX_REPORT_ID;
    frame[1] = COMPX_CMD_POWER;
    frame[COMPX_LEN - 1] = compx_checksum(&frame[..COMPX_LEN - 1]);
    frame
}

pub fn parse_compx_power(resp: &[u8]) -> Option<(u8, bool)> {
    if resp.len() < COMPX_LEN {
        return None;
    }
    let f = &resp[..COMPX_LEN];
    if f[0] != COMPX_REPORT_ID || f[1] != COMPX_CMD_POWER {
        return None;
    }
    if f[COMPX_LEN - 1] != compx_checksum(&f[..COMPX_LEN - 1]) {
        return None;
    }
    let level = f[6];
    if level > 100 {
        return None;
    }
    Some((level, f[7] != 0))
}

fn probe_compx(cols: &[&HidDeviceInfo], abort: &AtomicBool) -> Option<(u8, bool)> {
    let mut candidates: Vec<&HidDeviceInfo> = cols
        .iter()
        .copied()
        .filter(|d| d.output_report_len == 0 || d.output_report_len == COMPX_LEN)
        .collect();
    candidates.sort_by_key(|d| {
        (
            !(d.usage_page == 0xFF02 && d.usage == 0x0002),
            d.interface_number.unwrap_or(99) != 1,
        )
    });
    let target = candidates.first().copied()?;
    let handle = HidHandle::open_rw(&target.path)?;
    let req = make_compx_power_request();
    let read_len = target.input_report_len.max(COMPX_LEN);
    handle.drain_input(read_len, 4);
    if !handle.write_report(&req, 200) {
        return None;
    }
    for _ in 0..4 {
        if abort.load(Ordering::Relaxed) {
            return None;
        }
        let Some(resp) = handle.read_report(read_len, 220) else {
            break;
        };
        if let Some(parsed) = parse_compx_power(&resp) {
            return Some(parsed);
        }
    }
    None
}

// ============================================================================
// 2. ATK / VXE BitMouse NK (373B:1216)
// ============================================================================

pub fn make_bitmouse_request(command: u8) -> Vec<u8> {
    let mut frame = vec![0u8; 64];
    frame[0] = 0x08;
    frame[2] = BITMOUSE_MARKER;
    frame[3] = 2;
    frame[5] = 1; // target mouse
    frame[6] = command;
    frame[7] = 1;
    let csum = frame[2..].iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
    frame[1] = csum;
    frame
}

pub fn parse_bitmouse_reply(resp: &[u8], command: u8) -> Option<u8> {
    if resp.len() < 8 {
        return None;
    }
    if resp[0] != 0x08 || resp[1] != BITMOUSE_MARKER || resp[2] == 0xFF {
        return None;
    }
    if resp[5] != command || resp[6] < 1 {
        return None;
    }
    Some(resp[7])
}

fn probe_bitmouse(cols: &[&HidDeviceInfo], abort: &AtomicBool) -> Option<(u8, bool)> {
    let target = cols
        .iter()
        .copied()
        .find(|d| d.usage_page == 0xFF05 && d.usage == 0x0001)?;
    let handle = HidHandle::open_rw(&target.path)?;
    let read_len = target.input_report_len.max(64);
    handle.drain_input(read_len, 4);

    let mut level: Option<u8> = None;
    if handle.write_report(&make_bitmouse_request(BITMOUSE_CMD_BATTERY), 200) {
        for _ in 0..6 {
            if abort.load(Ordering::Relaxed) {
                return None;
            }
            let Some(resp) = handle.read_report(read_len, 120) else {
                break;
            };
            if let Some(val) = parse_bitmouse_reply(&resp, BITMOUSE_CMD_BATTERY) {
                if (1..=100).contains(&val) {
                    level = Some(val);
                }
                break;
            }
        }
    }
    let lvl = level?;

    let mut charging = false;
    if handle.write_report(&make_bitmouse_request(BITMOUSE_CMD_CHARGING), 200) {
        for _ in 0..6 {
            if abort.load(Ordering::Relaxed) {
                break;
            }
            let Some(resp) = handle.read_report(read_len, 120) else {
                break;
            };
            if let Some(val) = parse_bitmouse_reply(&resp, BITMOUSE_CMD_CHARGING) {
                charging = val == 1;
                break;
            }
        }
    }
    Some((lvl, charging))
}

// ============================================================================
// 3. ATK X1 Ultimate Nearlink 8K (373B:108C / 108B)
// ============================================================================

pub fn make_atk_nearlink_request(seq: u16, report_id: u8) -> Vec<u8> {
    let mut frame = vec![0u8; 64];
    frame[0] = report_id;
    frame[1] = (seq & 0xFF) as u8;
    frame[2] = (seq >> 8) as u8;
    frame[3] = ATK_NEARLINK_CMD_POWER;
    frame
}

pub fn parse_atk_nearlink_power(resp: &[u8], report_id: u8) -> Option<(u8, bool)> {
    if resp.len() < 64 {
        return None;
    }
    if resp[0] != report_id || resp[3] != ATK_NEARLINK_CMD_POWER {
        return None;
    }
    let level = resp[8];
    if level > 100 {
        return None;
    }
    Some((level, resp[9] != 0))
}

fn probe_atk_nearlink(
    cols: &[&HidDeviceInfo],
    seq: u16,
    report_id: u8,
    usage_page: u16,
) -> Option<(u8, bool)> {
    let target = cols.iter().copied().find(|d| {
        d.usage_page == usage_page
            && d.usage == 0x0001
            && (d.output_report_len == 0 || d.output_report_len == 64)
    })?;
    let handle = HidHandle::open_rw(&target.path)?;
    let read_len = target.input_report_len.max(64);
    handle.drain_input(read_len, 4);
    if !handle.write_report(&make_atk_nearlink_request(seq, report_id), 200) {
        return None;
    }
    for _ in 0..4 {
        let Some(resp) = handle.read_report(read_len, 220) else {
            break;
        };
        if let Some(parsed) = parse_atk_nearlink_power(&resp, report_id) {
            return Some(parsed);
        }
    }
    None
}

// ============================================================================
// 4. ATK V75X / VGN N75 PRO (320F:5088 / 5055)
// ============================================================================

pub fn make_atk_keyboard_request(seq: u16) -> Vec<u8> {
    let mut frame = vec![0u8; 32];
    frame[0] = ATK_KB_REPORT_ID;
    frame[1] = (seq & 0xFF) as u8;
    frame[2] = (seq >> 8) as u8;
    frame[3] = ATK_KB_CMD_BATTERY;
    frame
}

pub fn parse_atk_keyboard_reply(resp: &[u8], seq: u16) -> Option<(u8, bool)> {
    if resp.len() < 10 {
        return None;
    }
    if resp[0] != ATK_KB_REPORT_ID
        || resp[1] != (seq & 0xFF) as u8
        || resp[2] != (seq >> 8) as u8
        || resp[3] != ATK_KB_CMD_BATTERY
        || resp[5] != 0
        || resp[6] != 0
    {
        return None;
    }
    let level = resp[8];
    let state = resp[9];
    if level > 100 || !matches!(state, 0 | 1 | 2) {
        return None;
    }
    Some((level, matches!(state, 1 | 2)))
}

fn probe_atk_keyboard(cols: &[&HidDeviceInfo], seq: u16) -> Option<(u8, bool)> {
    let target = cols.first().copied()?;
    let handle = HidHandle::open_rw(&target.path)?;
    let mut req = make_atk_keyboard_request(seq);
    if target.output_report_len > req.len() {
        req.resize(target.output_report_len, 0);
    }
    let read_len = target.input_report_len.max(64);
    handle.drain_input(read_len, 4);
    if !handle.write_report(&req, 200) {
        return None;
    }
    for _ in 0..8 {
        let Some(resp) = handle.read_report(read_len, 120) else {
            break;
        };
        if let Some(parsed) = parse_atk_keyboard_reply(&resp, seq) {
            return Some(parsed);
        }
    }
    None
}

pub fn make_v98_pro_request(seq: u16, report_len: usize) -> Vec<u8> {
    let mut frame = vec![0u8; report_len.max(32)];
    frame[0] = ATK_KB_REPORT_ID;
    frame[1] = (seq & 0xFF) as u8;
    frame[2] = (seq >> 8) as u8;
    frame[3] = ATK_KB_CMD_BATTERY;
    frame[4] = 6;
    frame
}

pub fn parse_v98_pro_reply(resp: &[u8], seq: u16) -> Option<(u8, bool)> {
    if resp.len() < 10 {
        return None;
    }
    if resp[0] != ATK_KB_REPORT_ID
        || resp[1] != (seq & 0xFF) as u8
        || resp[2] != (seq >> 8) as u8
        || resp[3] != ATK_KB_CMD_BATTERY
        || !matches!(resp[4], 0 | 6)
        || resp[5..7] != [0, 0]
        || resp[7] >= 0xFE
        || resp[8] > 100
        || resp[9] > 2
        || (resp[8] == 0 && resp[9] == 0)
    {
        return None;
    }
    Some((resp[8], resp[9] != 0))
}

fn probe_v98_pro_keyboard(cols: &[&HidDeviceInfo], seq: u16) -> Option<(u8, bool)> {
    if cols.len() != 1 {
        return None;
    }
    let target = cols[0];
    if !matches!(target.input_report_len, 32 | 64)
        || target.input_report_len != target.output_report_len
    {
        return None;
    }
    let handle = HidHandle::open_rw(&target.path)?;
    let req = make_v98_pro_request(seq, target.output_report_len);
    handle.drain_input(target.input_report_len, 4);
    if !handle.write_report(&req, 200) {
        return None;
    }
    for _ in 0..8 {
        let Some(resp) = handle.read_report(target.input_report_len, 180) else {
            break;
        };
        if resp.len() == target.input_report_len {
            if let Some(parsed) = parse_v98_pro_reply(&resp, seq) {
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
    fn v98_pro_accepts_only_matching_battery_replies() {
        let req = make_v98_pro_request(0x0007, 64);
        assert_eq!(req.len(), 64);
        assert_eq!(&req[..5], &[4, 7, 0, 0x1A, 6]);

        let mut reply = [0u8; 64];
        reply[..5].copy_from_slice(&[4, 0, 0, 0x1A, 6]);
        assert_eq!(parse_v98_pro_reply(&reply, 0), None);
        reply[8] = 93;
        assert_eq!(parse_v98_pro_reply(&reply, 0), Some((93, false)));
        assert_eq!(parse_v98_pro_reply(&reply[..9], 0), None);
        reply[9] = 2;
        assert_eq!(parse_v98_pro_reply(&reply[..32], 0), Some((93, true)));
        for (idx, val) in [(0, 5), (1, 1), (3, 0x1B), (4, 5), (7, 0xFF), (8, 101), (9, 3)] {
            let mut invalid = reply;
            invalid[idx] = val;
            assert_eq!(parse_v98_pro_reply(&invalid, 0), None);
        }
    }

    #[test]
    fn compx_frame_and_parse_roundtrip() {
        let req = make_compx_power_request();
        assert_eq!(req.len(), 17);
        assert_eq!(req[0], 0x08);
        assert_eq!(req[1], 0x04);
        assert_eq!(req[16], compx_checksum(&req[..16]));

        // 80%, not charging
        let mut resp = vec![0x08, 0x04, 0, 0, 0, 0x02, 0x50, 0x00, 0x0F, 0xAD, 0, 0, 0, 0, 0, 0, 0];
        resp[16] = compx_checksum(&resp[..16]);
        assert_eq!(parse_compx_power(&resp), Some((80, false)));

        // 40%, charging
        resp[6] = 0x28;
        resp[7] = 0x01;
        resp[16] = compx_checksum(&resp[..16]);
        assert_eq!(parse_compx_power(&resp), Some((40, true)));
    }

    #[test]
    fn bitmouse_request_and_parse_valid() {
        let req = make_bitmouse_request(BITMOUSE_CMD_BATTERY);
        assert_eq!(req.len(), 64);
        assert_eq!(req[0], 0x08);
        assert_eq!(req[2], 0x72);
        assert_eq!(req[6], 7);

        let reply = [0x08, 0x72, 0x00, 0x05, 0x00, 0x07, 0x01, 0x5A, 0xBC, 0x10];
        assert_eq!(parse_bitmouse_reply(&reply, BITMOUSE_CMD_BATTERY), Some(90));
    }

    #[test]
    fn atk_nearlink_and_keyboard_parse_valid() {
        let nl_req = make_atk_nearlink_request(0x0003, 0x05);
        assert_eq!(nl_req.len(), 64);
        assert_eq!(&nl_req[0..4], &[0x05, 0x03, 0x00, 0x1A]);

        let mut nl_resp = vec![0u8; 64];
        nl_resp[0] = 0x05;
        nl_resp[3] = 0x1A;
        nl_resp[8] = 72;
        nl_resp[9] = 1;
        assert_eq!(parse_atk_nearlink_power(&nl_resp, 0x05), Some((72, true)));

        let kb_req = make_atk_keyboard_request(0x0102);
        assert_eq!(kb_req.len(), 32);
        assert_eq!(&kb_req[0..4], &[0x04, 0x02, 0x01, 0x1A]);

        let kb_resp = [0x04, 0x02, 0x01, 0x1A, 0x00, 0x00, 0x00, 0x00, 65, 0x02];
        assert_eq!(parse_atk_keyboard_reply(&kb_resp, 0x0102), Some((65, true)));
    }
}

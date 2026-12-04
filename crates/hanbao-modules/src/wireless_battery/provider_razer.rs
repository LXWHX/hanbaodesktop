use super::hid_win32::{HidDeviceInfo, HidHandle};
use super::types::{classify_device_kind, RawBatterySample};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const RAZER_VID: u16 = 0x1532;
const TRANSACTION_IDS: &[u8] = &[0x1F, 0x3F, 0xFF, 0x9F, 0x08];
const WIRELESS_WORDS: &[&str] = &[
    "hyperspeed",
    "wireless",
    "receiver",
    "dongle",
    "dock",
    "blackshark",
    "barracuda",
    "nari",
    "viper",
    "deathadder",
    "basilisk",
    "orochi",
    "cobra",
    "naga",
];

fn is_candidate_razer(dev: &HidDeviceInfo) -> bool {
    if dev.vendor_id != RAZER_VID || dev.feature_report_len < 90 {
        return false;
    }
    if dev.usage_page < 0xFF00 && dev.usage_page != 0x0001 {
        return false;
    }
    let lower = dev.product_string.to_ascii_lowercase();
    WIRELESS_WORDS.iter().any(|w| lower.contains(w))
}

pub fn build_razer_request(transaction_id: u8, cmd_class: u8, cmd_id: u8, report_len: usize) -> Vec<u8> {
    let has_report_id_prefix = report_len >= 91;
    let total = if has_report_id_prefix { 91 } else { 90 };
    let mut buf = vec![0u8; total];
    let offset = if has_report_id_prefix { 1 } else { 0 };
    buf[offset + 1] = transaction_id;
    buf[offset + 5] = 0x02;
    buf[offset + 6] = cmd_class;
    buf[offset + 7] = cmd_id;
    let mut crc = 0u8;
    for &b in &buf[(offset + 2)..(offset + 88)] {
        crc ^= b;
    }
    buf[offset + 88] = crc;
    buf
}

fn parse_razer_reply(raw: &[u8], cmd_class: u8, cmd_id: u8) -> Option<(u8, u8)> {
    let data = if raw.len() >= 91 {
        &raw[1..91]
    } else if raw.len() >= 90 {
        &raw[..90]
    } else {
        return None;
    };
    let status = data[0];
    if data[6] != cmd_class || data[7] != cmd_id {
        return None;
    }
    Some((status, data[9]))
}

fn send_razer_cmd(
    handle: &HidHandle,
    feature_len: usize,
    tid: u8,
    cmd_class: u8,
    cmd_id: u8,
) -> Option<u8> {
    let req = build_razer_request(tid, cmd_class, cmd_id, feature_len);
    if !handle.set_feature(&req) {
        return None;
    }
    std::thread::sleep(Duration::from_millis(22));
    let reply = handle.get_feature(0x00, feature_len.max(91))?;
    let (status, val) = parse_razer_reply(&reply, cmd_class, cmd_id)?;
    if status == 0x02 {
        Some(val)
    } else {
        None
    }
}

pub fn probe_razer(hid_devices: &[HidDeviceInfo], abort: &AtomicBool) -> Vec<RawBatterySample> {
    let mut out = Vec::new();
    let mut seen_pids = HashSet::new();

    for dev in hid_devices {
        if abort.load(Ordering::Relaxed) {
            break;
        }
        if !is_candidate_razer(dev) || seen_pids.contains(&dev.product_id) {
            continue;
        }
        let Some(handle) = HidHandle::open_rw(&dev.path) else {
            continue;
        };
        for &tid in TRANSACTION_IDS {
            if let Some(raw_lvl) = send_razer_cmd(&handle, dev.feature_report_len, tid, 0x07, 0x80) {
                let percent = (((raw_lvl as u16) * 100 + 127) / 255).min(100) as u8;
                let charging = send_razer_cmd(&handle, dev.feature_report_len, tid, 0x07, 0x84)
                    .map(|v| v != 0)
                    .unwrap_or(false);
                let name = if dev.product_string.trim().is_empty() {
                    format!("Razer 设备 ({:04X})", dev.product_id)
                } else {
                    dev.product_string.trim().to_string()
                };
                seen_pids.insert(dev.product_id);
                out.push(RawBatterySample {
                    id: format!("razer:{:04X}", dev.product_id),
                    kind: classify_device_kind(&name).to_string(),
                    name,
                    percent,
                    charging,
                    connected: true,
                    source: "Razer HID".to_string(),
                    native_est_mins: None,
                    priority: 90,
                });
                break;
            }
        }
    }
    out
}

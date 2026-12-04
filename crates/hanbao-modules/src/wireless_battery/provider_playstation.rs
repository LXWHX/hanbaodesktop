use super::hid_win32::{HidDeviceInfo, HidHandle};
use super::types::RawBatterySample;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

const SONY_VID: u16 = 0x054C;

fn sony_model(pid: u16) -> Option<(&'static str, bool)> {
    match pid {
        0x05C4 | 0x09CC | 0x05C5 | 0x0BA0 => Some(("Sony DualShock 4", false)),
        0x0CE6 => Some(("Sony DualSense", true)),
        0x0DF2 => Some(("Sony DualSense Edge", true)),
        _ => None,
    }
}

pub fn parse_ds4_byte(byte: u8) -> Option<(u8, bool)> {
    let raw = byte & 0x0F;
    let charging = (byte & 0x10) != 0;
    if charging {
        if raw > 11 {
            return None;
        }
        let pct = ((raw.min(10) as u16) * 10) as u8;
        Some((pct, true))
    } else {
        if raw > 10 {
            return None;
        }
        let pct = (((raw as u16) * 10 + 5).min(100)) as u8;
        Some((pct, false))
    }
}

pub fn parse_dualsense_byte(byte: u8) -> Option<(u8, bool)> {
    let status = (byte >> 4) & 0x0F;
    let raw = byte & 0x0F;
    match status {
        0x0 => Some((((raw.min(10) as u16) * 10 + 5).min(100) as u8, false)),
        0x1 => Some((((raw.min(10) as u16) * 10 + 5).min(100) as u8, true)),
        0x2 => Some((100, true)),
        _ => None,
    }
}

pub fn probe_playstation(hid_devices: &[HidDeviceInfo], abort: &AtomicBool) -> Vec<RawBatterySample> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for dev in hid_devices {
        if abort.load(Ordering::Relaxed) {
            break;
        }
        if dev.vendor_id != SONY_VID || dev.usage_page != 0x0001 || dev.usage != 0x0005 {
            continue;
        }
        let Some((name, is_dualsense)) = sony_model(dev.product_id) else {
            continue;
        };
        let dev_key = format!("ps:{:04X}:{}", dev.product_id, if dev.is_bluetooth { "bt" } else { "usb" });
        if seen.contains(&dev_key) {
            continue;
        }
        let Some(handle) = HidHandle::open_ro(&dev.path) else {
            continue;
        };
        let read_len = dev.input_report_len.max(64);
        let Some(report) = handle.read_report(read_len, 160) else {
            continue;
        };

        let parsed = if is_dualsense {
            match report[0] {
                0x01 if report.len() > 53 => parse_dualsense_byte(report[53]),
                0x31 if report.len() > 54 => parse_dualsense_byte(report[54]),
                _ => None,
            }
        } else {
            match report[0] {
                0x01 if report.len() > 30 => parse_ds4_byte(report[30]),
                0x11 if report.len() > 32 => parse_ds4_byte(report[32]),
                _ => None,
            }
        };

        if let Some((percent, charging)) = parsed {
            seen.insert(dev_key.clone());
            out.push(RawBatterySample {
                id: dev_key,
                name: name.to_string(),
                kind: "gamepad".to_string(),
                percent,
                charging,
                connected: true,
                source: "PlayStation HID".to_string(),
                native_est_mins: None,
                priority: 90,
            });
        }
    }
    out
}

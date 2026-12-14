use super::hid_win32::{HidDeviceInfo, HidHandle};
use super::types::RawBatterySample;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const AW610M_VID: u16 = 0x0461;
const AW610M_PID: u16 = 0x4EC0;
const REPORT_LEN: usize = 65;
const REPLY_WINDOW: Duration = Duration::from_millis(300);

pub fn parse_aw610m_reply(report: &[u8]) -> Option<(u8, bool)> {
    let payload = report.strip_prefix(&[0]).unwrap_or(report);
    match payload {
        [0xC0, 0x0A, 4, 0, 1, 0x46, charge @ 0..=1, 0, _, 2, level @ 1..=100, ..] => {
            Some((*level, *charge == 1))
        }
        _ => None,
    }
}

pub fn probe_aw610m(hid_devices: &[HidDeviceInfo], abort: &AtomicBool) -> Vec<RawBatterySample> {
    let mut candidates = hid_devices.iter().filter(|d| {
        !d.is_bluetooth
            && d.vendor_id == AW610M_VID
            && d.product_id == AW610M_PID
            && d.interface_number == Some(2)
            && d.usage_page == 0xFF00
            && d.usage == 1
            && d.input_report_len == REPORT_LEN
            && d.output_report_len == REPORT_LEN
            && d.feature_report_len == 0
    });

    let Some(collection) = candidates.next() else {
        return Vec::new();
    };
    if candidates.next().is_some() {
        return Vec::new();
    }

    let Some(handle) = HidHandle::open_rw(&collection.path) else {
        return Vec::new();
    };
    handle.drain_input(REPORT_LEN, 8);

    let mut query = [0u8; REPORT_LEN];
    query[0] = 0x00;
    query[1] = 0xC0;
    query[2] = 0x0A;

    for _ in 0..3 {
        if abort.load(Ordering::Relaxed) {
            return Vec::new();
        }
        if !handle.write_report(&query, 150) {
            return Vec::new();
        }
        let deadline = Instant::now() + REPLY_WINDOW;
        while Instant::now() < deadline {
            if abort.load(Ordering::Relaxed) {
                return Vec::new();
            }
            let remaining_ms = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .clamp(1, 300) as u32;
            let Some(report) = handle.read_report(REPORT_LEN, remaining_ms) else {
                break;
            };
            if let Some((percent, charging)) = parse_aw610m_reply(&report) {
                return vec![RawBatterySample {
                    id: "aw610m:0461:4ec0".to_string(),
                    name: "Alienware AW610M".to_string(),
                    kind: "mouse".to_string(),
                    percent,
                    charging,
                    connected: true,
                    source: "Alienware HID".to_string(),
                    native_est_mins: None,
                    priority: 92,
                }];
            }
        }
    }

    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aw610m_parses_battery_and_charging_with_or_without_report_id() {
        let battery = [0, 0xC0, 0x0A, 4, 0, 1, 0x46, 0, 0, 0xE2, 2, 0x42];
        let charging = [0, 0xC0, 0x0A, 4, 0, 1, 0x46, 1, 0, 0xEC, 2, 0x42];
        assert_eq!(parse_aw610m_reply(&battery), Some((66, false)));
        assert_eq!(parse_aw610m_reply(&charging[1..]), Some((66, true)));
    }

    #[test]
    fn aw610m_rejects_unready_truncated_and_invalid_frames() {
        assert_eq!(parse_aw610m_reply(&[0, 0xC0, 0x0A, 3, 0, 1, 0xFA, 3]), None);
        let mut frame = [0, 0xC0, 0x0A, 4, 0, 1, 0x46, 0, 0, 0xF1, 2, 100];
        assert_eq!(parse_aw610m_reply(&frame), Some((100, false)));
        assert_eq!(parse_aw610m_reply(&frame[..11]), None);
        for invalid in [0, 101, 0xFF] {
            frame[11] = invalid;
            assert_eq!(parse_aw610m_reply(&frame), None);
        }
        frame[11] = 66;
        frame[7] = 2;
        assert_eq!(parse_aw610m_reply(&frame), None);
        frame[7] = 0;
        frame[6] = 0x45;
        assert_eq!(parse_aw610m_reply(&frame), None);
    }
}

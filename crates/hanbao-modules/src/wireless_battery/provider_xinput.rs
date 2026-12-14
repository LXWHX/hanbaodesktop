use super::types::RawBatterySample;
use std::collections::HashSet;
use std::ffi::c_void;
use windows::core::PCSTR;
use windows::Devices::Power::BatteryReport;
use windows::Gaming::Input::RawGameController;
use windows::System::Power::BatteryStatus;
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct XInputBatteryInfo {
    battery_type: u8,
    battery_level: u8,
}

#[repr(C)]
#[derive(Default)]
struct XInputCapabilities {
    _type: u8,
    sub_type: u8,
    flags: u16,
    _gamepad: [u8; 12],
    _vibration: [u8; 4],
}

type XInputGetBatteryInformationFn =
    unsafe extern "system" fn(u32, u8, *mut XInputBatteryInfo) -> u32;
type XInputGetCapabilitiesFn =
    unsafe extern "system" fn(u32, u32, *mut XInputCapabilities) -> u32;

const BATTERY_DEVTYPE_GAMEPAD: u8 = 0;
const XINPUT_FLAG_GAMEPAD: u32 = 0x0000_0001;
const XUSER_MAX_COUNT: u32 = 4;

const TYPE_DISCONNECTED: u8 = 0x00;
const TYPE_WIRED: u8 = 0x01;
const TYPE_ALKALINE: u8 = 0x02;
const TYPE_NIMH: u8 = 0x03;

const LEVEL_EMPTY: u8 = 0;
const LEVEL_LOW: u8 = 1;
const LEVEL_MEDIUM: u8 = 2;
const LEVEL_FULL: u8 = 3;

struct LoadedDll(HMODULE);
impl Drop for LoadedDll {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = FreeLibrary(self.0);
            }
        }
    }
}

struct XInputApi {
    _dll: LoadedDll,
    get_battery: XInputGetBatteryInformationFn,
    get_caps: Option<XInputGetCapabilitiesFn>,
}

impl XInputApi {
    fn load() -> Option<Self> {
        let dll_names: [&[u16]; 2] = [
            &[
                b'x' as u16, b'i' as u16, b'n' as u16, b'p' as u16, b'u' as u16, b't' as u16,
                b'1' as u16, b'_' as u16, b'4' as u16, b'.' as u16, b'd' as u16, b'l' as u16,
                b'l' as u16, 0,
            ],
            &[
                b'x' as u16, b'i' as u16, b'n' as u16, b'p' as u16, b'u' as u16, b't' as u16,
                b'1' as u16, b'_' as u16, b'3' as u16, b'.' as u16, b'd' as u16, b'l' as u16,
                b'l' as u16, 0,
            ],
        ];
        let mut module = None;
        for name in dll_names {
            if let Ok(h) = unsafe { LoadLibraryW(windows::core::PCWSTR(name.as_ptr())) } {
                module = Some(LoadedDll(h));
                break;
            }
        }
        let dll = module?;
        let proc_ptr =
            unsafe { GetProcAddress(dll.0, PCSTR(b"XInputGetBatteryInformation\0".as_ptr())) }?;
        let get_battery: XInputGetBatteryInformationFn = unsafe {
            std::mem::transmute::<*const c_void, XInputGetBatteryInformationFn>(
                proc_ptr as *const c_void,
            )
        };
        let get_caps = unsafe { GetProcAddress(dll.0, PCSTR(b"XInputGetCapabilities\0".as_ptr())) }
            .map(|p| unsafe {
                std::mem::transmute::<*const c_void, XInputGetCapabilitiesFn>(p as *const c_void)
            });
        Some(Self {
            _dll: dll,
            get_battery,
            get_caps,
        })
    }

    fn single_wireless_fallback(&self) -> Option<(u8, bool)> {
        let get_caps = self.get_caps?;
        let mut attached = (0..XUSER_MAX_COUNT).filter(|&slot| {
            let mut caps = XInputCapabilities::default();
            unsafe { get_caps(slot, XINPUT_FLAG_GAMEPAD, &mut caps) == 0 }
        });
        let slot = attached.next()?;
        if attached.next().is_some() {
            return None;
        }
        let mut info = XInputBatteryInfo::default();
        if unsafe { (self.get_battery)(slot, BATTERY_DEVTYPE_GAMEPAD, &mut info) } != 0 {
            return None;
        }
        decode_xinput_battery(info, false)
    }
}

pub fn is_wireless_xbox_product(vendor: u16, product: u16, wireless: bool) -> bool {
    wireless
        && vendor == 0x045E
        && matches!(
            product,
            0x02D1 | 0x02DD | 0x02E3 | 0x02EA | 0x02FF | 0x0B00 | 0x0B0A | 0x0B12
        )
}

pub fn xbox_capacity_segments(remaining: i32, full: i32) -> Option<u8> {
    if full <= 0 || !(0..=full).contains(&remaining) {
        return None;
    }
    let segments = (remaining as u64 * 5).div_ceil(full as u64).max(1).min(5);
    Some(segments as u8)
}

pub fn xbox_capacity_to_percent(remaining: i32, full: i32) -> Option<u8> {
    let seg = xbox_capacity_segments(remaining, full)?;
    let pct = ((remaining as u64 * 100) / (full as u64)).clamp(1, 100) as u8;
    // Align near-zero remaining with segment 1 floor
    Some(pct.max(match seg {
        1 => 10,
        2 => 25,
        3 => 45,
        4 => 65,
        _ => 85,
    }).min(100))
}

fn decode_xinput_battery(info: XInputBatteryInfo, allow_wired: bool) -> Option<(u8, bool)> {
    match info.battery_type {
        TYPE_WIRED if allow_wired => Some((100, true)),
        TYPE_ALKALINE | TYPE_NIMH => {
            let pct = match info.battery_level {
                LEVEL_EMPTY => 10,
                LEVEL_LOW => 25,
                LEVEL_MEDIUM => 55,
                LEVEL_FULL => 95,
                _ => return None,
            };
            Some((pct, false))
        }
        _ => None,
    }
}

fn read_winrt_battery(report: &BatteryReport) -> Option<(u8, bool)> {
    let remaining = report
        .RemainingCapacityInMilliwattHours()
        .ok()?
        .Value()
        .ok()?;
    let full = report.FullChargeCapacityInMilliwattHours().ok()?.Value().ok()?;
    let pct = xbox_capacity_to_percent(remaining, full)?;
    let status_charging = report
        .Status()
        .ok()
        .is_some_and(|s| s == BatteryStatus::Charging);
    let rate_charging = report
        .ChargeRateInMilliwatts()
        .ok()
        .and_then(|v| v.Value().ok())
        .is_some_and(|mw| mw > 0);
    Some((pct, status_charging || rate_charging))
}

fn probe_xbox_winrt(xinput: Option<&XInputApi>) -> Vec<RawBatterySample> {
    let Ok(controllers) = RawGameController::RawGameControllers() else {
        return Vec::new();
    };

    let mut seen = HashSet::new();
    let mut found: Vec<(RawBatterySample, bool)> = Vec::new();

    for controller in controllers {
        let (Ok(vendor), Ok(product), Ok(wireless)) = (
            controller.HardwareVendorId(),
            controller.HardwareProductId(),
            controller.IsWireless(),
        ) else {
            continue;
        };
        if !is_wireless_xbox_product(vendor, product, wireless) {
            continue;
        }
        let Ok(raw_id) = controller.NonRoamableId() else {
            continue;
        };
        let id_str = raw_id.to_string();
        if id_str.is_empty() {
            continue;
        }
        let dev_id = format!("xbox:{}", id_str);
        if !seen.insert(dev_id.clone()) {
            continue;
        }
        let name = controller
            .DisplayName()
            .ok()
            .map(|s| s.to_string())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Xbox 无线手柄".to_string());

        let report_reading = controller
            .TryGetBatteryReport()
            .ok()
            .and_then(|r| read_winrt_battery(&r));

        let (percent, charging, has_reading) = match report_reading {
            Some((pct, chg)) => (pct, chg, true),
            None => (0, false, false),
        };

        found.push((
            RawBatterySample {
                id: dev_id,
                name,
                kind: "gamepad".to_string(),
                percent,
                charging,
                connected: true,
                source: "Xbox WinRT".to_string(),
                native_est_mins: None,
                priority: 88,
            },
            has_reading,
        ));
    }

    if found.len() == 1 && !found[0].1 {
        if let Some((pct, chg)) = xinput.and_then(|api| api.single_wireless_fallback()) {
            found[0].0.percent = pct;
            found[0].0.charging = chg;
            found[0].0.source = "Xbox XInput".to_string();
            found[0].1 = true;
        }
    }

    found
        .into_iter()
        .filter(|(_, has_reading)| *has_reading)
        .map(|(sample, _)| sample)
        .collect()
}

pub fn probe_xinput() -> Vec<RawBatterySample> {
    let api = XInputApi::load();
    let winrt_samples = probe_xbox_winrt(api.as_ref());
    if !winrt_samples.is_empty() {
        return winrt_samples;
    }

    let Some(api) = api else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for slot in 0..XUSER_MAX_COUNT {
        let mut info = XInputBatteryInfo::default();
        let rc = unsafe { (api.get_battery)(slot, BATTERY_DEVTYPE_GAMEPAD, &mut info) };
        if rc != 0 || info.battery_type == TYPE_DISCONNECTED {
            continue;
        }
        let Some((percent, charging)) = decode_xinput_battery(info, true) else {
            continue;
        };

        out.push(RawBatterySample {
            id: format!("xinput:{}", slot),
            name: format!("Xbox 手柄 #{}", slot + 1),
            kind: "gamepad".to_string(),
            percent,
            charging,
            connected: true,
            source: "XInput".to_string(),
            native_est_mins: None,
            priority: 80,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xbox_maps_capacity_to_five_segments() {
        for (remaining, expected) in [
            (0, 1),
            (20, 1),
            (21, 2),
            (40, 2),
            (41, 3),
            (60, 3),
            (61, 4),
            (80, 4),
            (81, 5),
            (100, 5),
        ] {
            assert_eq!(xbox_capacity_segments(remaining, 100), Some(expected));
        }
        assert_eq!(xbox_capacity_segments(50, 0), None);
        assert_eq!(xbox_capacity_segments(-1, 100), None);
        assert_eq!(xbox_capacity_segments(101, 100), None);
    }

    #[test]
    fn decodes_xinput_grades_without_unknown_or_disconnected() {
        for (level, expected) in [
            (LEVEL_EMPTY, 10),
            (LEVEL_LOW, 25),
            (LEVEL_MEDIUM, 55),
            (LEVEL_FULL, 95),
        ] {
            assert_eq!(
                decode_xinput_battery(
                    XInputBatteryInfo {
                        battery_type: TYPE_ALKALINE,
                        battery_level: level,
                    },
                    false
                ),
                Some((expected, false))
            );
            assert_eq!(
                decode_xinput_battery(
                    XInputBatteryInfo {
                        battery_type: TYPE_DISCONNECTED,
                        battery_level: level,
                    },
                    true
                ),
                None
            );
            assert_eq!(
                decode_xinput_battery(
                    XInputBatteryInfo {
                        battery_type: TYPE_WIRED,
                        battery_level: level,
                    },
                    false
                ),
                None
            );
        }
    }

    #[test]
    fn matches_wireless_xbox_product_ids() {
        assert!(is_wireless_xbox_product(0x045E, 0x0B12, true));
        assert!(is_wireless_xbox_product(0x045E, 0x02EA, true));
        assert!(!is_wireless_xbox_product(0x045E, 0x0B12, false));
        assert!(!is_wireless_xbox_product(0x045E, 0x028E, true));
        assert!(!is_wireless_xbox_product(0x1234, 0x0B12, true));
    }
}

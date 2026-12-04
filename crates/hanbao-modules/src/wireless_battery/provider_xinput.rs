use super::types::RawBatterySample;
use std::ffi::c_void;
use windows::core::PCSTR;
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

#[repr(C)]
#[derive(Default)]
struct XInputBatteryInfo {
    battery_type: u8,
    battery_level: u8,
}

type XInputGetBatteryInformationFn =
    unsafe extern "system" fn(u32, u8, *mut XInputBatteryInfo) -> u32;

const BATTERY_DEVTYPE_GAMEPAD: u8 = 0;
const TYPE_DISCONNECTED: u8 = 0x00;
const TYPE_WIRED: u8 = 0x01;
const TYPE_ALKALINE: u8 = 0x02;
const TYPE_NIMH: u8 = 0x03;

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

pub fn probe_xinput() -> Vec<RawBatterySample> {
    let dll_names: [&[u16]; 2] = [
        &[b'x' as u16, b'i' as u16, b'n' as u16, b'p' as u16, b'u' as u16, b't' as u16, b'1' as u16, b'_' as u16, b'4' as u16, b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0],
        &[b'x' as u16, b'i' as u16, b'n' as u16, b'p' as u16, b'u' as u16, b't' as u16, b'1' as u16, b'_' as u16, b'3' as u16, b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0],
    ];

    let mut module = None;
    for name in dll_names {
        if let Ok(h) = unsafe { LoadLibraryW(windows::core::PCWSTR(name.as_ptr())) } {
            module = Some(LoadedDll(h));
            break;
        }
    }
    let Some(dll) = module else {
        return Vec::new();
    };

    let proc_ptr = unsafe {
        GetProcAddress(
            dll.0,
            PCSTR(b"XInputGetBatteryInformation\0".as_ptr()),
        )
    };
    let Some(proc_addr) = proc_ptr else {
        return Vec::new();
    };
    let get_battery: XInputGetBatteryInformationFn =
        unsafe { std::mem::transmute::<*const c_void, XInputGetBatteryInformationFn>(proc_addr as *const c_void) };

    let mut out = Vec::new();
    for slot in 0..4u32 {
        let mut info = XInputBatteryInfo::default();
        let rc = unsafe { get_battery(slot, BATTERY_DEVTYPE_GAMEPAD, &mut info) };
        if rc != 0 || info.battery_type == TYPE_DISCONNECTED {
            continue;
        }
        let (percent, charging) = match info.battery_type {
            TYPE_WIRED => (100, true),
            TYPE_ALKALINE | TYPE_NIMH => {
                let pct = match info.battery_level {
                    0 => 5,
                    1 => 20,
                    2 => 55,
                    _ => 100,
                };
                (pct, false)
            }
            _ => continue,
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

use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, HDEVINFO,
    SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetFeature, HidD_GetHidGuid,
    HidD_GetProductString, HidD_GetPreparsedData, HidD_SetFeature, HidP_GetCaps, HIDD_ATTRIBUTES,
    HIDP_CAPS, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

#[derive(Debug, Clone)]
pub struct HidDeviceInfo {
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub version_number: u16,
    pub interface_number: Option<i32>,
    pub usage_page: u16,
    pub usage: u16,
    pub input_report_len: usize,
    pub output_report_len: usize,
    pub feature_report_len: usize,
    pub product_string: String,
    pub is_bluetooth: bool,
}

struct DevInfoGuard(HDEVINFO);
impl Drop for DevInfoGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}

pub struct HidHandle {
    handle: HANDLE,
}

impl Drop for HidHandle {
    fn drop(&mut self) {
        if !self.handle.is_invalid() && self.handle != HANDLE::default() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn utf16_z_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

pub fn parse_hid_interface_number(path: &str) -> Option<i32> {
    let lower = path.to_ascii_lowercase();
    let idx = lower.find("&mi_")?;
    let rest = &lower[idx + 4..];
    let hex_part: String = rest
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    if hex_part.is_empty() {
        return None;
    }
    i32::from_str_radix(&hex_part, 16).ok()
}

pub fn is_bluetooth_hid_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.contains("{00001124-")
        || lower.contains("{00001812-")
        || lower.contains("vid&")
        || lower.contains("bthle")
}

pub fn enumerate_hid_devices() -> Vec<HidDeviceInfo> {
    let guid = unsafe { HidD_GetHidGuid() };

    let raw_set = unsafe {
        SetupDiGetClassDevsW(
            Some(&guid),
            PCWSTR::null(),
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };
    let Ok(set) = raw_set else {
        return Vec::new();
    };
    let _guard = DevInfoGuard(set);

    let mut result = Vec::new();
    for idx in 0..2048u32 {
        let mut iface = SP_DEVICE_INTERFACE_DATA {
            cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };
        if unsafe { SetupDiEnumDeviceInterfaces(set, None, &guid, idx, &mut iface) }.is_err() {
            break;
        }

        let mut req_size = 0u32;
        unsafe {
            let _ = SetupDiGetDeviceInterfaceDetailW(set, &iface, None, 0, Some(&mut req_size), None);
        }
        if req_size < std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 || req_size > 8192 {
            continue;
        }

        let mut detail_buf = vec![0u8; req_size as usize];
        let detail_ptr = detail_buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
        unsafe {
            (*detail_ptr).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(
                set,
                &iface,
                Some(detail_ptr),
                req_size,
                None,
                None,
            )
            .is_err()
            {
                continue;
            }
        }

        let path_offset = unsafe {
            let base = detail_ptr as *const u8;
            let field = std::ptr::addr_of!((*detail_ptr).DevicePath) as *const u8;
            field.offset_from(base) as usize
        };
        let path_bytes = &detail_buf[path_offset..];
        let u16_slice = unsafe {
            std::slice::from_raw_parts(path_bytes.as_ptr() as *const u16, path_bytes.len() / 2)
        };
        let path = utf16_z_to_string(u16_slice);
        if path.is_empty() {
            continue;
        }

        if let Some(info) = query_hid_metadata(&path) {
            result.push(info);
        }
    }

    result
}

fn query_hid_metadata(path: &str) -> Option<HidDeviceInfo> {
    let wide = to_wide_null(path);
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .ok()?;
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let _guard = HidHandle { handle };

    let mut attrs = HIDD_ATTRIBUTES {
        Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
        ..Default::default()
    };
    if unsafe { !HidD_GetAttributes(handle, &mut attrs).as_bool() } {
        return None;
    }

    let mut preparsed = PHIDP_PREPARSED_DATA::default();
    if unsafe { !HidD_GetPreparsedData(handle, &mut preparsed).as_bool() } {
        return None;
    }
    let mut caps = HIDP_CAPS::default();
    let caps_ok = unsafe { HidP_GetCaps(preparsed, &mut caps) }.is_ok();
    unsafe {
        let _ = HidD_FreePreparsedData(preparsed);
    }
    if !caps_ok {
        return None;
    }

    let mut prod_buf = [0u16; 128];
    let prod_ok = unsafe {
        HidD_GetProductString(
            handle,
            prod_buf.as_mut_ptr() as *mut c_void,
            (prod_buf.len() * 2) as u32,
        )
        .as_bool()
    };
    let product_string = if prod_ok {
        utf16_z_to_string(&prod_buf)
    } else {
        String::new()
    };

    Some(HidDeviceInfo {
        path: path.to_string(),
        vendor_id: attrs.VendorID,
        product_id: attrs.ProductID,
        version_number: attrs.VersionNumber,
        interface_number: parse_hid_interface_number(path),
        usage_page: caps.UsagePage,
        usage: caps.Usage,
        input_report_len: caps.InputReportByteLength as usize,
        output_report_len: caps.OutputReportByteLength as usize,
        feature_report_len: caps.FeatureReportByteLength as usize,
        product_string,
        is_bluetooth: is_bluetooth_hid_path(path),
    })
}

impl HidHandle {
    pub fn open_rw(path: &str) -> Option<Self> {
        let wide = to_wide_null(path);
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
        }
        .ok()?;
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        Some(Self { handle })
    }

    pub fn open_ro(path: &str) -> Option<Self> {
        let wide = to_wide_null(path);
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
        }
        .ok()?;
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        Some(Self { handle })
    }

    pub fn write_report(&self, data: &[u8], timeout_ms: u32) -> bool {
        let Ok(ev) = (unsafe { CreateEventW(None, true, false, PCWSTR::null()) }) else {
            return false;
        };
        let mut ov = OVERLAPPED {
            hEvent: ev,
            ..Default::default()
        };
        let mut written = 0u32;
        let res = unsafe { WriteFile(self.handle, Some(data), Some(&mut written), Some(&mut ov)) };
        let ok = match res {
            Ok(()) => true,
            Err(_) => {
                if unsafe { GetLastError() } == ERROR_IO_PENDING {
                    let wait = unsafe { WaitForSingleObject(ev, timeout_ms) };
                    if wait == WAIT_OBJECT_0 {
                        unsafe { GetOverlappedResult(self.handle, &ov, &mut written, false) }
                            .is_ok()
                    } else {
                        unsafe {
                            let _ = CancelIoEx(self.handle, Some(&ov));
                        }
                        false
                    }
                } else {
                    false
                }
            }
        };
        unsafe {
            let _ = CloseHandle(ev);
        }
        ok
    }

    pub fn read_report(&self, buf_len: usize, timeout_ms: u32) -> Option<Vec<u8>> {
        if buf_len == 0 {
            return None;
        }
        let Ok(ev) = (unsafe { CreateEventW(None, true, false, PCWSTR::null()) }) else {
            return None;
        };
        let mut buf = vec![0u8; buf_len];
        let mut ov = OVERLAPPED {
            hEvent: ev,
            ..Default::default()
        };
        let mut read_bytes = 0u32;
        let res = unsafe { ReadFile(self.handle, Some(&mut buf), Some(&mut read_bytes), Some(&mut ov)) };
        let ok = match res {
            Ok(()) => true,
            Err(_) => {
                if unsafe { GetLastError() } == ERROR_IO_PENDING {
                    let wait = unsafe { WaitForSingleObject(ev, timeout_ms) };
                    if wait == WAIT_OBJECT_0 {
                        unsafe { GetOverlappedResult(self.handle, &ov, &mut read_bytes, false) }
                            .is_ok()
                    } else {
                        unsafe {
                            let _ = CancelIoEx(self.handle, Some(&ov));
                        }
                        false
                    }
                } else {
                    false
                }
            }
        };
        unsafe {
            let _ = CloseHandle(ev);
        }
        if !ok || read_bytes == 0 {
            return None;
        }
        buf.truncate(read_bytes as usize);
        Some(buf)
    }

    pub fn drain_input(&self, buf_len: usize, max_packets: usize) {
        if buf_len == 0 {
            return;
        }
        let started = Instant::now();
        for _ in 0..max_packets {
            if started.elapsed() > Duration::from_millis(25) {
                break;
            }
            if self.read_report(buf_len, 2).is_none() {
                break;
            }
        }
    }

    pub fn set_feature(&self, data: &[u8]) -> bool {
        unsafe {
            HidD_SetFeature(self.handle, data.as_ptr() as *const c_void, data.len() as u32)
                .as_bool()
        }
    }

    pub fn get_feature(&self, report_id: u8, len: usize) -> Option<Vec<u8>> {
        if len == 0 {
            return None;
        }
        let mut buf = vec![0u8; len];
        buf[0] = report_id;
        let ok = unsafe {
            HidD_GetFeature(self.handle, buf.as_mut_ptr() as *mut c_void, buf.len() as u32)
                .as_bool()
        };
        ok.then_some(buf)
    }
}

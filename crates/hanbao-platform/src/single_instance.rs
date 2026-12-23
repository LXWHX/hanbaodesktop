use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;

/// Shared named Win32 mutex across Hanbao Desktop Community and Pro editions.
/// Prevents two editions with different Tauri `identifier`s from running concurrently
/// and conflicting over `%APPDATA%\hanbao\`, `Alt+Space`, or desktop overlay windows.
pub const FAMILY_SINGLE_INSTANCE_MUTEX: &str = r"Local\HanbaoDesktop_Family_SingleInstance_v1";

pub struct SingleInstanceGuard {
    handle: HANDLE,
}

unsafe impl Send for SingleInstanceGuard {}
unsafe impl Sync for SingleInstanceGuard {}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Attempts to acquire a named Win32 mutex without blocking.
/// Returns `Ok(Some(guard))` if this caller is the first holder,
/// `Ok(None)` if another holder already owns the mutex,
/// or `Err(...)` if `CreateMutexW` fails.
pub fn acquire_named_single_instance(name: &str) -> Result<Option<SingleInstanceGuard>, String> {
    if name.trim().is_empty() {
        return Err("single-instance mutex name is empty".to_string());
    }
    let wide = to_wide_null(name);
    let handle = unsafe { CreateMutexW(None, false, PCWSTR(wide.as_ptr())) }
        .map_err(|e| format!("CreateMutexW failed: {e}"))?;
    let last_err = unsafe { GetLastError() };
    if last_err == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = CloseHandle(handle);
        }
        return Ok(None);
    }
    Ok(Some(SingleInstanceGuard { handle }))
}

/// Attempts to acquire the shared Hanbao Desktop family single-instance mutex.
pub fn acquire_family_single_instance() -> Result<Option<SingleInstanceGuard>, String> {
    acquire_named_single_instance(FAMILY_SINGLE_INSTANCE_MUTEX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_single_instance_blocks_second_holder_until_dropped() {
        let name = format!(
            r"Local\HanbaoDesktop_Test_SingleInstance_{}",
            std::process::id()
        );
        let first = acquire_named_single_instance(&name)
            .expect("first acquire should succeed")
            .expect("first holder should obtain guard");

        let second = acquire_named_single_instance(&name)
            .expect("second acquire should not error");
        assert!(second.is_none(), "second holder must be blocked");

        drop(first);

        let third = acquire_named_single_instance(&name)
            .expect("third acquire should succeed after drop")
            .expect("third holder should obtain guard after release");
        drop(third);
    }
}

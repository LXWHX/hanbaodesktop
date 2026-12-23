use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_BINARY,
    REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
};

pub const AUTOSTART_APP_NAME: &str = "Hanbao Desktop";
pub const AUTOSTART_PRO_APP_NAME: &str = "Hanbao Pro";
const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_APPROVED_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const STARTUP_APPROVED_ENABLED: [u8; 12] = [
    0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = RegCloseKey(self.0);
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

fn format_win32_err(action: &str, err: WIN32_ERROR) -> String {
    format!("{action} failed (win32 error {})", err.0)
}

/// Strip extended-length `\\?\` prefix if present and outer quotes if any.
pub fn normalize_exe_path(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim().trim_matches('"');
    let without_unc = trimmed
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| trimmed.strip_prefix(r"\\?\").map(|rest| rest.to_string()))
        .unwrap_or_else(|| trimmed.to_string());
    PathBuf::from(without_unc)
}

/// Format an executable path as a quoted command string for `HKCU\...\Run`.
pub fn format_autostart_command(exe_path: &Path) -> Result<String, String> {
    let normalized = normalize_exe_path(exe_path);
    let text = normalized.to_string_lossy();
    if text.trim().is_empty() {
        return Err("executable path is empty".to_string());
    }
    Ok(format!("\"{}\"", normalized.display()))
}

fn open_hkcu_key(subkey: &str, access: u32) -> Result<Option<RegKey>, String> {
    let wide = to_wide_null(subkey);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wide.as_ptr()),
            0,
            windows::Win32::System::Registry::REG_SAM_FLAGS(access),
            &mut hkey,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(format_win32_err("RegOpenKeyExW", status));
    }
    Ok(Some(RegKey(hkey)))
}

fn create_hkcu_key(subkey: &str, access: u32) -> Result<RegKey, String> {
    let wide = to_wide_null(subkey);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wide.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            windows::Win32::System::Registry::REG_SAM_FLAGS(access),
            None,
            &mut hkey,
            None,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format_win32_err("RegCreateKeyExW", status));
    }
    Ok(RegKey(hkey))
}

fn query_reg_value(key: &RegKey, name: &str) -> Result<Option<(REG_VALUE_TYPE, Vec<u8>)>, String> {
    let wide_name = to_wide_null(name);
    let mut reg_type = REG_VALUE_TYPE::default();
    let mut len: u32 = 0;

    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(wide_name.as_ptr()),
            None,
            Some(&mut reg_type),
            None,
            Some(&mut len),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS && status != ERROR_MORE_DATA {
        return Err(format_win32_err("RegQueryValueExW(size)", status));
    }

    let mut buf = vec![0u8; len as usize];
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(wide_name.as_ptr()),
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr()),
            Some(&mut len),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(format_win32_err("RegQueryValueExW(data)", status));
    }
    buf.truncate(len as usize);
    Ok(Some((reg_type, buf)))
}

fn set_reg_sz(key: &RegKey, name: &str, value: &str) -> Result<(), String> {
    let wide_name = to_wide_null(name);
    let wide_val = to_wide_null(value);
    let bytes: &[u8] = unsafe {
        std::slice::from_raw_parts(wide_val.as_ptr().cast::<u8>(), wide_val.len() * 2)
    };
    let status = unsafe {
        RegSetValueExW(
            key.0,
            PCWSTR(wide_name.as_ptr()),
            0,
            REG_SZ,
            Some(bytes),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format_win32_err("RegSetValueExW(REG_SZ)", status));
    }
    Ok(())
}

fn set_reg_binary(key: &RegKey, name: &str, data: &[u8]) -> Result<(), String> {
    let wide_name = to_wide_null(name);
    let status = unsafe {
        RegSetValueExW(
            key.0,
            PCWSTR(wide_name.as_ptr()),
            0,
            REG_BINARY,
            Some(data),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format_win32_err("RegSetValueExW(REG_BINARY)", status));
    }
    Ok(())
}

fn decode_reg_sz(bytes: &[u8]) -> String {
    let u16s: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
    String::from_utf16_lossy(&u16s[..end])
}

fn startup_approved_is_disabled(data: &[u8]) -> bool {
    matches!(data.first().copied(), Some(b) if b != 0x02)
}

fn delete_reg_value_if_present(run_key: &RegKey, name: &str) -> Result<(), String> {
    let wide_name = to_wide_null(name);
    let status = unsafe { RegDeleteValueW(run_key.0, PCWSTR(wide_name.as_ptr())) };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    Err(format_win32_err("RegDeleteValueW", status))
}

/// Enable Windows startup for `app_name` via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
/// with a quoted executable path, clear any Task Manager disable flag in `StartupApproved\Run`,
/// and remove any `legacy_names` entries so only one Hanbao edition auto-starts.
pub fn enable_for(app_name: &str, legacy_names: &[&str]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let cmd = format_autostart_command(&exe)?;

    let run_key = create_hkcu_key(RUN_SUBKEY, KEY_SET_VALUE.0 | KEY_QUERY_VALUE.0)?;
    set_reg_sz(&run_key, app_name, &cmd)?;

    for legacy in legacy_names {
        if *legacy != app_name {
            delete_reg_value_if_present(&run_key, legacy)?;
        }
    }

    if let Some(approved_key) =
        open_hkcu_key(STARTUP_APPROVED_SUBKEY, KEY_QUERY_VALUE.0 | KEY_SET_VALUE.0)?
    {
        if let Some((_, data)) = query_reg_value(&approved_key, app_name)? {
            if startup_approved_is_disabled(&data) {
                set_reg_binary(&approved_key, app_name, &STARTUP_APPROVED_ENABLED)?;
            }
        }
    }

    Ok(())
}

/// Disable Windows startup idempotently by removing `app_name` and any `legacy_names`
/// from `HKCU\...\Run`.
pub fn disable_for(app_name: &str, legacy_names: &[&str]) -> Result<(), String> {
    let Some(run_key) = open_hkcu_key(RUN_SUBKEY, KEY_SET_VALUE.0)? else {
        return Ok(());
    };
    delete_reg_value_if_present(&run_key, app_name)?;
    for legacy in legacy_names {
        if *legacy != app_name {
            delete_reg_value_if_present(&run_key, legacy)?;
        }
    }
    Ok(())
}

/// Returns `true` only when `HKCU\...\Run` has a non-empty `app_name` entry
/// and `StartupApproved\Run` does not mark it disabled.
pub fn is_enabled_for(app_name: &str) -> bool {
    let Ok(Some(run_key)) = open_hkcu_key(RUN_SUBKEY, KEY_QUERY_VALUE.0) else {
        return false;
    };
    let Ok(Some((_, bytes))) = query_reg_value(&run_key, app_name) else {
        return false;
    };
    if decode_reg_sz(&bytes).trim().is_empty() {
        return false;
    }

    if let Ok(Some(approved_key)) = open_hkcu_key(STARTUP_APPROVED_SUBKEY, KEY_QUERY_VALUE.0) {
        if let Ok(Some((_, data))) = query_reg_value(&approved_key, app_name) {
            if startup_approved_is_disabled(&data) {
                return false;
            }
        }
    }

    true
}

/// Align the Windows registry autostart state for `app_name` with `desired`.
pub fn sync_for(desired: bool, app_name: &str, legacy_names: &[&str]) -> Result<(), String> {
    if desired {
        enable_for(app_name, legacy_names)
    } else {
        disable_for(app_name, legacy_names)
    }
}

/// Enable Windows startup for Community edition and clear any legacy Pro Run entry.
pub fn enable() -> Result<(), String> {
    enable_for(AUTOSTART_APP_NAME, &[AUTOSTART_PRO_APP_NAME])
}

/// Disable Windows startup idempotently for Community edition and any legacy Pro Run entry.
pub fn disable() -> Result<(), String> {
    disable_for(AUTOSTART_APP_NAME, &[AUTOSTART_PRO_APP_NAME])
}

/// Returns `true` only when Community edition has an active Run entry.
pub fn is_enabled() -> bool {
    is_enabled_for(AUTOSTART_APP_NAME)
}

/// Align the Windows registry autostart state with `desired`.
pub fn sync(desired: bool) -> Result<(), String> {
    sync_for(desired, AUTOSTART_APP_NAME, &[AUTOSTART_PRO_APP_NAME])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_path_with_spaces() {
        let p = Path::new(r"D:\Hanbao Desktop\hanbao-desktop.exe");
        assert_eq!(
            format_autostart_command(p).unwrap(),
            r#""D:\Hanbao Desktop\hanbao-desktop.exe""#
        );
    }

    #[test]
    fn strips_extended_prefix_and_existing_quotes() {
        let p = Path::new(r#"\\?\C:\Program Files\Hanbao Desktop\hanbao-desktop.exe"#);
        assert_eq!(
            format_autostart_command(p).unwrap(),
            r#""C:\Program Files\Hanbao Desktop\hanbao-desktop.exe""#
        );

        let quoted = Path::new(r#""D:\Hanbao Desktop\hanbao-desktop.exe""#);
        assert_eq!(
            format_autostart_command(quoted).unwrap(),
            r#""D:\Hanbao Desktop\hanbao-desktop.exe""#
        );
    }

    #[test]
    fn rejects_empty_path() {
        assert!(format_autostart_command(Path::new("")).is_err());
        assert!(format_autostart_command(Path::new("   ")).is_err());
    }

    #[test]
    fn startup_approved_flag_detection() {
        assert!(!startup_approved_is_disabled(&STARTUP_APPROVED_ENABLED));
        assert!(!startup_approved_is_disabled(&[]));
        assert!(startup_approved_is_disabled(&[0x03, 0x00, 0x00, 0x00]));
        assert!(startup_approved_is_disabled(&[0x01]));
    }
}

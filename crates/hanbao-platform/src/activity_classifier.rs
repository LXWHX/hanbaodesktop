//! Privacy-preserving local foreground process category & quiet-mode classifier.
//!
//! Reads ONLY the foreground window's executable file name (lowercase) via
//! `QueryFullProcessImageNameW` and compares it against static whitelists, plus
//! a fullscreen check via `GetWindowRect` vs `MONITORINFO.rcMonitor`.
//! Never reads window titles, keycodes, or clipboard contents.

use hanbao_core::AppCategory;

pub fn classify_process_name(exe_lower: &str) -> AppCategory {
    match exe_lower {
        "code.exe"
        | "cursor.exe"
        | "windsurf.exe"
        | "idea64.exe"
        | "clion64.exe"
        | "rustrover64.exe"
        | "devenv.exe"
        | "windowsterminal.exe"
        | "wt.exe"
        | "powershell.exe"
        | "obsidian.exe"
        | "notion.exe"
        | "winword.exe"
        | "excel.exe"
        | "powerpnt.exe"
        | "wps.exe"
        | "typora.exe" => AppCategory::Focus,
        "cloudmusic.exe"
        | "qqmusic.exe"
        | "spotify.exe"
        | "foobar2000.exe"
        | "potplayermini64.exe"
        | "vlc.exe" => AppCategory::Media,
        "chrome.exe"
        | "msedge.exe"
        | "firefox.exe"
        | "bilibili.exe"
        | "wechat.exe"
        | "qq.exe"
        | "discord.exe"
        | "telegram.exe"
        | "steam.exe" => AppCategory::Leisure,
        _ => AppCategory::Idle,
    }
}

pub fn is_meeting_process(exe_lower: &str) -> bool {
    matches!(
        exe_lower,
        "zoom.exe"
            | "teams.exe"
            | "ms-teams.exe"
            | "wemeetapp.exe"
            | "feishu.exe"
            | "dingtalk.exe"
    )
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::path::Path;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
    };

    fn foreground_exe_lower(hwnd: HWND) -> Option<String> {
        unsafe {
            let mut pid = 0u32;
            let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 {
                return None;
            }
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
            let _ = CloseHandle(handle);
            if !ok || len == 0 {
                return None;
            }
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            Path::new(&full)
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.to_ascii_lowercase())
        }
    }

    fn is_fullscreen_window(hwnd: HWND, exe_lower: &str) -> bool {
        if exe_lower == "explorer.exe" || exe_lower.is_empty() {
            return false;
        }
        unsafe {
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_err() {
                return false;
            }
            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mon_info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(hmon, &mut mon_info).as_bool() {
                return false;
            }
            let m = mon_info.rcMonitor;
            rect.left <= m.left
                && rect.top <= m.top
                && rect.right >= m.right
                && rect.bottom >= m.bottom
        }
    }

    /// Samples the current foreground process category and whether quiet mode
    /// (meeting app or non-shell fullscreen window) is active.
    pub fn sample_foreground_activity() -> (AppCategory, bool) {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.0.is_null() {
                return (AppCategory::Idle, false);
            }
            let exe_lower = foreground_exe_lower(hwnd).unwrap_or_default();
            let category = classify_process_name(&exe_lower);
            let quiet = is_meeting_process(&exe_lower) || is_fullscreen_window(hwnd, &exe_lower);
            (category, quiet)
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn sample_foreground_activity() -> (AppCategory, bool) {
        (AppCategory::Idle, false)
    }
}

pub use imp::sample_foreground_activity;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitelist_classifies_focus_media_leisure_and_idle() {
        assert_eq!(classify_process_name("code.exe"), AppCategory::Focus);
        assert_eq!(classify_process_name("rustrover64.exe"), AppCategory::Focus);
        assert_eq!(classify_process_name("obsidian.exe"), AppCategory::Focus);
        assert_eq!(classify_process_name("spotify.exe"), AppCategory::Media);
        assert_eq!(classify_process_name("vlc.exe"), AppCategory::Media);
        assert_eq!(classify_process_name("msedge.exe"), AppCategory::Leisure);
        assert_eq!(classify_process_name("steam.exe"), AppCategory::Leisure);
        assert_eq!(classify_process_name("notepad.exe"), AppCategory::Idle);
        assert_eq!(classify_process_name(""), AppCategory::Idle);
    }

    #[test]
    fn meeting_processes_trigger_quiet_mode() {
        assert!(is_meeting_process("zoom.exe"));
        assert!(is_meeting_process("ms-teams.exe"));
        assert!(is_meeting_process("wemeetapp.exe"));
        assert!(is_meeting_process("feishu.exe"));
        assert!(is_meeting_process("dingtalk.exe"));
        assert!(!is_meeting_process("code.exe"));
        assert!(!is_meeting_process("explorer.exe"));
    }
}

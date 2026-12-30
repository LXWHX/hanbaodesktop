//! Safely locate and activate an existing main window for the active SMTC media player.
//!
//! Uses only `PROCESS_QUERY_LIMITED_INFORMATION` to verify process image names or
//! packaged app AUMIDs; never launches arbitrary executables or opens URLs.

use windows::core::PWSTR;
use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowLongW,
    GetWindowPlacement, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
    ShowWindowAsync, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, SW_RESTORE, SW_SHOW, WINDOWPLACEMENT,
    WS_CHILD, WS_DISABLED, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX,
    WS_MINIMIZEBOX,
};

/// Map common SMTC `SourceAppUserModelId` values to their desktop executable names.
pub fn resolve_player_exe(source_app: &str) -> Option<&'static str> {
    let low = source_app.trim().to_ascii_lowercase();
    if low.is_empty() {
        return None;
    }
    const MAP: &[(&str, &str)] = &[
        ("spotify", "Spotify.exe"),
        ("cloudmusic", "cloudmusic.exe"),
        ("netease", "cloudmusic.exe"),
        ("qqmusic", "QQMusic.exe"),
        ("qq music", "QQMusic.exe"),
        ("qishui", "SodaMusic.exe"),
        ("sodamusic", "SodaMusic.exe"),
        ("soda", "SodaMusic.exe"),
        ("kugou", "KuGou.exe"),
        ("kwmusic", "kwmusic.exe"),
        ("kuwo", "kwmusic.exe"),
        ("bodian", "bodian_pc.exe"),
        ("anylisten", "any-listen.exe"),
        ("any-listen", "any-listen.exe"),
        ("billypro", "BillyPro.exe"),
        ("lx-music", "lx-music-desktop.exe"),
        ("yesplaymusic", "YesPlayMusic.exe"),
        ("musicbee", "MusicBee.exe"),
        ("foobar2000", "foobar2000.exe"),
        ("aimp", "AIMP.exe"),
        ("applemusic", "AppleMusic.exe"),
        ("apple music", "AppleMusic.exe"),
        ("migu", "migu.exe"),
        ("saltplayer", "SaltPlayer.exe"),
        ("cider", "Cider.exe"),
        ("dopamine", "Dopamine.exe"),
        ("feishin", "Feishin.exe"),
        ("splayer", "SPlayer.exe"),
        ("algermusic", "AlgerMusicPlayer.exe"),
        ("potplayer", "PotPlayerMini64.exe"),
        ("vlc", "vlc.exe"),
    ];
    for (needle, exe) in MAP {
        if low.contains(needle) {
            return Some(exe);
        }
    }
    if low.ends_with(".exe") && !low.contains(['\\', '/']) {
        // Keep unknown bare exe names unmapped unless matched via explicit AUMID check.
        return None;
    }
    None
}

fn exe_file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn pids_named(exe: &str) -> Vec<u32> {
    let mut pids = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return pids;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snapshot, &mut entry).is_ok();
        while ok {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case(exe) {
                pids.push(entry.th32ProcessID);
            }
            ok = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    pids
}

fn image_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        result.ok()?;
        Some(String::from_utf16_lossy(&path[..length as usize]))
    }
}

fn image_is(pid: u32, exe: &str) -> bool {
    image_path(pid).is_some_and(|p| exe_file_name(&p).eq_ignore_ascii_case(exe))
}

fn app_id_is(pid: u32, source: &str) -> bool {
    if pid == 0 || !source.contains('!') {
        return false;
    }
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut id = [0u16; 512];
        let mut length = id.len() as u32;
        let result = GetApplicationUserModelId(process, &mut length, PWSTR(id.as_mut_ptr()));
        let _ = CloseHandle(process);
        result.is_ok()
            && length > 0
            && (length as usize) <= id.len()
            && String::from_utf16_lossy(&id[..length as usize - 1]).eq_ignore_ascii_case(source)
    }
}

fn window_pid(window: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
    }
    pid
}

fn matches_source(pid: u32, source: &str, exe: Option<&str>) -> bool {
    match exe {
        Some(name) => image_is(pid, name),
        None => app_id_is(pid, source),
    }
}

fn known_main_class(exe: Option<&str>) -> Option<&'static str> {
    match exe.map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("cloudmusic.exe") => Some("OrpheusBrowserHost"),
        Some("kugou.exe") => Some("kugou_ui"),
        Some("kwmusic.exe") => Some("kwmusicmaindlg"),
        Some("bodian_pc.exe") => Some("BODIAN_FLUTTER_WIN32_WINDOW"),
        _ => None,
    }
}

unsafe fn classify_candidate_window(window: HWND, exe: Option<&str>, known: bool) -> Option<bool> {
    let style = GetWindowLongW(window, GWL_STYLE) as u32;
    let extended = GetWindowLongW(window, GWL_EXSTYLE) as u32;
    if style & (WS_CHILD | WS_DISABLED).0 != 0
        || extended & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 != 0
        || GetWindow(window, GW_OWNER).is_ok()
    {
        return None;
    }
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
    if cloaked != 0 {
        return None;
    }
    let mut placement = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    GetWindowPlacement(window, &mut placement).ok()?;
    let r = placement.rcNormalPosition;
    if r.right - r.left < 300 || r.bottom - r.top < 220 {
        return None;
    }
    if let Some(expected) = known_main_class(exe) {
        let mut class = [0u16; 128];
        let n = GetClassNameW(window, &mut class).max(0) as usize;
        if String::from_utf16_lossy(&class[..n]).eq_ignore_ascii_case(expected) {
            return Some(true);
        }
    }
    if style & WS_MINIMIZEBOX.0 == 0 && extended & WS_EX_APPWINDOW.0 == 0 {
        return None;
    }
    if !IsWindowVisible(window).as_bool() && (!known || style & WS_MAXIMIZEBOX.0 == 0) {
        return None;
    }
    Some(false)
}

fn find_player_window(source_app: &str) -> Option<HWND> {
    let source = source_app.trim();
    if source.is_empty() || source.contains(['\\', '/']) {
        return None;
    }
    let exe = resolve_player_exe(source);
    let known = exe.is_some();
    if exe.is_none() && !source.contains('!') {
        return None;
    }
    let pids = exe.map(pids_named);
    if pids.as_ref().is_some_and(Vec::is_empty) {
        return None;
    }

    unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> BOOL {
        (*(data.0 as *mut Vec<HWND>)).push(window);
        BOOL(1)
    }

    let mut windows = Vec::<HWND>::new();
    unsafe { EnumWindows(Some(collect), LPARAM((&mut windows as *mut Vec<HWND>) as isize)) }.ok()?;

    let mut candidates = Vec::new();
    for window in windows {
        let pid = window_pid(window);
        if pids.as_ref().is_some_and(|ids| !ids.contains(&pid)) {
            continue;
        }
        let Some(primary) = (unsafe { classify_candidate_window(window, exe, known) }) else {
            continue;
        };
        if matches_source(pid, source, exe) {
            candidates.push((window, primary));
        }
    }

    if candidates.iter().any(|(_, primary)| *primary) {
        candidates.retain(|(_, primary)| *primary);
    }
    let [(window, _)] = candidates.as_slice() else {
        return None;
    };
    matches_source(window_pid(*window), source, exe).then_some(*window)
}

/// Restore and bring to foreground the unique main window matching `source_app`.
pub fn activate_player_window(source_app: &str) -> bool {
    let Some(window) = find_player_window(source_app) else {
        return false;
    };
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        } else if !IsWindowVisible(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_SHOW);
        }
        let _ = SetForegroundWindow(window);
        for _ in 0..20 {
            if GetForegroundWindow() == window
                && IsWindowVisible(window).as_bool()
                && !IsIconic(window).as_bool()
            {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_common_smtc_sources_to_exes() {
        assert_eq!(resolve_player_exe("Spotify.exe"), Some("Spotify.exe"));
        assert_eq!(resolve_player_exe("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), Some("Spotify.exe"));
        assert_eq!(resolve_player_exe("cloudmusic.exe"), Some("cloudmusic.exe"));
        assert_eq!(resolve_player_exe("QQMusic.exe"), Some("QQMusic.exe"));
        assert_eq!(resolve_player_exe("SodaMusic.exe"), Some("SodaMusic.exe"));
        assert_eq!(resolve_player_exe("cn.toside.anylisten.desktop"), Some("any-listen.exe"));
        assert_eq!(resolve_player_exe("KuGou.exe"), Some("KuGou.exe"));
        assert_eq!(resolve_player_exe("bodian_pc.exe"), Some("bodian_pc.exe"));
        assert_eq!(resolve_player_exe("unknown-app"), None);
    }

    #[test]
    fn rejects_raw_paths_and_unknown_identifiers() {
        assert!(!activate_player_window(r"C:\Windows\System32\notepad.exe"));
        assert!(!activate_player_window(""));
        assert!(!activate_player_window("no-such-player"));
    }
}

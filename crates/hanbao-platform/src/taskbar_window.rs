use crate::island_window::get_foreground_window_info;
use crate::pet_window::PlatformError;
use tracing::warn;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
    DWMWA_EXCLUDED_FROM_PEEK, DWMWA_NCRENDERING_POLICY, DWMWA_TRANSITIONS_FORCEDISABLED,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    REG_VALUE_TYPE,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindowLongPtrW, GetWindowRect, IsWindowVisible,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST,
    MA_NOACTIVATE, STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SW_HIDE, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCPAINT,
    WM_SHOWWINDOW, WM_STYLECHANGING, WS_BORDER, WS_CAPTION, WS_DLGFRAME, WS_EX_APPWINDOW,
    WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_WINDOWEDGE,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

const TASKBAR_SUBCLASS_ID: usize = 0x4842_5442; // "HBTB"

#[derive(Debug, Clone, Copy)]
pub struct TaskbarAnchor {
    pub tray_left: i32,
    pub tray_top: i32,
    pub tray_right: i32,
    pub tray_bottom: i32,
    pub notify_left: i32,
    pub dpi: u32,
    pub is_light_taskbar: bool,
}

fn read_hkcu_dword(subkey: PCWSTR, value_name: PCWSTR) -> Option<u32> {
    let mut hkey = windows::Win32::System::Registry::HKEY::default();
    let res = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey,
            0,
            KEY_READ,
            &mut hkey,
        )
    };
    if res.is_err() {
        return None;
    }
    let mut val = 0u32;
    let mut val_size = std::mem::size_of::<u32>() as u32;
    let mut reg_type = REG_VALUE_TYPE::default();
    let q = unsafe {
        RegQueryValueExW(
            hkey,
            value_name,
            None,
            Some(&mut reg_type),
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut val_size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if q.is_ok() && reg_type == REG_DWORD {
        Some(val)
    } else {
        None
    }
}

/// Detects whether the Windows taskbar uses a light background so foreground text can choose
/// high-contrast dark (`true`) or light (`false`) ink.
/// Checks `ColorPrevalence` + `DWM\AccentColor` luminance first, then falls back to `SystemUsesLightTheme`.
pub fn is_taskbar_light_theme() -> bool {
    let personalize = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let color_prevalence = read_hkcu_dword(personalize, w!("ColorPrevalence")).unwrap_or(0);
    if color_prevalence != 0 {
        if let Some(abgr) = read_hkcu_dword(
            w!("Software\\Microsoft\\Windows\\DWM"),
            w!("AccentColor"),
        ) {
            let r = (abgr & 0xFF) as f64;
            let g = ((abgr >> 8) & 0xFF) as f64;
            let b = ((abgr >> 16) & 0xFF) as f64;
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            return luma >= 150.0;
        }
    }
    read_hkcu_dword(personalize, w!("SystemUsesLightTheme")).unwrap_or(0) != 0
}

pub fn query_taskbar_tray_anchor() -> Option<TaskbarAnchor> {
    unsafe {
        let tray_hwnd = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).ok()?;
        if tray_hwnd.0.is_null() || !IsWindowVisible(tray_hwnd).as_bool() {
            return None;
        }
        let mut tray_rect = RECT::default();
        if GetWindowRect(tray_hwnd, &mut tray_rect).is_err() {
            return None;
        }
        let tray_w = tray_rect.right - tray_rect.left;
        let tray_h = tray_rect.bottom - tray_rect.top;
        if tray_w <= tray_h || tray_h < 20 {
            return None;
        }

        let notify_hwnd =
            FindWindowExW(tray_hwnd, None, w!("TrayNotifyWnd"), PCWSTR::null()).ok()?;
        if notify_hwnd.0.is_null() {
            return None;
        }
        let mut notify_rect = RECT::default();
        if GetWindowRect(notify_hwnd, &mut notify_rect).is_err() {
            return None;
        }

        let mut notify_left = notify_rect.left;
        if let Ok(btn_hwnd) = FindWindowExW(notify_hwnd, None, w!("Button"), PCWSTR::null()) {
            if !btn_hwnd.0.is_null() && IsWindowVisible(btn_hwnd).as_bool() {
                let mut btn_rect = RECT::default();
                if GetWindowRect(btn_hwnd, &mut btn_rect).is_ok()
                    && btn_rect.left >= tray_rect.left
                    && btn_rect.right <= notify_rect.right
                {
                    notify_left = notify_left.min(btn_rect.left);
                }
            }
        }

        let dpi_raw = GetDpiForWindow(tray_hwnd);
        let dpi = if dpi_raw >= 96 { dpi_raw } else { 96 };

        Some(TaskbarAnchor {
            tray_left: tray_rect.left,
            tray_top: tray_rect.top,
            tray_right: tray_rect.right,
            tray_bottom: tray_rect.bottom,
            notify_left,
            dpi,
            is_light_taskbar: is_taskbar_light_theme(),
        })
    }
}

const STRIP_STYLE_MASK: u32 = WS_CAPTION.0
    | WS_BORDER.0
    | WS_DLGFRAME.0
    | WS_THICKFRAME.0
    | WS_SYSMENU.0
    | WS_MINIMIZEBOX.0
    | WS_MAXIMIZEBOX.0;

const STRIP_EX_MASK: u32 = WS_EX_APPWINDOW.0
    | WS_EX_WINDOWEDGE.0
    | WS_EX_CLIENTEDGE.0
    | WS_EX_DLGMODALFRAME.0;

#[inline]
fn sanitize_style(style: u32) -> u32 {
    (style | WS_POPUP.0) & !STRIP_STYLE_MASK
}

#[inline]
fn sanitize_ex_style(ex: u32) -> u32 {
    (ex | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) & !STRIP_EX_MASK
}

unsafe fn enforce_taskbar_styles_raw(hwnd: HWND) {
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    let want_style = sanitize_style(style);
    let mut changed = false;
    if want_style != style {
        SetWindowLongPtrW(hwnd, GWL_STYLE, want_style as isize);
        changed = true;
    }

    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let want_ex = sanitize_ex_style(ex);
    if want_ex != ex {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want_ex as isize);
        changed = true;
    }

    let ncrp = DWMNCRP_DISABLED;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_NCRENDERING_POLICY,
        &ncrp as *const _ as *const core::ffi::c_void,
        std::mem::size_of_val(&ncrp) as u32,
    );
    let excluded: i32 = 1;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_EXCLUDED_FROM_PEEK,
        &excluded as *const _ as *const core::ffi::c_void,
        std::mem::size_of_val(&excluded) as u32,
    );
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_TRANSITIONS_FORCEDISABLED,
        &excluded as *const _ as *const core::ffi::c_void,
        std::mem::size_of_val(&excluded) as u32,
    );
    let corner = DWMWCP_DONOTROUND;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &corner as *const _ as *const core::ffi::c_void,
        std::mem::size_of_val(&corner) as u32,
    );
    let no_border = DWMWA_COLOR_NONE;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_BORDER_COLOR,
        &no_border as *const _ as *const core::ffi::c_void,
        std::mem::size_of_val(&no_border) as u32,
    );

    let flags = if changed {
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED
    } else {
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE
    };
    let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
}

unsafe extern "system" fn taskbar_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match msg {
        WM_NCCALCSIZE if wp.0 != 0 => LRESULT(0),
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCACTIVATE => DefSubclassProc(hwnd, msg, wp, LPARAM(-1)),
        WM_NCPAINT => LRESULT(0),
        WM_STYLECHANGING if lp.0 != 0 => {
            let ss = &mut *(lp.0 as *mut STYLESTRUCT);
            if wp.0 as i32 == GWL_STYLE.0 {
                ss.styleNew = sanitize_style(ss.styleNew);
            } else if wp.0 as i32 == GWL_EXSTYLE.0 {
                ss.styleNew = sanitize_ex_style(ss.styleNew);
            }
            LRESULT(0)
        }
        WM_SHOWWINDOW if wp.0 != 0 => {
            let res = DefSubclassProc(hwnd, msg, wp, lp);
            enforce_taskbar_styles_raw(hwnd);
            res
        }
        _ => DefSubclassProc(hwnd, msg, wp, lp),
    }
}

pub fn configure_taskbar_widget_window(hwnd_raw: isize) -> Result<(), PlatformError> {
    if hwnd_raw == 0 {
        return Err(PlatformError::InvalidHwnd);
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    unsafe {
        if !SetWindowSubclass(hwnd, Some(taskbar_subclass_proc), TASKBAR_SUBCLASS_ID, 0).as_bool() {
            warn!("SetWindowSubclass failed for taskbar widget window");
        }
        enforce_taskbar_styles_raw(hwnd);
    }
    Ok(())
}

/// Positions the taskbar widget immediately to the left of the system tray chevron / `TrayNotifyWnd`.
/// Returns `Ok(Some(is_light_taskbar))` when shown, or `Ok(None)` if hidden (no visible horizontal
/// taskbar or foreground window is fullscreen on the taskbar's monitor).
pub fn position_taskbar_widget_left_of_chevron(
    hwnd_raw: isize,
    logical_w: f64,
    logical_h: f64,
) -> Result<Option<bool>, PlatformError> {
    if hwnd_raw == 0 {
        return Err(PlatformError::InvalidHwnd);
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    let Some(anchor) = query_taskbar_tray_anchor() else {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        return Ok(None);
    };

    // Hide when a fullscreen app covers the taskbar's monitor
    if let Some(fg) = get_foreground_window_info() {
        if fg.is_fullscreen {
            unsafe {
                if let Ok(tray_hwnd) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
                    let tray_mon = MonitorFromWindow(tray_hwnd, MONITOR_DEFAULTTONEAREST);
                    let fg_hwnd = HWND(fg.hwnd as *mut core::ffi::c_void);
                    let fg_mon = MonitorFromWindow(fg_hwnd, MONITOR_DEFAULTTONEAREST);
                    if tray_mon == fg_mon {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        return Ok(None);
                    }
                }
            }
        }
    }

    let scale = (anchor.dpi as f64) / 96.0;
    let phys_w = (logical_w * scale).round().max(24.0) as i32;
    let phys_h = (logical_h * scale).round().max(20.0) as i32;
    let gap = (4.0 * scale).round() as i32;

    let x = (anchor.notify_left - phys_w - gap).max(anchor.tray_left + 8);
    let y = anchor.tray_top + ((anchor.tray_bottom - anchor.tray_top) - phys_h) / 2;

    unsafe {
        enforce_taskbar_styles_raw(hwnd);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            phys_w,
            phys_h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )?;
    }
    let _ = crate::island_window::sync_island_webview_size(hwnd_raw);

    Ok(Some(anchor.is_light_taskbar))
}

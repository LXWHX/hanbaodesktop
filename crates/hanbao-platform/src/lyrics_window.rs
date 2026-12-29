use crate::island_window::sync_island_webview_size;
use crate::pet_window::{MonitorWorkArea, PlatformError};
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::{debug, warn};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
    DWMWA_EXCLUDED_FROM_PEEK, DWMWA_NCRENDERING_POLICY, DWMWA_TRANSITIONS_FORCEDISABLED,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows::Win32::Graphics::Gdi::{GetWindowDC, PatBlt, ReleaseDC, BLACKNESS};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, GetWindowRect, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, GWL_EXSTYLE, GWL_STYLE, HTTRANSPARENT, HWND_TOPMOST, LWA_ALPHA, MA_NOACTIVATE,
    STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SW_SHOWNOACTIVATE, WM_DPICHANGED, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCACTIVATE,
    WM_NCCALCSIZE, WM_NCHITTEST, WM_NCPAINT, WM_SHOWWINDOW, WM_STYLECHANGING, WS_BORDER,
    WS_CAPTION, WS_DLGFRAME, WS_EX_ACCEPTFILES, WS_EX_APPWINDOW, WS_EX_CLIENTEDGE,
    WS_EX_DLGMODALFRAME, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    WS_EX_WINDOWEDGE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

const LYRICS_SUBCLASS_ID: usize = 0x4842_4C59; // "HBLY"

pub const LYRICS_OVERLAY_DEFAULT_W: f64 = 680.0;
pub const LYRICS_OVERLAY_DEFAULT_H: f64 = 148.0;
pub const LYRICS_OVERLAY_MARGIN_DP: f64 = 24.0;

static LYRICS_LOCKED: AtomicBool = AtomicBool::new(false);
static LYRICS_HAD_LAYERED: AtomicBool = AtomicBool::new(false);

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
    | WS_EX_DLGMODALFRAME.0
    | WS_EX_ACCEPTFILES.0;

#[inline]
fn sanitize_style(style: u32) -> u32 {
    (style | WS_POPUP.0) & !STRIP_STYLE_MASK
}

#[inline]
fn sanitize_ex_style(ex: u32) -> u32 {
    let base = (ex | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) & !STRIP_EX_MASK;
    if LYRICS_LOCKED.load(Ordering::Relaxed) {
        base | WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0
    } else {
        let no_trans = base & !WS_EX_TRANSPARENT.0;
        if LYRICS_HAD_LAYERED.load(Ordering::Relaxed) {
            no_trans
        } else {
            no_trans & !WS_EX_LAYERED.0
        }
    }
}

unsafe fn clear_window_redirection_bitmap(hwnd: HWND) {
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_err() {
        return;
    }
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w <= 0 || h <= 0 {
        return;
    }
    let hdc = GetWindowDC(hwnd);
    if !hdc.is_invalid() {
        let _ = PatBlt(hdc, 0, 0, w, h, BLACKNESS);
        let _ = ReleaseDC(hwnd, hdc);
    }
}

unsafe fn enforce_lyrics_styles_raw(hwnd: HWND) {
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
        if LYRICS_LOCKED.load(Ordering::Relaxed) && (ex & WS_EX_LAYERED.0) == 0 {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        }
        changed = true;
    }

    let ncrp = DWMNCRP_DISABLED;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_NCRENDERING_POLICY,
        &ncrp as *const _ as *const core::ffi::c_void,
        std::mem::size_of_val(&ncrp) as u32,
    );
    let corner = DWMWCP_DONOTROUND;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &corner as *const _ as *const core::ffi::c_void,
        std::mem::size_of_val(&corner) as u32,
    );
    let no_trans = 1i32;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_TRANSITIONS_FORCEDISABLED,
        &no_trans as *const _ as *const core::ffi::c_void,
        std::mem::size_of_val(&no_trans) as u32,
    );
    let no_border = COLORREF(DWMWA_COLOR_NONE);
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_BORDER_COLOR,
        &no_border as *const _ as *const core::ffi::c_void,
        std::mem::size_of_val(&no_border) as u32,
    );
    let exclude_peek = 1i32;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_EXCLUDED_FROM_PEEK,
        &exclude_peek as *const _ as *const core::ffi::c_void,
        std::mem::size_of_val(&exclude_peek) as u32,
    );

    let flags = if changed {
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED
    } else {
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE
    };
    let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
}

unsafe extern "system" fn lyrics_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uid: usize,
    _ref_data: usize,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => {
            if LYRICS_LOCKED.load(Ordering::Relaxed) {
                return LRESULT(HTTRANSPARENT as isize);
            }
        }
        WM_NCCALCSIZE => return LRESULT(0),
        WM_NCPAINT => return LRESULT(0),
        WM_NCACTIVATE => return DefSubclassProc(hwnd, msg, wparam, LPARAM(-1)),
        WM_STYLECHANGING if lparam.0 != 0 => {
            let ss = &mut *(lparam.0 as *mut STYLESTRUCT);
            if wparam.0 as i32 == GWL_STYLE.0 {
                ss.styleNew = sanitize_style(ss.styleNew);
            } else if wparam.0 as i32 == GWL_EXSTYLE.0 {
                ss.styleNew = sanitize_ex_style(ss.styleNew);
            }
            return LRESULT(0);
        }
        WM_SHOWWINDOW if wparam.0 != 0 => {
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            enforce_lyrics_styles_raw(hwnd);
            return res;
        }
        WM_DPICHANGED => {
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            enforce_lyrics_styles_raw(hwnd);
            let _ = sync_island_webview_size(hwnd.0 as isize);
            return res;
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

fn to_hwnd(raw: isize) -> Result<HWND, PlatformError> {
    if raw == 0 {
        return Err(PlatformError::InvalidHwnd);
    }
    Ok(HWND(raw as *mut core::ffi::c_void))
}

pub fn configure_lyrics_window(hwnd_raw: isize, locked: bool) -> Result<(), PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    LYRICS_LOCKED.store(locked, Ordering::Relaxed);
    unsafe {
        let initial_ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        LYRICS_HAD_LAYERED.store((initial_ex & WS_EX_LAYERED.0) != 0, Ordering::Relaxed);
        if !SetWindowSubclass(hwnd, Some(lyrics_subclass_proc), LYRICS_SUBCLASS_ID, 0).as_bool() {
            warn!(
                "SetWindowSubclass failed for lyrics overlay window hwnd={} (must run on UI thread)",
                hwnd_raw
            );
        }
        enforce_lyrics_styles_raw(hwnd);
        clear_window_redirection_bitmap(hwnd);
    }
    debug!("configured lyrics overlay hwnd={} locked={}", hwnd_raw, locked);
    Ok(())
}

pub fn show_lyrics_window_noactivate(hwnd_raw: isize) -> Result<(), PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    unsafe {
        enforce_lyrics_styles_raw(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        enforce_lyrics_styles_raw(hwnd);
    }
    let _ = sync_island_webview_size(hwnd_raw);
    Ok(())
}

pub fn set_lyrics_click_through(hwnd_raw: isize, locked: bool) -> Result<(), PlatformError> {
    LYRICS_LOCKED.store(locked, Ordering::Relaxed);
    let hwnd = to_hwnd(hwnd_raw)?;
    unsafe {
        if locked && GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let next = sanitize_ex_style(ex);
        if next != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
            if locked && (ex & WS_EX_LAYERED.0) == 0 {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            }
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
    Ok(())
}

pub fn compute_lyrics_overlay_physical_rect(
    work: MonitorWorkArea,
    ratio_x: f64,
    ratio_y: f64,
    logical_w: f64,
    logical_h: f64,
) -> (i32, i32, i32, i32) {
    let scale = work.scale();
    let max_lw = (work.logical_width() - 24.0).max(240.0);
    let lw = logical_w.clamp(240.0, max_lw);
    let lh = logical_h.clamp(120.0, 320.0);

    let pw = (lw * scale).round().max(1.0) as i32;
    let ph = (lh * scale).round().max(1.0) as i32;
    let margin = (LYRICS_OVERLAY_MARGIN_DP * scale).round() as i32;

    let rx = ratio_x.clamp(0.0, 1.0);
    let ry = ratio_y.clamp(0.0, 1.0);

    let avail_w = (work.width() - pw).max(0);
    let avail_h = (work.height() - ph - margin).max(0);

    let px = work.left + (rx * avail_w as f64).round() as i32;
    let py = work.top + (ry * avail_h as f64).round() as i32;
    (px, py, pw, ph)
}

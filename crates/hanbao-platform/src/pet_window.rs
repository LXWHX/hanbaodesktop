use hanbao_core::DockEdge;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use thiserror::Error;
use tracing::{debug, warn};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
    DWMWA_EXCLUDED_FROM_PEEK, DWMWA_NCRENDERING_POLICY, DWMWA_TRANSITIONS_FORCEDISABLED,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, SetWindowRgn, HRGN, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, SetForegroundWindow,
    SetWindowDisplayAffinity,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, GWL_STYLE, HTTRANSPARENT,
    HWND_TOPMOST, MA_NOACTIVATE, SM_SWAPBUTTON, STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCHITTEST, WM_NCPAINT,
    WM_SHOWWINDOW,
    WM_STYLECHANGING, WS_BORDER, WS_CAPTION, WS_DLGFRAME, WS_EX_ACCEPTFILES, WS_EX_APPWINDOW,
    WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    WS_EX_WINDOWEDGE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

const PET_SUBCLASS_ID: usize = 0x4842_5045; // "HBPE"

pub const CAPSULE_PAD_ALONG: f64 = 36.0;
pub const CAPSULE_HORIZ_W: f64 = 320.0;
pub const CAPSULE_HORIZ_H: f64 = 52.0;
pub const CAPSULE_HORIZ_MAX_H: f64 = 136.0;
pub const CAPSULE_HORIZ_MAX_VIS_W: f64 = 1080.0;
pub const CAPSULE_VERT_W: f64 = 58.0;
pub const CAPSULE_VERT_H: f64 = 204.0;
pub const CAPSULE_VERT_MAX_VIS_H: f64 = 820.0;
pub const ISLAND_OPEN_W: f64 = 800.0;
pub const ISLAND_OPEN_H: f64 = 482.0;
pub const CAPSULE_HORIZ_VIS_W: f64 = 284.0;
pub const CAPSULE_HORIZ_VIS_H: f64 = 32.0;
pub const CAPSULE_VERT_VIS_W: f64 = 36.0;
pub const CAPSULE_VERT_VIS_H: f64 = 168.0;
pub const ISLAND_PANEL_W: f64 = 480.0;
pub const ISLAND_PANEL_H: f64 = 252.0;
pub const ISLAND_PANEL_MAX_H: f64 = 416.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitHitTestConfig {
    pub burger_radius: f64,
    pub ring_inner_r: f64,
    pub ring_outer_r: f64,
    pub tunnel_half_w: f64,
    pub tunnel_center_y_offset: f64,
    pub tunnel_half_h: f64,
}

static ORBIT_HIT_TEST_MAP: OnceLock<Mutex<HashMap<isize, OrbitHitTestConfig>>> = OnceLock::new();
static ALLOW_PET_ACTIVATE_HWNDS: OnceLock<Mutex<HashSet<isize>>> = OnceLock::new();

fn allow_pet_activate_hwnds() -> &'static Mutex<HashSet<isize>> {
    ALLOW_PET_ACTIVATE_HWNDS.get_or_init(|| Mutex::new(HashSet::new()))
}

fn is_pet_activate_allowed(hwnd_raw: isize) -> bool {
    allow_pet_activate_hwnds()
        .lock()
        .ok()
        .map(|s| s.contains(&hwnd_raw))
        .unwrap_or(false)
}

fn orbit_hit_test_map() -> &'static Mutex<HashMap<isize, OrbitHitTestConfig>> {
    ORBIT_HIT_TEST_MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn get_pet_orbit_hit_test_config(hwnd_raw: isize) -> Option<OrbitHitTestConfig> {
    orbit_hit_test_map()
        .lock()
        .ok()
        .and_then(|map| map.get(&hwnd_raw).copied())
}

pub fn set_pet_orbit_hit_test_config(hwnd_raw: isize, cfg: Option<OrbitHitTestConfig>) {
    if let Ok(mut map) = orbit_hit_test_map().lock() {
        match cfg {
            Some(c) => {
                map.insert(hwnd_raw, c);
            }
            None => {
                map.remove(&hwnd_raw);
            }
        }
    }
    if cfg.is_none() && hwnd_raw != 0 {
        let _ = set_pet_click_through(hwnd_raw, false);
    }
}

pub fn hit_test_orbit_point(
    local_x: f64,
    local_y: f64,
    win_w: f64,
    win_h: f64,
    scale: f64,
    cfg: &OrbitHitTestConfig,
) -> bool {
    let s = scale.max(0.5);
    let dx = (local_x - win_w * 0.5) / s;
    let dy = (local_y - win_h * 0.5) / s;
    let r = dx.hypot(dy);
    if r <= cfg.burger_radius {
        return true;
    }
    if r >= cfg.ring_inner_r && r <= cfg.ring_outer_r {
        return true;
    }
    dx.abs() <= cfg.tunnel_half_w && (dy - cfg.tunnel_center_y_offset).abs() <= cfg.tunnel_half_h
}

pub fn set_pet_click_through(hwnd_raw: isize, click_through: bool) -> Result<(), PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let has_trans = (ex & WS_EX_TRANSPARENT.0) != 0;
        if has_trans == click_through {
            return Ok(());
        }
        let next = if click_through {
            ex | WS_EX_TRANSPARENT.0
        } else {
            ex & !WS_EX_TRANSPARENT.0
        };
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
    }
    Ok(())
}

pub fn update_pet_orbit_click_through(hwnd_raw: isize, cursor_phys_x: i32, cursor_phys_y: i32) {
    let Some(cfg) = get_pet_orbit_hit_test_config(hwnd_raw) else {
        let _ = set_pet_click_through(hwnd_raw, false);
        return;
    };
    let Ok((rx, ry, rw, rh)) = get_window_physical_rect(hwnd_raw) else {
        return;
    };
    if cursor_phys_x < rx
        || cursor_phys_x >= rx + rw
        || cursor_phys_y < ry
        || cursor_phys_y >= ry + rh
    {
        let _ = set_pet_click_through(hwnd_raw, false);
        return;
    }
    let scale = (window_dpi(hwnd_raw) as f64) / 96.0;
    let hit = hit_test_orbit_point(
        (cursor_phys_x - rx) as f64,
        (cursor_phys_y - ry) as f64,
        rw as f64,
        rh as f64,
        scale,
        &cfg,
    );
    let _ = set_pet_click_through(hwnd_raw, !hit);
}

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("invalid window handle")]
    InvalidHwnd,
    #[error("win32 operation failed: {0}")]
    Win32(#[from] windows::core::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorWorkArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub dpi: u32,
}

impl MonitorWorkArea {
    pub fn scale(&self) -> f64 {
        (self.dpi as f64) / 96.0
    }
    pub fn width(&self) -> i32 {
        (self.right - self.left).max(1)
    }
    pub fn height(&self) -> i32 {
        (self.bottom - self.top).max(1)
    }
    pub fn logical_left(&self) -> f64 {
        (self.left as f64) / self.scale()
    }
    pub fn logical_top(&self) -> f64 {
        (self.top as f64) / self.scale()
    }
    pub fn logical_right(&self) -> f64 {
        (self.right as f64) / self.scale()
    }
    pub fn logical_bottom(&self) -> f64 {
        (self.bottom as f64) / self.scale()
    }
    pub fn logical_width(&self) -> f64 {
        (self.width() as f64) / self.scale()
    }
    pub fn logical_height(&self) -> f64 {
        (self.height() as f64) / self.scale()
    }
}

#[inline]
fn to_hwnd(raw: isize) -> Result<HWND, PlatformError> {
    if raw == 0 {
        return Err(PlatformError::InvalidHwnd);
    }
    Ok(HWND(raw as *mut core::ffi::c_void))
}

const STRIP_PET_STYLE_MASK: u32 = WS_CAPTION.0
    | WS_BORDER.0
    | WS_DLGFRAME.0
    | WS_THICKFRAME.0
    | WS_SYSMENU.0
    | WS_MINIMIZEBOX.0
    | WS_MAXIMIZEBOX.0;

const STRIP_PET_EX_MASK: u32 = WS_EX_APPWINDOW.0
    | WS_EX_WINDOWEDGE.0
    | WS_EX_CLIENTEDGE.0
    | WS_EX_DLGMODALFRAME.0
    | WS_EX_ACCEPTFILES.0;

#[inline]
fn sanitize_pet_style(style: u32) -> u32 {
    (style | WS_POPUP.0) & !STRIP_PET_STYLE_MASK
}

#[inline]
fn sanitize_pet_ex_style(ex: u32, allow_activate: bool) -> u32 {
    let base = (ex | WS_EX_TOOLWINDOW.0) & !STRIP_PET_EX_MASK;
    if allow_activate {
        base & !WS_EX_NOACTIVATE.0
    } else {
        base | WS_EX_NOACTIVATE.0
    }
}

unsafe fn enforce_pet_styles_raw(hwnd: HWND) {
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    let want_style = sanitize_pet_style(style);
    let mut changed = false;
    if want_style != style {
        SetWindowLongPtrW(hwnd, GWL_STYLE, want_style as isize);
        changed = true;
    }

    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let want_ex = sanitize_pet_ex_style(ex, is_pet_activate_allowed(hwnd.0 as isize));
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

unsafe extern "system" fn pet_subclass_proc(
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
        WM_NCHITTEST => {
            if let Some(cfg) = get_pet_orbit_hit_test_config(hwnd.0 as isize) {
                let sx = (lp.0 & 0xFFFF) as i16 as i32;
                let sy = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut rect = RECT::default();
                if GetWindowRect(hwnd, &mut rect).is_ok() {
                    let dpi = GetDpiForWindow(hwnd);
                    let scale = if dpi == 0 { 1.0 } else { (dpi as f64) / 96.0 };
                    let hit = hit_test_orbit_point(
                        (sx - rect.left) as f64,
                        (sy - rect.top) as f64,
                        (rect.right - rect.left).max(1) as f64,
                        (rect.bottom - rect.top).max(1) as f64,
                        scale,
                        &cfg,
                    );
                    if !hit {
                        return LRESULT(HTTRANSPARENT as isize);
                    }
                }
            }
            DefSubclassProc(hwnd, msg, wp, lp)
        }
        WM_MOUSEACTIVATE => {
            if is_pet_activate_allowed(hwnd.0 as isize) {
                DefSubclassProc(hwnd, msg, wp, lp)
            } else {
                LRESULT(MA_NOACTIVATE as isize)
            }
        }
        WM_NCACTIVATE => DefSubclassProc(hwnd, msg, wp, LPARAM(-1)),
        WM_NCPAINT => LRESULT(0),
        WM_STYLECHANGING if lp.0 != 0 => {
            let ss = &mut *(lp.0 as *mut STYLESTRUCT);
            if wp.0 as i32 == GWL_STYLE.0 {
                ss.styleNew = sanitize_pet_style(ss.styleNew);
            } else if wp.0 as i32 == GWL_EXSTYLE.0 {
                ss.styleNew =
                    sanitize_pet_ex_style(ss.styleNew, is_pet_activate_allowed(hwnd.0 as isize));
            }
            LRESULT(0)
        }
        WM_SHOWWINDOW if wp.0 != 0 => {
            let res = DefSubclassProc(hwnd, msg, wp, lp);
            enforce_pet_styles_raw(hwnd);
            res
        }
        _ => DefSubclassProc(hwnd, msg, wp, lp),
    }
}

/// Temporarily allow or disallow Win32 keyboard activation for a single frameless pet window
/// (used by `pet-menu` while text inputs are focused; never affects the main floating pet window).
pub fn set_pet_window_input_focus(hwnd_raw: isize, active: bool) -> Result<(), PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    if let Ok(mut set) = allow_pet_activate_hwnds().lock() {
        if active {
            set.insert(hwnd_raw);
        } else {
            set.remove(&hwnd_raw);
        }
    }
    unsafe {
        enforce_pet_styles_raw(hwnd);
        if active {
            let _ = SetForegroundWindow(hwnd);
        }
    }
    Ok(())
}

pub fn window_dpi(hwnd_raw: isize) -> u32 {
    let Ok(hwnd) = to_hwnd(hwnd_raw) else {
        return 96;
    };
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        if dpi == 0 {
            96
        } else {
            dpi
        }
    }
}

/// Returns physical cursor coordinates `(x, y)` in Windows virtual-screen space.
pub fn cursor_screen_physical() -> Option<(i32, i32)> {
    let mut pt = POINT::default();
    unsafe {
        if GetCursorPos(&mut pt).is_ok() {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }
}

/// Returns whether the primary mouse button (left, or right if swapped in Windows) is currently down.
pub fn is_primary_mouse_down() -> bool {
    unsafe {
        let swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0;
        let vk = if swapped { VK_RBUTTON } else { VK_LBUTTON };
        (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0
    }
}

/// Configure the pet HWND with frameless `WS_POPUP`, `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`,
/// topmost Z-order, DWM NC rendering disabled, and clear any Win32 HRGN clipping.
pub fn configure_pet_window(hwnd_raw: isize) -> Result<(), PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    unsafe {
        if !SetWindowSubclass(hwnd, Some(pet_subclass_proc), PET_SUBCLASS_ID, 0).as_bool() {
            warn!("SetWindowSubclass failed for pet window");
        }
        // Explicitly clear any window region so no invisible circular clipping cuts off the burger.
        let _ = SetWindowRgn(hwnd, HRGN::default(), true);
        enforce_pet_styles_raw(hwnd);
        let final_style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let final_ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        debug!(
            "configured pet window (unclipped): style=0x{:08X} ex=0x{:08X}",
            final_style, final_ex
        );
    }
    Ok(())
}

pub fn clear_pet_region(hwnd_raw: isize) -> Result<(), PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    unsafe {
        let _ = SetWindowRgn(hwnd, HRGN::default(), true);
    }
    Ok(())
}

pub fn set_window_exclude_from_capture(hwnd_raw: isize, exclude: bool) -> Result<(), PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    let affinity = if exclude {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    unsafe {
        SetWindowDisplayAffinity(hwnd, affinity)?;
    }
    Ok(())
}

pub fn show_pet_window_noactivate(hwnd_raw: isize) -> Result<(), PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    unsafe {
        enforce_pet_styles_raw(hwnd);
        let _ = SetWindowRgn(hwnd, HRGN::default(), true);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        enforce_pet_styles_raw(hwnd);
    }
    let _ = crate::island_window::sync_island_webview_size(hwnd_raw);
    Ok(())
}

pub fn show_window_noactivate(hwnd_raw: isize) -> Result<(), PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
    Ok(())
}

pub fn hide_window_raw(hwnd_raw: isize) -> Result<(), PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
    Ok(())
}

pub fn set_pet_topmost_noactivate(hwnd_raw: isize) -> Result<(), PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    unsafe {
        enforce_pet_styles_raw(hwnd);
    }
    Ok(())
}

pub fn set_pet_logical_size_noactivate(
    hwnd_raw: isize,
    logical_size: i32,
) -> Result<(), PlatformError> {
    set_pet_logical_rect_noactivate(hwnd_raw, logical_size, logical_size)
}

pub fn set_pet_logical_rect_noactivate(
    hwnd_raw: isize,
    logical_w: i32,
    logical_h: i32,
) -> Result<(), PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    let dpi = window_dpi(hwnd_raw);
    let scale = (dpi as f64) / 96.0;
    let phys_w = ((logical_w.max(120) as f64) * scale).round() as i32;
    let phys_h = ((logical_h.max(120) as f64) * scale).round() as i32;
    let work = get_monitor_work_area_at_window_center(hwnd_raw)
        .or_else(|_| get_monitor_work_area(hwnd_raw))
        .ok();
    let cur = get_window_physical_rect(hwnd_raw).ok();
    let pos = match (cur, work) {
        (Some((ox, oy, ow, oh)), Some(w)) => {
            let cx = ox + ow / 2;
            let cy = oy + oh / 2;
            let nx = (cx - phys_w / 2).clamp(w.left, (w.right - phys_w).max(w.left));
            let ny = (cy - phys_h / 2).clamp(w.top, (w.bottom - phys_h).max(w.top));
            Some((nx, ny))
        }
        _ => None,
    };
    unsafe {
        if let Some((nx, ny)) = pos {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                nx,
                ny,
                phys_w,
                phys_h,
                SWP_NOACTIVATE,
            )?;
        } else {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                phys_w,
                phys_h,
                SWP_NOMOVE | SWP_NOACTIVATE,
            )?;
        }
        let _ = SetWindowRgn(hwnd, HRGN::default(), true);
    }
    let _ = crate::island_window::sync_island_webview_size(hwnd_raw);
    Ok(())
}

pub fn get_window_physical_rect(hwnd_raw: isize) -> Result<(i32, i32, i32, i32), PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    unsafe {
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect)?;
        Ok((
            rect.left,
            rect.top,
            (rect.right - rect.left).max(1),
            (rect.bottom - rect.top).max(1),
        ))
    }
}

pub fn set_window_physical_bounds_noactivate(
    hwnd_raw: isize,
    px: i32,
    py: i32,
    pw: i32,
    ph: i32,
) -> Result<(), PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    let pw = pw.max(1);
    let ph = ph.max(1);
    unsafe {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            px,
            py,
            pw,
            ph,
            SWP_NOACTIVATE,
        )?;
        // When moving across monitors with different DPIs, WM_DPICHANGED or Windows scaling
        // may adjust the size on the first SetWindowPos; enforce exact physical bounds once more.
        let mut actual = RECT::default();
        if GetWindowRect(hwnd, &mut actual).is_ok() {
            let aw = actual.right - actual.left;
            let ah = actual.bottom - actual.top;
            if actual.left != px || actual.top != py || aw != pw || ah != ph {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    px,
                    py,
                    pw,
                    ph,
                    SWP_NOACTIVATE,
                )?;
            }
        }
    }
    Ok(())
}

pub fn set_window_logical_bounds_noactivate(
    hwnd_raw: isize,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
) -> Result<(), PlatformError> {
    let dpi = window_dpi(hwnd_raw);
    let scale = (dpi as f64) / 96.0;
    let px = (logical_x * scale).round() as i32;
    let py = (logical_y * scale).round() as i32;
    let pw = (logical_w * scale).round().max(1.0) as i32;
    let ph = (logical_h * scale).round().max(1.0) as i32;
    set_window_physical_bounds_noactivate(hwnd_raw, px, py, pw, ph)
}

unsafe fn monitor_work_area_from_hmonitor(hmon: windows::Win32::Graphics::Gdi::HMONITOR) -> Result<MonitorWorkArea, PlatformError> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(hmon, &mut info).as_bool() {
        return Err(windows::core::Error::from_win32().into());
    }
    let mut dpi_x = 96u32;
    let mut dpi_y = 96u32;
    let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
    Ok(MonitorWorkArea {
        left: info.rcWork.left,
        top: info.rcWork.top,
        right: info.rcWork.right,
        bottom: info.rcWork.bottom,
        dpi: if dpi_x == 0 { 96 } else { dpi_x },
    })
}

/// Enumerate connected monitor work areas in physical screen coordinates.
pub fn enumerate_monitor_work_areas() -> Vec<MonitorWorkArea> {
    use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};

    unsafe extern "system" fn cb(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let out = &mut *(data.0 as *mut Vec<MonitorWorkArea>);
        if let Ok(area) = monitor_work_area_from_hmonitor(hmon) {
            out.push(area);
        }
        BOOL(1)
    }

    let mut out = Vec::<MonitorWorkArea>::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM((&mut out as *mut _) as isize));
    }
    out
}

/// Coalesces display re-enumeration on a dedicated background thread so remote desktop
/// switches never block the UI, and preserves the last valid layout on transient empty reads.
pub struct DisplayRefresh {
    request: std::sync::mpsc::SyncSender<bool>,
    result: std::sync::mpsc::Receiver<Vec<MonitorWorkArea>>,
    active: bool,
    invalidate: bool,
}

impl DisplayRefresh {
    pub fn start(initial: &[MonitorWorkArea], wake: impl Fn() + Send + 'static) -> Self {
        let (request, rx) = std::sync::mpsc::sync_channel(1);
        let (tx, result) = std::sync::mpsc::sync_channel(1);
        let mut previous = initial.to_vec();
        std::thread::Builder::new()
            .name("hanbao-displays".into())
            .spawn(move || {
                while let Ok(invalidate) = rx.recv() {
                    let next = enumerate_monitor_work_areas();
                    let changed = !next.is_empty() && next != previous;
                    if changed {
                        previous.clone_from(&next);
                    }
                    if tx.send(next).is_err() {
                        break;
                    }
                    if changed || invalidate {
                        wake();
                    }
                }
            })
            .ok();
        Self {
            request,
            result,
            active: false,
            invalidate: false,
        }
    }

    pub fn update(
        &mut self,
        displays: &mut Vec<MonitorWorkArea>,
        due: bool,
        changed: bool,
    ) -> bool {
        self.invalidate |= changed;
        let mut updated = false;
        if self.active {
            if let Ok(next) = self.result.try_recv() {
                self.active = false;
                // Discard stale results if another display change arrived during enumeration.
                if !self.invalidate && !next.is_empty() && *displays != next {
                    *displays = next;
                    updated = true;
                }
            }
        }
        if !self.active && (due || self.invalidate) && self.request.try_send(self.invalidate).is_ok()
        {
            self.active = true;
            self.invalidate = false;
        }
        updated
    }
}

/// Returns the monitor work area (`rcWork`) and DPI for the monitor hosting `hwnd_raw`.
pub fn get_monitor_work_area(hwnd_raw: isize) -> Result<MonitorWorkArea, PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        monitor_work_area_from_hmonitor(hmon)
    }
}

/// Returns the monitor work area at the physical center of `hwnd_raw`.
pub fn get_monitor_work_area_at_window_center(
    hwnd_raw: isize,
) -> Result<MonitorWorkArea, PlatformError> {
    let (x, y, w, h) = get_window_physical_rect(hwnd_raw)?;
    get_monitor_work_area_at_point(x + w / 2, y + h / 2)
}

/// Returns the monitor work area near physical screen point `(phys_x, phys_y)`.
pub fn get_monitor_work_area_at_point(
    phys_x: i32,
    phys_y: i32,
) -> Result<MonitorWorkArea, PlatformError> {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: phys_x, y: phys_y }, MONITOR_DEFAULTTONEAREST);
        monitor_work_area_from_hmonitor(hmon)
    }
}

/// Move the pet window directly in physical virtual-screen coordinates without activating it,
/// resolving the target monitor from the window center and keeping physical size synced to that monitor's DPI.
pub fn move_pet_window_physical_noactivate(
    hwnd_raw: isize,
    cand_phys_x: i32,
    cand_phys_y: i32,
    win_logical_size: i32,
    burger_logical_size: i32,
) -> Result<(i32, i32, MonitorWorkArea), PlatformError> {
    let (_, _, cur_w, cur_h) = get_window_physical_rect(hwnd_raw)?;
    let work = get_monitor_work_area_at_point(
        cand_phys_x + cur_w / 2,
        cand_phys_y + cur_h / 2,
    )?;
    let work_scale = work.scale();
    let win_size = win_logical_size.max(120);
    let burger_size = burger_logical_size.max(120).min(win_size);
    let extra_pad = ((win_size - burger_size) as f64) * 0.5;
    let target_phys_size = ((win_size as f64) * work_scale).round() as i32;

    let side_pad = ((38.0 + extra_pad) * work_scale).round() as i32;
    let top_pad = ((52.0 + extra_pad) * work_scale).round() as i32;
    let bottom_pad = ((28.0 + extra_pad) * work_scale).round() as i32;

    let min_x = work.left - side_pad;
    let max_x = (work.right - target_phys_size + side_pad).max(min_x);
    let min_y = work.top - top_pad;
    let max_y = (work.bottom - target_phys_size + bottom_pad).max(min_y);
    let clamped_x = cand_phys_x.clamp(min_x, max_x);
    let clamped_y = cand_phys_y.clamp(min_y, max_y);

    set_window_physical_bounds_noactivate(
        hwnd_raw,
        clamped_x,
        clamped_y,
        target_phys_size,
        target_phys_size,
    )?;
    let _ = crate::island_window::sync_island_webview_size(hwnd_raw);

    Ok((clamped_x, clamped_y, work))
}

/// Move the pet window in logical coordinates without activating it, clamping within `rcWork`
/// (with slight transparent-padding overhang so the visible burger silhouette can reach screen edges).
pub fn move_pet_window_noactivate(
    hwnd_raw: isize,
    logical_x: f64,
    logical_y: f64,
    burger_logical_size: i32,
) -> Result<(f64, f64), PlatformError> {
    let hwnd = to_hwnd(hwnd_raw)?;
    unsafe {
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect)?;
        let win_w = (rect.right - rect.left).max(1);
        let win_h = (rect.bottom - rect.top).max(1);

        let dpi = window_dpi(hwnd_raw);
        let scale = (dpi as f64) / 96.0;
        let cand_phys_x = (logical_x * scale).round() as i32;
        let cand_phys_y = (logical_y * scale).round() as i32;

        let work = get_monitor_work_area_at_point(
            cand_phys_x + win_w / 2,
            cand_phys_y + win_h / 2,
        )?;
        let work_scale = work.scale();
        let win_logical = (win_w as f64) / work_scale;
        let extra_pad = ((win_logical - (burger_logical_size.max(120) as f64)) * 0.5).max(0.0);

        let side_pad = ((38.0 + extra_pad) * work_scale).round() as i32;
        let top_pad = ((52.0 + extra_pad) * work_scale).round() as i32;
        let bottom_pad = ((28.0 + extra_pad) * work_scale).round() as i32;

        let min_x = work.left - side_pad;
        let max_x = (work.right - win_w + side_pad).max(min_x);
        let min_y = work.top - top_pad;
        let max_y = (work.bottom - win_h + bottom_pad).max(min_y);
        let clamped_x = cand_phys_x.clamp(min_x, max_x);
        let clamped_y = cand_phys_y.clamp(min_y, max_y);

        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            clamped_x,
            clamped_y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE,
        )?;

        Ok((clamped_x as f64 / work_scale, clamped_y as f64 / work_scale))
    }
}

/// Evaluates whether the floating pet is pushed against any screen edge (`Top`, `Bottom`, `Left`, `Right`)
/// to dock as a Dynamic Island capsule, using hysteresis to avoid jitter.
/// Returns `(Option<(DockEdge, dock_ratio)>, (safe_return_x, safe_return_y))`.
pub fn evaluate_edge_snap_zone(
    hwnd_raw: isize,
    logical_x: f64,
    logical_y: f64,
    win_logical_size: i32,
    burger_logical_size: i32,
    current_snap: Option<DockEdge>,
) -> (Option<(DockEdge, f64)>, (f64, f64)) {
    let win_size = win_logical_size.max(120) as f64;
    let burger_size = (burger_logical_size.max(120) as f64).min(win_size);
    let extra_pad = ((win_size - burger_size) * 0.5).max(0.0);
    let dpi = window_dpi(hwnd_raw);
    let scale = (dpi as f64) / 96.0;
    let half_phys = (win_size * scale * 0.5).round() as i32;
    let work = get_monitor_work_area_at_point(
        (logical_x * scale).round() as i32 + half_phys,
        (logical_y * scale).round() as i32 + half_phys,
    )
    .or_else(|_| get_monitor_work_area(hwnd_raw));

    let Ok(w) = work else {
        return (None, (logical_x, logical_y));
    };

    let wl = w.logical_left();
    let wt = w.logical_top();
    let wr = w.logical_right();
    let wb = w.logical_bottom();
    let ww = w.logical_width();
    let wh = w.logical_height();

    // Visible burger silhouette bounds inside the transparent SVG/orbit box.
    let vis_left = logical_x + extra_pad + burger_size * 0.17;
    let vis_right = logical_x + extra_pad + burger_size * 0.83;
    let vis_top = logical_y + extra_pad + burger_size * 0.24;
    let vis_bottom = logical_y + extra_pad + burger_size * 0.87;

    let cx = logical_x + win_size * 0.5;
    let cy = logical_y + win_size * 0.5;
    let horiz_ratio = ((cx - wl) / ww).clamp(0.08, 0.92);
    let vert_ratio = ((cy - wt) / wh).clamp(0.12, 0.88);

    // Gentle magnetic center snap when dropping near the horizontal/vertical midpoint.
    let snap_mid = |r: f64| if (r - 0.5).abs() < 0.035 { 0.5 } else { r };

    let thr_top = if current_snap == Some(DockEdge::Top) { 26.0 } else { 4.0 };
    let thr_left = if current_snap == Some(DockEdge::Left) { 26.0 } else { 4.0 };
    let thr_right = if current_snap == Some(DockEdge::Right) { 26.0 } else { 4.0 };
    let thr_bottom = if current_snap == Some(DockEdge::Bottom) { 26.0 } else { 4.0 };

    let snap = if vis_top <= wt + thr_top {
        Some((DockEdge::Top, snap_mid(horiz_ratio)))
    } else if vis_left <= wl + thr_left {
        Some((DockEdge::Left, snap_mid(vert_ratio)))
    } else if vis_right >= wr - thr_right {
        Some((DockEdge::Right, snap_mid(vert_ratio)))
    } else if vis_bottom >= wb - thr_bottom {
        Some((DockEdge::Bottom, snap_mid(horiz_ratio)))
    } else {
        None
    };

    let safe_x = logical_x.clamp(
        wl + 24.0 - extra_pad,
        (wr - win_size - 24.0 + extra_pad).max(wl + 24.0 - extra_pad),
    );
    let safe_y = logical_y.clamp(
        wt + 64.0 - extra_pad,
        (wb - win_size - 24.0 + extra_pad).max(wt + 64.0 - extra_pad),
    );
    (snap, (safe_x, safe_y))
}

/// Physical-coordinate snap-zone evaluation against a specific `MonitorWorkArea`.
/// Avoids any DPI mismatch when dragging across monitors with different scale factors.
pub fn evaluate_edge_snap_zone_physical(
    work: MonitorWorkArea,
    phys_x: i32,
    phys_y: i32,
    win_logical_size: i32,
    burger_logical_size: i32,
    current_snap: Option<DockEdge>,
) -> (Option<(DockEdge, f64)>, (i32, i32)) {
    let win_size = win_logical_size.max(120) as f64;
    let burger_size = (burger_logical_size.max(120) as f64).min(win_size);
    let extra_pad = ((win_size - burger_size) * 0.5).max(0.0);
    let scale = work.scale();
    let lx = ((phys_x - work.left) as f64) / scale;
    let ly = ((phys_y - work.top) as f64) / scale;
    let ww = work.logical_width();
    let wh = work.logical_height();

    // Visible burger silhouette bounds inside the transparent SVG/orbit box (monitor-relative logical px).
    let vis_left = lx + extra_pad + burger_size * 0.17;
    let vis_right = lx + extra_pad + burger_size * 0.83;
    let vis_top = ly + extra_pad + burger_size * 0.24;
    let vis_bottom = ly + extra_pad + burger_size * 0.87;

    let cx = lx + win_size * 0.5;
    let cy = ly + win_size * 0.5;
    let horiz_ratio = (cx / ww).clamp(0.08, 0.92);
    let vert_ratio = (cy / wh).clamp(0.12, 0.88);
    let snap_mid = |r: f64| if (r - 0.5).abs() < 0.035 { 0.5 } else { r };

    let thr_top = if current_snap == Some(DockEdge::Top) { 26.0 } else { 4.0 };
    let thr_left = if current_snap == Some(DockEdge::Left) { 26.0 } else { 4.0 };
    let thr_right = if current_snap == Some(DockEdge::Right) { 26.0 } else { 4.0 };
    let thr_bottom = if current_snap == Some(DockEdge::Bottom) { 26.0 } else { 4.0 };

    let snap = if vis_top <= thr_top {
        Some((DockEdge::Top, snap_mid(horiz_ratio)))
    } else if vis_left <= thr_left {
        Some((DockEdge::Left, snap_mid(vert_ratio)))
    } else if vis_right >= ww - thr_right {
        Some((DockEdge::Right, snap_mid(vert_ratio)))
    } else if vis_bottom >= wh - thr_bottom {
        Some((DockEdge::Bottom, snap_mid(horiz_ratio)))
    } else {
        None
    };

    let safe_lx = lx.clamp(
        24.0 - extra_pad,
        (ww - win_size - 24.0 + extra_pad).max(24.0 - extra_pad),
    );
    let safe_ly = ly.clamp(
        64.0 - extra_pad,
        (wh - win_size - 24.0 + extra_pad).max(64.0 - extra_pad),
    );
    let safe_px = work.left + (safe_lx * scale).round() as i32;
    let safe_py = work.top + (safe_ly * scale).round() as i32;
    (snap, (safe_px, safe_py))
}

/// Computes the docked Dynamic Island window rectangle `(x, y, w, h)` in logical coordinates
/// relative to `work` (and offset by `work.logical_left()/top()`) for both collapsed and open states.
pub fn compute_docked_island_rect(
    work: MonitorWorkArea,
    edge: DockEdge,
    ratio: f64,
    open: bool,
) -> (f64, f64, f64, f64) {
    let ww = work.logical_width();
    let wh = work.logical_height();
    let ratio = ratio.clamp(0.05, 0.95);

    let (w, h) = if open {
        (ISLAND_OPEN_W.min(ww), ISLAND_OPEN_H.min(wh))
    } else {
        match edge {
            DockEdge::Top | DockEdge::Bottom => (CAPSULE_HORIZ_W, CAPSULE_HORIZ_H),
            DockEdge::Left | DockEdge::Right => (CAPSULE_VERT_W, CAPSULE_VERT_H),
        }
    };

    let (rx, ry) = match edge {
        DockEdge::Top => (
            (ratio * ww - w * 0.5).clamp(0.0, (ww - w).max(0.0)),
            0.0,
        ),
        DockEdge::Bottom => (
            (ratio * ww - w * 0.5).clamp(0.0, (ww - w).max(0.0)),
            (wh - h).max(0.0),
        ),
        DockEdge::Left => (
            0.0,
            (ratio * wh - h * 0.5).clamp(0.0, (wh - h).max(0.0)),
        ),
        DockEdge::Right => (
            (ww - w).max(0.0),
            (ratio * wh - h * 0.5).clamp(0.0, (wh - h).max(0.0)),
        ),
    };

    (work.logical_left() + rx, work.logical_top() + ry, w, h)
}

/// Computes the docked Dynamic Island window rectangle `(px, py, pw, ph)` directly in physical
/// virtual-screen coordinates on `work`. Safe across monitors with different DPI scale factors.
pub fn compute_docked_island_physical_rect(
    work: MonitorWorkArea,
    edge: DockEdge,
    ratio: f64,
    open: bool,
) -> (i32, i32, i32, i32) {
    compute_docked_island_physical_rect_with_capsule(
        work,
        edge,
        ratio,
        open,
        CAPSULE_HORIZ_VIS_W,
        CAPSULE_VERT_VIS_H,
    )
}

/// Dynamic-capsule variant of `compute_docked_island_physical_rect` using measured visible pill dimensions.
pub fn compute_docked_island_physical_rect_with_capsule(
    work: MonitorWorkArea,
    edge: DockEdge,
    ratio: f64,
    open: bool,
    horiz_vis_w: f64,
    vert_vis_h: f64,
) -> (i32, i32, i32, i32) {
    compute_docked_island_physical_rect_with_capsule_h(
        work,
        edge,
        ratio,
        open,
        horiz_vis_w,
        vert_vis_h,
        CAPSULE_HORIZ_H,
    )
}

pub fn compute_docked_island_physical_rect_with_capsule_h(
    work: MonitorWorkArea,
    edge: DockEdge,
    ratio: f64,
    open: bool,
    horiz_vis_w: f64,
    vert_vis_h: f64,
    horiz_h: f64,
) -> (i32, i32, i32, i32) {
    let scale = work.scale();
    let ww = work.logical_width();
    let wh = work.logical_height();
    let ratio = ratio.clamp(0.05, 0.95);
    let h_vis = horiz_vis_w.clamp(140.0, CAPSULE_HORIZ_MAX_VIS_W);
    let v_vis = vert_vis_h.clamp(128.0, CAPSULE_VERT_MAX_VIS_H);
    let h_box = horiz_h.clamp(CAPSULE_HORIZ_H, CAPSULE_HORIZ_MAX_H);

    let (lw, lh) = if open {
        (ISLAND_OPEN_W.min(ww), ISLAND_OPEN_H.min(wh))
    } else {
        match edge {
            DockEdge::Top | DockEdge::Bottom => ((h_vis + CAPSULE_PAD_ALONG).min(ww), h_box),
            DockEdge::Left | DockEdge::Right => (CAPSULE_VERT_W, (v_vis + CAPSULE_PAD_ALONG).min(wh)),
        }
    };

    let pw = (lw * scale).round().max(1.0) as i32;
    let ph = (lh * scale).round().max(1.0) as i32;
    let phys_ww = work.width();
    let phys_wh = work.height();

    let (px, py) = match edge {
        DockEdge::Top => {
            let cx = (ratio * (phys_ww as f64) - (pw as f64) * 0.5).round() as i32;
            (
                work.left + cx.clamp(0, (phys_ww - pw).max(0)),
                work.top,
            )
        }
        DockEdge::Bottom => {
            let cx = (ratio * (phys_ww as f64) - (pw as f64) * 0.5).round() as i32;
            (
                work.left + cx.clamp(0, (phys_ww - pw).max(0)),
                work.bottom - ph,
            )
        }
        DockEdge::Left => {
            let cy = (ratio * (phys_wh as f64) - (ph as f64) * 0.5).round() as i32;
            (
                work.left,
                work.top + cy.clamp(0, (phys_wh - ph).max(0)),
            )
        }
        DockEdge::Right => {
            let cy = (ratio * (phys_wh as f64) - (ph as f64) * 0.5).round() as i32;
            (
                work.right - pw,
                work.top + cy.clamp(0, (phys_wh - ph).max(0)),
            )
        }
    };

    (px, py, pw, ph)
}

/// Returns the visible collapsed capsule's top-left logical offset `(dx, dy)` inside the expanded
/// island window canvas so Stage-2 morph starts from the exact screen pixel of the capsule.
pub fn compute_capsule_in_open_offset(
    work: MonitorWorkArea,
    edge: DockEdge,
    ratio: f64,
) -> (f64, f64) {
    compute_capsule_in_open_offset_with_capsule(
        work,
        edge,
        ratio,
        CAPSULE_HORIZ_VIS_W,
        CAPSULE_VERT_VIS_H,
    )
}

/// Dynamic-capsule variant of `compute_capsule_in_open_offset` using measured visible pill dimensions.
pub fn compute_capsule_in_open_offset_with_capsule(
    work: MonitorWorkArea,
    edge: DockEdge,
    ratio: f64,
    horiz_vis_w: f64,
    vert_vis_h: f64,
) -> (f64, f64) {
    compute_capsule_in_open_offset_with_capsule_h(
        work,
        edge,
        ratio,
        horiz_vis_w,
        vert_vis_h,
        CAPSULE_HORIZ_H,
    )
}

/// Height-aware variant of `compute_capsule_in_open_offset_with_capsule` so multi-row horizontal
/// capsules (e.g., stacked/inner-screen lyrics) morph from their exact screen pixel position.
pub fn compute_capsule_in_open_offset_with_capsule_h(
    work: MonitorWorkArea,
    edge: DockEdge,
    ratio: f64,
    horiz_vis_w: f64,
    vert_vis_h: f64,
    horiz_h: f64,
) -> (f64, f64) {
    let ww = work.logical_width();
    let wh = work.logical_height();
    let ratio = ratio.clamp(0.05, 0.95);
    let open_w = ISLAND_OPEN_W.min(ww);
    let open_h = ISLAND_OPEN_H.min(wh);
    let h_vis = horiz_vis_w.clamp(140.0, CAPSULE_HORIZ_MAX_VIS_W);
    let v_vis = vert_vis_h.clamp(128.0, CAPSULE_VERT_MAX_VIS_H);
    let h_box = horiz_h.clamp(CAPSULE_HORIZ_H, CAPSULE_HORIZ_MAX_H);
    let vis_h = (h_box - 20.0).max(CAPSULE_HORIZ_VIS_H);

    let (cap_w, cap_h) = match edge {
        DockEdge::Top | DockEdge::Bottom => ((h_vis + CAPSULE_PAD_ALONG).min(ww), h_box),
        DockEdge::Left | DockEdge::Right => (CAPSULE_VERT_W, (v_vis + CAPSULE_PAD_ALONG).min(wh)),
    };

    let (cap_win_x, cap_win_y) = match edge {
        DockEdge::Top => ((ratio * ww - cap_w * 0.5).clamp(0.0, (ww - cap_w).max(0.0)), 0.0),
        DockEdge::Bottom => ((ratio * ww - cap_w * 0.5).clamp(0.0, (ww - cap_w).max(0.0)), (wh - cap_h).max(0.0)),
        DockEdge::Left => (0.0, (ratio * wh - cap_h * 0.5).clamp(0.0, (wh - cap_h).max(0.0))),
        DockEdge::Right => ((ww - cap_w).max(0.0), (ratio * wh - cap_h * 0.5).clamp(0.0, (wh - cap_h).max(0.0))),
    };

    let (open_win_x, open_win_y) = match edge {
        DockEdge::Top => ((ratio * ww - open_w * 0.5).clamp(0.0, (ww - open_w).max(0.0)), 0.0),
        DockEdge::Bottom => ((ratio * ww - open_w * 0.5).clamp(0.0, (ww - open_w).max(0.0)), (wh - open_h).max(0.0)),
        DockEdge::Left => (0.0, (ratio * wh - open_h * 0.5).clamp(0.0, (wh - open_h).max(0.0))),
        DockEdge::Right => ((ww - open_w).max(0.0), (ratio * wh - open_h * 0.5).clamp(0.0, (wh - open_h).max(0.0))),
    };

    let (vis_dx, vis_dy) = match edge {
        DockEdge::Top => (CAPSULE_PAD_ALONG * 0.5, 6.0),
        DockEdge::Bottom => (
            CAPSULE_PAD_ALONG * 0.5,
            h_box - 6.0 - vis_h,
        ),
        DockEdge::Left => (6.0, CAPSULE_PAD_ALONG * 0.5),
        DockEdge::Right => (
            CAPSULE_VERT_W - 6.0 - CAPSULE_VERT_VIS_W,
            CAPSULE_PAD_ALONG * 0.5,
        ),
    };

    (
        (cap_win_x + vis_dx) - open_win_x,
        (cap_win_y + vis_dy) - open_win_y,
    )
}

/// Computes perpendicular distance (in logical px) from the given docked screen edge
/// and updated edge-parallel ratio `0.0..=1.0` for a physical cursor point.
pub fn evaluate_capsule_drag_point(
    work: MonitorWorkArea,
    edge: DockEdge,
    phys_x: i32,
    phys_y: i32,
) -> (f64, f64, f64, f64) {
    let scale = work.scale();
    let lx = (phys_x as f64) / scale;
    let ly = (phys_y as f64) / scale;
    let wl = work.logical_left();
    let wt = work.logical_top();
    let wr = work.logical_right();
    let wb = work.logical_bottom();
    let ww = work.logical_width();
    let wh = work.logical_height();

    let snap_mid = |r: f64| if (r - 0.5).abs() < 0.025 { 0.5 } else { r };

    let (dist_from_edge, ratio) = match edge {
        DockEdge::Top => ((ly - wt).max(0.0), snap_mid(((lx - wl) / ww).clamp(0.08, 0.92))),
        DockEdge::Bottom => ((wb - ly).max(0.0), snap_mid(((lx - wl) / ww).clamp(0.08, 0.92))),
        DockEdge::Left => ((lx - wl).max(0.0), snap_mid(((ly - wt) / wh).clamp(0.12, 0.88))),
        DockEdge::Right => ((wr - lx).max(0.0), snap_mid(((ly - wt) / wh).clamp(0.12, 0.88))),
    };

    (dist_from_edge, ratio, lx, ly)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_dock_stays_on_target_monitor_across_mixed_dpi() {
        let mon1 = MonitorWorkArea { left: 0, top: 0, right: 1920, bottom: 1040, dpi: 96 };
        let mon2 = MonitorWorkArea { left: -2560, top: 0, right: 0, bottom: 1400, dpi: 144 };

        let (x1, y1, w1, h1) = compute_docked_island_physical_rect(mon1, DockEdge::Top, 0.5, false);
        assert!(x1 >= mon1.left && x1 + w1 <= mon1.right);
        assert_eq!(y1, mon1.top);
        assert_eq!((w1, h1), (320, 52));

        let (x2, y2, w2, h2) = compute_docked_island_physical_rect(mon2, DockEdge::Top, 0.5, true);
        assert!(x2 >= mon2.left && x2 + w2 <= mon2.right);
        assert_eq!(y2, mon2.top);
        assert_eq!((w2, h2), ((ISLAND_OPEN_W * 1.5) as i32, (ISLAND_OPEN_H * 1.5) as i32));
    }

    #[test]
    fn capsule_offset_aligns_center_in_open_canvas() {
        let mon = MonitorWorkArea { left: 0, top: 0, right: 1920, bottom: 1040, dpi: 96 };
        let (dx, dy) = compute_capsule_in_open_offset(mon, DockEdge::Top, 0.5);
        assert!((dx - (ISLAND_OPEN_W - CAPSULE_HORIZ_VIS_W) * 0.5).abs() < 1e-6);
        assert!((dy - 6.0).abs() < 1e-6);
    }

    #[test]
    fn physical_snap_zone_detects_edges_on_secondary_monitor() {
        let mon2 = MonitorWorkArea { left: 1920, top: 0, right: 4480, bottom: 1400, dpi: 144 };
        let (snap, (safe_x, safe_y)) =
            evaluate_edge_snap_zone_physical(mon2, 1920 + 600, -78, 220, 220, None);
        assert!(matches!(snap, Some((DockEdge::Top, _))));
        assert!(safe_x >= mon2.left && safe_y > mon2.top);
    }

    #[test]
    fn orbit_hit_test_polar_and_tunnel_regions() {
        let cfg = OrbitHitTestConfig {
            burger_radius: 90.0,
            ring_inner_r: 118.0,
            ring_outer_r: 164.0,
            tunnel_half_w: 96.0,
            tunnel_center_y_offset: -140.0,
            tunnel_half_h: 22.0,
        };
        // 340x340 logical at 150% DPI -> 510x510 physical
        let w = 510.0;
        let h = 510.0;
        let s = 1.5;
        let to_phys = |dx: f64, dy: f64| (w * 0.5 + dx * s, h * 0.5 + dy * s);

        // Center burger
        let (bx, by) = to_phys(0.0, 0.0);
        assert!(hit_test_orbit_point(bx, by, w, h, s, &cfg));
        // Moat gap between burger and ring (r = 104)
        let (mx, my) = to_phys(104.0, 0.0);
        assert!(!hit_test_orbit_point(mx, my, w, h, s, &cfg));
        // Ring band (r = 140)
        let (rx, ry) = to_phys(0.0, 140.0);
        assert!(hit_test_orbit_point(rx, ry, w, h, s, &cfg));
        // Top tunnel capsule
        let (tx, ty) = to_phys(72.0, -140.0);
        assert!(hit_test_orbit_point(tx, ty, w, h, s, &cfg));
        // Outer transparent corner
        assert!(!hit_test_orbit_point(8.0, 8.0, w, h, s, &cfg));
    }

    #[test]
    fn orbit_mode_snap_zone_uses_inner_burger_silhouette() {
        let mon = MonitorWorkArea { left: 0, top: 0, right: 1920, bottom: 1040, dpi: 96 };
        // Orbit window is 340px with inner burger 220px (extra_pad = 60px).
        // vis_top = ly + 60 + 220*0.24 = ly + 112.8; at ly = -110 -> vis_top = 2.8 <= 4.0 -> Top snap!
        let (snap, (safe_x, safe_y)) =
            evaluate_edge_snap_zone_physical(mon, 400, -110, 340, 220, None);
        assert!(matches!(snap, Some((DockEdge::Top, _))));
        assert!(safe_x >= 0 && safe_y >= 4);
    }

    #[test]
    fn dynamic_capsule_widths_stay_centered_and_aligned() {
        let mon = MonitorWorkArea { left: 0, top: 0, right: 1920, bottom: 1040, dpi: 96 };
        for vis_w in [180.0_f64, 440.0_f64] {
            let (px, py, pw, ph) =
                compute_docked_island_physical_rect_with_capsule(mon, DockEdge::Top, 0.5, false, vis_w, 168.0);
            assert!(px >= mon.left && px + pw <= mon.right);
            assert_eq!(py, mon.top);
            assert_eq!(pw, (vis_w + CAPSULE_PAD_ALONG) as i32);
            assert_eq!(ph, CAPSULE_HORIZ_H as i32);
            let center_x = px as f64 + (pw as f64) * 0.5;
            assert!((center_x - 960.0).abs() <= 1.0);

            let (dx, dy) =
                compute_capsule_in_open_offset_with_capsule(mon, DockEdge::Top, 0.5, vis_w, 168.0);
            assert!((dx - (ISLAND_OPEN_W - vis_w) * 0.5).abs() < 1e-6);
            assert!((dy - 6.0).abs() < 1e-6);
        }
    }

    #[test]
    fn display_refresh_keeps_last_layout_and_coalesces_changes_while_busy() {
        let (request, requests) = std::sync::mpsc::sync_channel(1);
        let (tx, result) = std::sync::mpsc::sync_channel(1);
        let mut refresh = DisplayRefresh {
            request,
            result,
            active: false,
            invalidate: false,
        };
        let first = MonitorWorkArea { left: 0, top: 0, right: 1920, bottom: 1080, dpi: 96 };
        let next = MonitorWorkArea { dpi: 144, ..first };
        let mut displays = vec![first];

        assert!(!refresh.update(&mut displays, true, false));
        assert_eq!(requests.try_recv(), Ok(false));

        for _ in 0..100 {
            assert!(!refresh.update(&mut displays, true, true));
        }
        assert!(requests.try_recv().is_err());

        // Result arrived while invalidated -> discarded and triggers one fresh re-query.
        tx.try_send(vec![next]).unwrap();
        assert!(!refresh.update(&mut displays, false, false));
        assert_eq!(requests.try_recv(), Ok(true));

        // Empty transient list keeps previous valid layout.
        tx.try_send(Vec::new()).unwrap();
        assert!(!refresh.update(&mut displays, true, false));
        assert_eq!(displays, vec![first]);
        assert_eq!(requests.try_recv(), Ok(false));

        // Valid fresh result updates layout.
        tx.try_send(vec![next]).unwrap();
        assert!(refresh.update(&mut displays, false, false));
        assert_eq!(displays, vec![next]);
        assert!(requests.try_recv().is_err());
    }
}

use hanbao_core::DockEdge;
use thiserror::Error;
use tracing::{debug, warn};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, SetWindowRgn, HRGN, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, SetWindowDisplayAffinity,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST,
    MA_NOACTIVATE, SM_SWAPBUTTON, STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_MOUSEACTIVATE,
    WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCPAINT, WM_SHOWWINDOW, WM_STYLECHANGING, WS_BORDER,
    WS_CAPTION, WS_DLGFRAME, WS_EX_ACCEPTFILES, WS_EX_APPWINDOW, WS_EX_CLIENTEDGE,
    WS_EX_DLGMODALFRAME, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_WINDOWEDGE, WS_MAXIMIZEBOX,
    WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

const PET_SUBCLASS_ID: usize = 0x4842_5045; // "HBPE"

pub const CAPSULE_PAD_ALONG: f64 = 36.0;
pub const CAPSULE_HORIZ_W: f64 = 320.0;
pub const CAPSULE_HORIZ_H: f64 = 52.0;
pub const CAPSULE_VERT_W: f64 = 58.0;
pub const CAPSULE_VERT_H: f64 = 204.0;
pub const ISLAND_OPEN_W: f64 = 592.0;
pub const ISLAND_OPEN_H: f64 = 404.0;
pub const CAPSULE_HORIZ_VIS_W: f64 = 284.0;
pub const CAPSULE_HORIZ_VIS_H: f64 = 32.0;
pub const CAPSULE_VERT_VIS_W: f64 = 36.0;
pub const CAPSULE_VERT_VIS_H: f64 = 168.0;
pub const ISLAND_PANEL_W: f64 = 480.0;
pub const ISLAND_PANEL_H: f64 = 252.0;
pub const ISLAND_PANEL_MAX_H: f64 = 368.0;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("invalid window handle")]
    InvalidHwnd,
    #[error("win32 operation failed: {0}")]
    Win32(#[from] windows::core::Error),
}

#[derive(Debug, Clone, Copy)]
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
fn sanitize_pet_ex_style(ex: u32) -> u32 {
    (ex | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) & !STRIP_PET_EX_MASK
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
    let want_ex = sanitize_pet_ex_style(ex);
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
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCACTIVATE => DefSubclassProc(hwnd, msg, wp, LPARAM(-1)),
        WM_NCPAINT => LRESULT(0),
        WM_STYLECHANGING if lp.0 != 0 => {
            let ss = &mut *(lp.0 as *mut STYLESTRUCT);
            if wp.0 as i32 == GWL_STYLE.0 {
                ss.styleNew = sanitize_pet_style(ss.styleNew);
            } else if wp.0 as i32 == GWL_EXSTYLE.0 {
                ss.styleNew = sanitize_pet_ex_style(ss.styleNew);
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
    let hwnd = to_hwnd(hwnd_raw)?;
    let dpi = window_dpi(hwnd_raw);
    let scale = (dpi as f64) / 96.0;
    let phys = ((logical_size.max(120) as f64) * scale).round() as i32;
    unsafe {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            phys,
            phys,
            SWP_NOMOVE | SWP_NOACTIVATE,
        )?;
        let _ = SetWindowRgn(hwnd, HRGN::default(), true);
    }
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
    pet_logical_size: i32,
) -> Result<(i32, i32, MonitorWorkArea), PlatformError> {
    let (_, _, cur_w, cur_h) = get_window_physical_rect(hwnd_raw)?;
    let work = get_monitor_work_area_at_point(
        cand_phys_x + cur_w / 2,
        cand_phys_y + cur_h / 2,
    )?;
    let work_scale = work.scale();
    let target_phys_size = ((pet_logical_size.max(120) as f64) * work_scale).round() as i32;

    let side_pad = (38.0 * work_scale).round() as i32;
    let top_pad = (52.0 * work_scale).round() as i32;
    let bottom_pad = (28.0 * work_scale).round() as i32;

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

    Ok((clamped_x, clamped_y, work))
}

/// Move the pet window in logical coordinates without activating it, clamping within `rcWork`
/// (with slight transparent-padding overhang so the visible burger silhouette can reach screen edges).
pub fn move_pet_window_noactivate(
    hwnd_raw: isize,
    logical_x: f64,
    logical_y: f64,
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

        let side_pad = (38.0 * work_scale).round() as i32;
        let top_pad = (52.0 * work_scale).round() as i32;
        let bottom_pad = (28.0 * work_scale).round() as i32;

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
    pet_logical_size: i32,
    current_snap: Option<DockEdge>,
) -> (Option<(DockEdge, f64)>, (f64, f64)) {
    let size = pet_logical_size.max(120) as f64;
    let dpi = window_dpi(hwnd_raw);
    let scale = (dpi as f64) / 96.0;
    let half_phys = (size * scale * 0.5).round() as i32;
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

    // Visible burger silhouette bounds inside the transparent SVG box.
    let vis_left = logical_x + size * 0.17;
    let vis_right = logical_x + size * 0.83;
    let vis_top = logical_y + size * 0.24;
    let vis_bottom = logical_y + size * 0.87;

    let cx = logical_x + size * 0.5;
    let cy = logical_y + size * 0.5;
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

    let safe_x = logical_x.clamp(wl + 24.0, (wr - size - 24.0).max(wl + 24.0));
    let safe_y = logical_y.clamp(wt + 64.0, (wb - size - 24.0).max(wt + 64.0));
    (snap, (safe_x, safe_y))
}

/// Physical-coordinate snap-zone evaluation against a specific `MonitorWorkArea`.
/// Avoids any DPI mismatch when dragging across monitors with different scale factors.
pub fn evaluate_edge_snap_zone_physical(
    work: MonitorWorkArea,
    phys_x: i32,
    phys_y: i32,
    pet_logical_size: i32,
    current_snap: Option<DockEdge>,
) -> (Option<(DockEdge, f64)>, (i32, i32)) {
    let size = pet_logical_size.max(120) as f64;
    let scale = work.scale();
    let lx = ((phys_x - work.left) as f64) / scale;
    let ly = ((phys_y - work.top) as f64) / scale;
    let ww = work.logical_width();
    let wh = work.logical_height();

    // Visible burger silhouette bounds inside the transparent SVG box (monitor-relative logical px).
    let vis_left = lx + size * 0.17;
    let vis_right = lx + size * 0.83;
    let vis_top = ly + size * 0.24;
    let vis_bottom = ly + size * 0.87;

    let cx = lx + size * 0.5;
    let cy = ly + size * 0.5;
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

    let safe_lx = lx.clamp(24.0, (ww - size - 24.0).max(24.0));
    let safe_ly = ly.clamp(64.0, (wh - size - 24.0).max(64.0));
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
    let scale = work.scale();
    let ww = work.logical_width();
    let wh = work.logical_height();
    let ratio = ratio.clamp(0.05, 0.95);
    let h_vis = horiz_vis_w.clamp(140.0, 556.0);
    let v_vis = vert_vis_h.clamp(128.0, 368.0);

    let (lw, lh) = if open {
        (ISLAND_OPEN_W.min(ww), ISLAND_OPEN_H.min(wh))
    } else {
        match edge {
            DockEdge::Top | DockEdge::Bottom => ((h_vis + CAPSULE_PAD_ALONG).min(ww), CAPSULE_HORIZ_H),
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
    let ww = work.logical_width();
    let wh = work.logical_height();
    let ratio = ratio.clamp(0.05, 0.95);
    let open_w = ISLAND_OPEN_W.min(ww);
    let open_h = ISLAND_OPEN_H.min(wh);
    let h_vis = horiz_vis_w.clamp(140.0, 556.0);
    let v_vis = vert_vis_h.clamp(128.0, 368.0);

    let (cap_w, cap_h) = match edge {
        DockEdge::Top | DockEdge::Bottom => ((h_vis + CAPSULE_PAD_ALONG).min(ww), CAPSULE_HORIZ_H),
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
            CAPSULE_HORIZ_H - 6.0 - CAPSULE_HORIZ_VIS_H,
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
            evaluate_edge_snap_zone_physical(mon2, 1920 + 600, -78, 220, None);
        assert!(matches!(snap, Some((DockEdge::Top, _))));
        assert!(safe_x >= mon2.left && safe_y > mon2.top);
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
}

use crate::pet_window::PlatformError;
use hanbao_core::DockEdge;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tracing::{debug, warn};
use windows::core::{s, w, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, BOOL, COLORREF, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_BORDER_COLOR,
    DWMWA_COLOR_NONE, DWMWA_EXCLUDED_FROM_PEEK, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_NCRENDERING_POLICY, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId, GetExitCodeProcess, OpenProcess,
    QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetCapture, ReleaseCapture, SetActiveWindow, VK_CONTROL, VK_F1, VK_F10,
    VK_F11, VK_F12, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_LBUTTON,
    VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_RCONTROL, VK_RMENU,
    VK_RSHIFT, VK_SHIFT, VK_XBUTTON1, VK_XBUTTON2,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, SHQueryUserNotificationState, SetWindowSubclass, QUNS_BUSY,
    QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetClassNameW, GetClientRect, GetForegroundWindow,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, SendMessageW, SetForegroundWindow, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, EVENT_SYSTEM_FOREGROUND, GWL_EXSTYLE, GWL_STYLE,
    HTTRANSPARENT, HWND_TOPMOST, LWA_ALPHA, MA_NOACTIVATE, SIZE_RESTORED, STYLESTRUCT,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE, SW_SHOW,
    SW_SHOWNOACTIVATE, WINEVENT_OUTOFCONTEXT, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCACTIVATE, WM_NCCALCSIZE,
    WM_NCHITTEST, WM_NCPAINT, WM_SHOWWINDOW, WM_SIZE, WM_STYLECHANGING, WS_BORDER, WS_CAPTION,
    WS_DLGFRAME, WS_EX_APPWINDOW, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_EX_WINDOWEDGE, WS_MAXIMIZEBOX,
    WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

const ISLAND_SUBCLASS_ID: usize = 0x4842_4953; // "HBIS"

static ALLOW_ISLAND_ACTIVATE: AtomicBool = AtomicBool::new(false);
static ISLAND_PASSTHROUGH: AtomicBool = AtomicBool::new(false);
static ISLAND_HAD_LAYERED: AtomicBool = AtomicBool::new(false);

type ForegroundCallback = Arc<dyn Fn() + Send + Sync>;

static FOREGROUND_CB: OnceLock<Mutex<Option<ForegroundCallback>>> = OnceLock::new();

fn cb_slot() -> &'static Mutex<Option<ForegroundCallback>> {
    FOREGROUND_CB.get_or_init(|| Mutex::new(None))
}

unsafe extern "system" fn on_foreground_changed(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if event != EVENT_SYSTEM_FOREGROUND || hwnd.0.is_null() {
        return;
    }
    let mut pid = 0u32;
    let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != 0 && pid != GetCurrentProcessId() {
        if let Ok(guard) = cb_slot().lock() {
            if let Some(cb) = guard.as_ref() {
                cb();
            }
        }
    }
}

pub struct ForegroundHookHandle {
    hook: isize,
}

pub fn install_foreground_hook<F>(on_external_foreground: F) -> Option<ForegroundHookHandle>
where
    F: Fn() + Send + Sync + 'static,
{
    if let Ok(mut guard) = cb_slot().lock() {
        *guard = Some(Arc::new(on_external_foreground));
    }
    unsafe {
        let hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(on_foreground_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        if hook.is_invalid() {
            warn!("failed to install EVENT_SYSTEM_FOREGROUND hook");
            None
        } else {
            debug!("installed EVENT_SYSTEM_FOREGROUND hook");
            Some(ForegroundHookHandle {
                hook: hook.0 as isize,
            })
        }
    }
}

pub fn uninstall_foreground_hook(handle: ForegroundHookHandle) {
    if handle.hook != 0 {
        unsafe {
            let _ = UnhookWinEvent(HWINEVENTHOOK(handle.hook as *mut core::ffi::c_void));
        }
    }
    if let Ok(mut guard) = cb_slot().lock() {
        *guard = None;
    }
}

const STRIP_ISLAND_STYLE_MASK: u32 = WS_CAPTION.0
    | WS_BORDER.0
    | WS_DLGFRAME.0
    | WS_THICKFRAME.0
    | WS_SYSMENU.0
    | WS_MINIMIZEBOX.0
    | WS_MAXIMIZEBOX.0;

const STRIP_ISLAND_EX_MASK: u32 = WS_EX_APPWINDOW.0
    | WS_EX_WINDOWEDGE.0
    | WS_EX_CLIENTEDGE.0
    | WS_EX_DLGMODALFRAME.0;

#[inline]
fn sanitize_island_style(style: u32) -> u32 {
    (style | WS_POPUP.0) & !STRIP_ISLAND_STYLE_MASK
}

#[inline]
fn sanitize_island_ex_style(ex: u32) -> u32 {
    let base = (ex | WS_EX_TOOLWINDOW.0) & !STRIP_ISLAND_EX_MASK;
    let with_act = if ALLOW_ISLAND_ACTIVATE.load(Ordering::Relaxed) {
        base & !WS_EX_NOACTIVATE.0
    } else {
        base | WS_EX_NOACTIVATE.0
    };
    if ISLAND_PASSTHROUGH.load(Ordering::Relaxed) {
        with_act | WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0
    } else {
        let no_trans = with_act & !WS_EX_TRANSPARENT.0;
        if ISLAND_HAD_LAYERED.load(Ordering::Relaxed) {
            no_trans
        } else {
            no_trans & !WS_EX_LAYERED.0
        }
    }
}

unsafe fn enforce_island_styles_raw(hwnd: HWND) {
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    let want_style = sanitize_island_style(style);
    let mut changed = false;
    if want_style != style {
        SetWindowLongPtrW(hwnd, GWL_STYLE, want_style as isize);
        changed = true;
    }

    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let want_ex = sanitize_island_ex_style(ex);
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

unsafe extern "system" fn island_subclass_proc(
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
        WM_NCHITTEST if ISLAND_PASSTHROUGH.load(Ordering::Relaxed) => {
            LRESULT(HTTRANSPARENT as isize)
        }
        WM_MOUSEACTIVATE => {
            if ALLOW_ISLAND_ACTIVATE.load(Ordering::Relaxed) {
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
                ss.styleNew = sanitize_island_style(ss.styleNew);
            } else if wp.0 as i32 == GWL_EXSTYLE.0 {
                ss.styleNew = sanitize_island_ex_style(ss.styleNew);
            }
            LRESULT(0)
        }
        WM_SHOWWINDOW if wp.0 != 0 => {
            let res = DefSubclassProc(hwnd, msg, wp, lp);
            enforce_island_styles_raw(hwnd);
            res
        }
        _ => DefSubclassProc(hwnd, msg, wp, lp),
    }
}

/// Configure frameless `WS_POPUP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | HWND_TOPMOST`,
/// disable DWM NC border/peek/animations, and install a Win32 subclass so Windows/tabbers
/// never show a caption bar or translucent title tab over the Dynamic Island.
pub fn configure_island_window(hwnd_raw: isize) -> Result<(), PlatformError> {
    if hwnd_raw == 0 {
        return Err(PlatformError::InvalidHwnd);
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    unsafe {
        let initial_ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        ISLAND_HAD_LAYERED.store((initial_ex & WS_EX_LAYERED.0) != 0, Ordering::Relaxed);
        if !SetWindowSubclass(hwnd, Some(island_subclass_proc), ISLAND_SUBCLASS_ID, 0).as_bool() {
            warn!("SetWindowSubclass failed for island window");
        }
        enforce_island_styles_raw(hwnd);
    }

    Ok(())
}

/// Notify the subclassed/WebView2 host window of its exact frameless client area via `WM_SIZE`
/// so `ICoreWebView2Controller` bounds stay synced with Win32 window bounds.
pub fn sync_island_webview_size(hwnd_raw: isize) -> Result<(), PlatformError> {
    if hwnd_raw == 0 {
        return Err(PlatformError::InvalidHwnd);
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    unsafe {
        let mut rc = RECT::default();
        GetClientRect(hwnd, &mut rc)?;
        let w = (rc.right - rc.left).max(1) as usize;
        let h = (rc.bottom - rc.top).max(1) as usize;
        let lparam = (((h & 0xFFFF) << 16) | (w & 0xFFFF)) as isize;
        let _ = SendMessageW(hwnd, WM_SIZE, WPARAM(SIZE_RESTORED as usize), LPARAM(lparam));
    }
    Ok(())
}

pub fn show_island_window_noactivate(hwnd_raw: isize) -> Result<(), PlatformError> {
    if hwnd_raw == 0 {
        return Err(PlatformError::InvalidHwnd);
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    ALLOW_ISLAND_ACTIVATE.store(false, Ordering::Relaxed);
    unsafe {
        enforce_island_styles_raw(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        enforce_island_styles_raw(hwnd);
    }
    let _ = sync_island_webview_size(hwnd_raw);
    Ok(())
}

pub fn set_island_input_focus(hwnd_raw: isize, active: bool) -> Result<(), PlatformError> {
    if hwnd_raw == 0 {
        return Err(PlatformError::InvalidHwnd);
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    ALLOW_ISLAND_ACTIVATE.store(active, Ordering::Relaxed);
    unsafe {
        enforce_island_styles_raw(hwnd);
        if active {
            let _ = SetForegroundWindow(hwnd);
        }
    }
    Ok(())
}

pub fn set_island_click_through(
    hwnd_raw: isize,
    click_through: bool,
) -> Result<(), PlatformError> {
    if hwnd_raw == 0 {
        return Err(PlatformError::InvalidHwnd);
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    ISLAND_PASSTHROUGH.store(click_through, Ordering::Relaxed);
    unsafe {
        if click_through && GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let want_ex = sanitize_island_ex_style(ex);
        if want_ex != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want_ex as isize);
            if click_through && (ex & WS_EX_LAYERED.0) == 0 {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            }
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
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

/// Hit-test whether physical screen coordinate `(px, py)` falls inside the compact
/// minimal-notch bar (plus a small hover margin) inside the island window rect `(rx, ry, rw, rh)`.
pub fn is_point_in_minimal_island_bar(
    edge: DockEdge,
    rx: i32,
    ry: i32,
    rw: i32,
    rh: i32,
    scale: f64,
    px: i32,
    py: i32,
) -> bool {
    is_point_in_minimal_island_bar_ex(edge, rx, ry, rw, rh, scale, px, py, false)
}

/// Extended minimal-notch bar hit-test supporting a wider hover trigger region (`wide = true`).
pub fn is_point_in_minimal_island_bar_ex(
    edge: DockEdge,
    rx: i32,
    ry: i32,
    rw: i32,
    rh: i32,
    scale: f64,
    px: i32,
    py: i32,
    wide: bool,
) -> bool {
    if rw <= 0 || rh <= 0 || px < rx || px >= rx + rw || py < ry || py >= ry + rh {
        return false;
    }
    let s = scale.max(0.5);
    let lx = (px - rx) as f64 / s;
    let ly = (py - ry) as f64 / s;
    let log_w = rw as f64 / s;
    let log_h = rh as f64 / s;

    const BAR_LEN_HORIZ: f64 = 124.0;
    const BAR_LEN_VERT: f64 = 100.0;
    let along_pad: f64 = if wide { 24.0 } else { 8.0 };
    let thick_hit: f64 = if wide { 30.0 } else { 19.0 };

    match edge {
        DockEdge::Top => {
            let x0 = (log_w - BAR_LEN_HORIZ) * 0.5 - along_pad;
            let x1 = (log_w + BAR_LEN_HORIZ) * 0.5 + along_pad;
            lx >= x0 && lx <= x1 && ly >= 0.0 && ly <= thick_hit
        }
        DockEdge::Bottom => {
            let x0 = (log_w - BAR_LEN_HORIZ) * 0.5 - along_pad;
            let x1 = (log_w + BAR_LEN_HORIZ) * 0.5 + along_pad;
            let y0 = (log_h - thick_hit).max(0.0);
            lx >= x0 && lx <= x1 && ly >= y0 && ly <= log_h
        }
        DockEdge::Left => {
            let y0 = (log_h - BAR_LEN_VERT) * 0.5 - along_pad;
            let y1 = (log_h + BAR_LEN_VERT) * 0.5 + along_pad;
            lx >= 0.0 && lx <= thick_hit && ly >= y0 && ly <= y1
        }
        DockEdge::Right => {
            let y0 = (log_h - BAR_LEN_VERT) * 0.5 - along_pad;
            let y1 = (log_h + BAR_LEN_VERT) * 0.5 + along_pad;
            let x0 = (log_w - thick_hit).max(0.0);
            lx >= x0 && lx <= log_w && ly >= y0 && ly <= y1
        }
    }
}

pub fn passthrough_key_vk(name: &str) -> u16 {
    let trimmed = name.trim();
    if trimmed.eq_ignore_ascii_case("Alt") {
        VK_MENU.0
    } else if trimmed.eq_ignore_ascii_case("Ctrl") {
        VK_CONTROL.0
    } else if trimmed.eq_ignore_ascii_case("Shift") {
        VK_SHIFT.0
    } else if trimmed.eq_ignore_ascii_case("F1") {
        VK_F1.0
    } else if trimmed.eq_ignore_ascii_case("F2") {
        VK_F2.0
    } else if trimmed.eq_ignore_ascii_case("F3") {
        VK_F3.0
    } else if trimmed.eq_ignore_ascii_case("F4") {
        VK_F4.0
    } else if trimmed.eq_ignore_ascii_case("F5") {
        VK_F5.0
    } else if trimmed.eq_ignore_ascii_case("F6") {
        VK_F6.0
    } else if trimmed.eq_ignore_ascii_case("F7") {
        VK_F7.0
    } else if trimmed.eq_ignore_ascii_case("F8") {
        VK_F8.0
    } else if trimmed.eq_ignore_ascii_case("F9") {
        VK_F9.0
    } else if trimmed.eq_ignore_ascii_case("F10") {
        VK_F10.0
    } else if trimmed.eq_ignore_ascii_case("F11") {
        VK_F11.0
    } else if trimmed.eq_ignore_ascii_case("F12") {
        VK_F12.0
    } else {
        VK_MENU.0
    }
}

pub fn is_vk_down(vk: u16) -> bool {
    unsafe {
        if GetAsyncKeyState(i32::from(vk)) < 0 {
            return true;
        }
        match vk {
            k if k == VK_MENU.0 => {
                GetAsyncKeyState(i32::from(VK_LMENU.0)) < 0
                    || GetAsyncKeyState(i32::from(VK_RMENU.0)) < 0
            }
            k if k == VK_CONTROL.0 => {
                GetAsyncKeyState(i32::from(VK_LCONTROL.0)) < 0
                    || GetAsyncKeyState(i32::from(VK_RCONTROL.0)) < 0
            }
            k if k == VK_SHIFT.0 => {
                GetAsyncKeyState(i32::from(VK_LSHIFT.0)) < 0
                    || GetAsyncKeyState(i32::from(VK_RSHIFT.0)) < 0
            }
            _ => false,
        }
    }
}

pub fn is_any_mouse_button_down() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
        .iter()
        .any(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 })
}

#[derive(Debug, Clone)]
pub struct ForegroundWindowInfo {
    pub hwnd: isize,
    pub pid: u32,
    pub process_name: String,
    pub package_family_name: Option<String>,
    pub rect: (i32, i32, i32, i32),
    pub monitor_rect: (i32, i32, i32, i32),
    pub is_fullscreen: bool,
    pub is_fullscreen_game: bool,
}

pub fn is_borderless_fullscreen_style(style: u32) -> bool {
    (style & WS_CAPTION.0) == 0 && (style & WS_THICKFRAME.0) == 0
}

pub fn game_window_hint(class_name: &str, process_name: &str) -> Option<bool> {
    let exe = process_name.trim().to_ascii_lowercase();
    if is_browser_process(&exe)
        || matches!(
            exe.as_str(),
            // Media players
            "vlc.exe"
                | "mpv.exe"
                | "potplayermini64.exe"
                | "potplayermini.exe"
                | "mpc-hc64.exe"
                | "mpc-be64.exe"
                | "wmplayer.exe"
                | "microsoft.media.player.exe"
                | "bilibili.exe"
                | "iqiyi.exe"
                | "qqlive.exe"
                // Presentation & documents
                | "powerpnt.exe"
                | "wps.exe"
                | "wpp.exe"
                | "acrobat.exe"
                | "foxitpdfreader.exe"
                | "sumatrapdf.exe"
                // Editors, IDEs, terminals & creative suites
                | "unrealeditor.exe"
                | "ue4editor.exe"
                | "unity.exe"
                | "code.exe"
                | "cursor.exe"
                | "windsurf.exe"
                | "devenv.exe"
                | "idea64.exe"
                | "pycharm64.exe"
                | "clion64.exe"
                | "webstorm64.exe"
                | "goland64.exe"
                | "rider64.exe"
                | "windowsterminal.exe"
                | "wt.exe"
                | "alacritty.exe"
                | "wezterm-gui.exe"
                | "powershell.exe"
                | "cmd.exe"
                | "obsidian.exe"
                | "notion.exe"
                | "typora.exe"
                | "figma.exe"
                | "photoshop.exe"
                | "blender.exe"
                // Remote desktop & VMs
                | "mstsc.exe"
                | "vmware.exe"
                | "virtualbox.exe"
                | "virtualboxvm.exe"
                | "parsec.exe"
                | "moonlight.exe"
                | "sunshine.exe"
                | "todesk.exe"
                | "sunloginclient.exe"
                | "anydesk.exe"
                | "rustdesk.exe"
                // Shell & system overlays
                | "explorer.exe"
                | "searchhost.exe"
                | "shellexperiencehost.exe"
                | "startmenuexperiencehost.exe"
                | "lockapp.exe"
                | "applicationframehost.exe"
                | "screenclippinghost.exe"
                | "snippingtool.exe"
        )
    {
        return Some(false);
    }
    let game_class = matches!(
        class_name,
        "UnrealWindow"
            | "UnityWndClass"
            | "LaunchUnrealUWindowsClient"
            | "SDL_app"
            | "GLFW30"
            | "CryENGINE"
            | "Valve001"
            | "D3DWindow"
            | "RiotWindowClass"
            | "GxWindowClass"
            | "GxWindowClassD3d"
            | "Direct3DWindowClass"
            | "LWJGL"
            | "Frostbite"
            | "REDengine"
            | "REEngine"
            | "Anvil"
            | "TGameWindow"
            | "D3D11Window"
            | "D3D12Window"
            | "GameWindow"
            | "EngineWindow"
            | "grcWindow"
            | "Respawn001"
            | "WutheringWaves"
    );
    let game_exe = exe.ends_with("-win64-shipping.exe")
        || exe.ends_with("-wingdk-shipping.exe")
        || exe.ends_with("-win32-shipping.exe");
    if game_class || game_exe {
        Some(true)
    } else {
        None
    }
}

pub fn monitor_rect_at_point(phys_x: i32, phys_y: i32) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let hmon = MonitorFromPoint(
            POINT {
                x: phys_x,
                y: phys_y,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut mon_info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mon_info).as_bool() {
            let m = mon_info.rcMonitor;
            Some((m.left, m.top, m.right, m.bottom))
        } else {
            None
        }
    }
}

fn window_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

fn is_shell_window_class(hwnd: HWND) -> bool {
    let cls = window_class_name(hwnd);
    matches!(cls.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd")
}

pub fn query_process_package_family_name(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    type GetPackageFamilyNameFn = unsafe extern "system" fn(HANDLE, *mut u32, *mut u16) -> u32;
    static FN_PTR: OnceLock<Option<GetPackageFamilyNameFn>> = OnceLock::new();
    let get_pfn = *FN_PTR.get_or_init(|| unsafe {
        let module = GetModuleHandleW(w!("kernel32.dll")).ok()?;
        let proc = GetProcAddress(module, s!("GetPackageFamilyName"))?;
        Some(std::mem::transmute::<_, GetPackageFamilyNameFn>(proc))
    });
    let get_pfn = get_pfn?;

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut len: u32 = 0;
        let rc = get_pfn(handle, &mut len, std::ptr::null_mut());
        // ERROR_INSUFFICIENT_BUFFER (122) means the process has a package identity.
        if rc != 122 || len == 0 || len > 512 {
            let _ = CloseHandle(handle);
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        let rc2 = get_pfn(handle, &mut len, buf.as_mut_ptr());
        let _ = CloseHandle(handle);
        if rc2 != 0 || len == 0 {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

pub fn process_name_from_pid(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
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
        std::path::Path::new(&full)
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_string())
    }
}

fn window_extended_rect(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
    let mut rect = RECT::default();
    unsafe {
        let dwm_res = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut _ as *mut core::ffi::c_void,
            std::mem::size_of::<RECT>() as u32,
        );
        if dwm_res.is_err() && GetWindowRect(hwnd, &mut rect).is_err() {
            return None;
        }
    }
    Some((rect.left, rect.top, rect.right, rect.bottom))
}

pub fn get_foreground_window_info() -> Option<ForegroundWindowInfo> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return None;
        }
        if is_shell_window_class(hwnd) {
            return None;
        }
        let rect = window_extended_rect(hwnd)?;
        let process_name = process_name_from_pid(pid).unwrap_or_default();
        let class_name = window_class_name(hwnd);

        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mon_info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (monitor_rect, is_fullscreen) = if GetMonitorInfoW(hmon, &mut mon_info).as_bool() {
            let m = mon_info.rcMonitor;
            let mon_rect = (m.left, m.top, m.right, m.bottom);
            let covers = |r: (i32, i32, i32, i32)| {
                r.0 <= m.left + 4
                    && r.1 <= m.top + 4
                    && r.2 >= m.right - 4
                    && r.3 >= m.bottom - 4
            };
            let mut fs = covers(rect);
            if !fs {
                let mut raw_rect = RECT::default();
                if GetWindowRect(hwnd, &mut raw_rect).is_ok() {
                    fs = covers((raw_rect.left, raw_rect.top, raw_rect.right, raw_rect.bottom));
                }
            }
            (mon_rect, fs)
        } else {
            ((0, 0, 0, 0), false)
        };

        let is_fullscreen_game = if is_fullscreen {
            match game_window_hint(&class_name, &process_name) {
                Some(is_game) => is_game,
                None => {
                    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
                    SHQueryUserNotificationState().is_ok_and(|state| {
                        state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_BUSY
                    }) || is_borderless_fullscreen_style(style)
                }
            }
        } else {
            false
        };

        Some(ForegroundWindowInfo {
            hwnd: hwnd.0 as isize,
            pid,
            process_name,
            package_family_name: query_process_package_family_name(pid),
            rect,
            monitor_rect,
            is_fullscreen,
            is_fullscreen_game,
        })
    }
}

pub fn list_running_window_apps() -> Vec<(String, String)> {
    list_running_window_apps_with_pfn()
        .into_iter()
        .map(|(p, d, _)| (p, d))
        .collect()
}

pub fn list_running_window_apps_with_pfn() -> Vec<(String, String, Option<String>)> {
    struct EnumCtx {
        self_pid: u32,
        seen: HashSet<String>,
        items: Vec<(String, String, Option<String>)>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut EnumCtx);
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 {
            return BOOL(1);
        }
        if is_shell_window_class(hwnd) {
            return BOOL(1);
        }
        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == ctx.self_pid {
            return BOOL(1);
        }
        let mut title_buf = [0u16; 256];
        let title_len = GetWindowTextW(hwnd, &mut title_buf);
        if title_len <= 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&title_buf[..title_len as usize])
            .trim()
            .to_string();
        if title.is_empty() {
            return BOOL(1);
        }
        let Some(proc_name) = process_name_from_pid(pid) else {
            return BOOL(1);
        };
        let key = proc_name.to_lowercase();
        if key == "applicationframehost.exe" || !ctx.seen.insert(key) {
            return BOOL(1);
        }
        let stem = std::path::Path::new(&proc_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&title)
            .to_string();
        let pfn = query_process_package_family_name(pid);
        ctx.items.push((proc_name, stem, pfn));
        BOOL(1)
    }

    let mut ctx = EnumCtx {
        self_pid: unsafe { GetCurrentProcessId() },
        seen: HashSet::new(),
        items: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut EnumCtx as isize));
    }
    ctx.items.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    ctx.items
}

pub fn is_browser_process(process_name: &str) -> bool {
    let lower = process_name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "chrome.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "brave.exe"
            | "opera.exe"
            | "vivaldi.exe"
            | "arc.exe"
            | "360chrome.exe"
            | "360se.exe"
            | "qqbrowser.exe"
            | "sogouexplorer.exe"
            | "quark.exe"
    )
}

pub fn rects_overlap(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32), margin: i32) -> bool {
    a.0 < b.2 + margin && a.2 > b.0 - margin && a.1 < b.3 + margin && a.3 > b.1 - margin
}

#[derive(Debug, Clone)]
struct VisibleAppWindow {
    hwnd: u64,
    pid: u32,
    title: String,
    proc_name: String,
}

fn enumerate_visible_app_windows() -> Vec<VisibleAppWindow> {
    struct EnumCtx {
        self_pid: u32,
        items: Vec<VisibleAppWindow>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut EnumCtx);
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 {
            return BOOL(1);
        }
        if is_shell_window_class(hwnd) {
            return BOOL(1);
        }
        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == ctx.self_pid {
            return BOOL(1);
        }
        let mut title_buf = [0u16; 512];
        let title_len = GetWindowTextW(hwnd, &mut title_buf);
        if title_len <= 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&title_buf[..title_len as usize])
            .trim()
            .to_string();
        if title.is_empty() {
            return BOOL(1);
        }
        let Some(proc_name) = process_name_from_pid(pid) else {
            return BOOL(1);
        };
        if proc_name.eq_ignore_ascii_case("explorer.exe") {
            return BOOL(1);
        }
        ctx.items.push(VisibleAppWindow {
            hwnd: hwnd.0 as usize as u64,
            pid,
            title,
            proc_name,
        });
        BOOL(1)
    }

    let mut ctx = EnumCtx {
        self_pid: unsafe { GetCurrentProcessId() },
        items: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut EnumCtx as isize));
    }
    ctx.items
}

fn ancestor_pids(start_pid: u32) -> Vec<u32> {
    if start_pid == 0 {
        return Vec::new();
    }
    let snapshot = match unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) } {
        Ok(handle) => handle,
        Err(_) => return vec![start_pid],
    };

    let mut parents: HashMap<u32, u32> = HashMap::new();
    unsafe {
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                parents.insert(entry.th32ProcessID, entry.th32ParentProcessID);
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }

    let mut chain = Vec::new();
    let mut visited = HashSet::new();
    let mut cur = start_pid;
    for _ in 0..24 {
        if cur == 0 || !visited.insert(cur) {
            break;
        }
        chain.push(cur);
        match parents.get(&cur).copied() {
            Some(parent) if parent != 0 && parent != cur => cur = parent,
            _ => break,
        }
    }
    chain
}

const STILL_ACTIVE_EXIT_CODE: u32 = 259;

pub fn is_window_alive(hwnd_raw: u64) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    let hwnd = HWND(hwnd_raw as usize as *mut core::ffi::c_void);
    unsafe { IsWindow(hwnd).as_bool() }
}

pub fn is_process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut code = 0u32;
        let ok = GetExitCodeProcess(handle, &mut code).is_ok();
        let _ = CloseHandle(handle);
        ok && code == STILL_ACTIVE_EXIT_CODE
    }
}

fn is_dedicated_agent_binary(lower_proc: &str) -> bool {
    matches!(
        lower_proc,
        "claude.exe"
            | "opencode.exe"
            | "opencode-cli.exe"
            | "codex.exe"
            | "agy.exe"
            | "antigravity.exe"
            | "dsh.exe"
            | "cursor.exe"
            | "trae.exe"
            | "trae cn.exe"
            | "workbuddy.exe"
            | "codebuddy.exe"
            | "code.exe"
            | "code - insiders.exe"
    )
}

fn is_transient_or_system_host(lower_proc: &str) -> bool {
    matches!(
        lower_proc,
        "explorer.exe"
            | "services.exe"
            | "svchost.exe"
            | "wininit.exe"
            | "csrss.exe"
            | "winlogon.exe"
            | "cmd.exe"
            | "sh.exe"
            | "bash.exe"
            | "env.exe"
            | "wsl.exe"
            | "conhost.exe"
            | "openconsole.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "curl.exe"
            | "git-bash.exe"
            | "mintty.exe"
            | "timeout.exe"
    ) || is_terminal_host(lower_proc)
}

fn select_cli_ancestor_from_chain(chain: &[(u32, String)]) -> Option<u32> {
    // Pass 1: Prefer the innermost known dedicated CLI / IDE binary.
    for (pid, lower_proc) in chain {
        if is_dedicated_agent_binary(lower_proc) {
            return Some(*pid);
        }
    }
    // Pass 2: For npm/bun-hosted CLIs (e.g. node.exe / bun.exe / deno.exe), skip
    // transient hook shells and terminal hosts and pick the outermost runtime PID
    // so an ephemeral child worker is never tracked as the CLI liveness anchor.
    chain
        .iter()
        .rev()
        .find(|(_, lower_proc)| !lower_proc.is_empty() && !is_transient_or_system_host(lower_proc))
        .map(|(pid, _)| *pid)
}

pub fn find_cli_ancestor_pid(caller_pid: u32) -> Option<u32> {
    let ancestors = ancestor_pids(caller_pid);
    let live_chain: Vec<(u32, String)> = ancestors
        .into_iter()
        .filter(|&pid| is_process_alive(pid))
        .filter_map(|pid| {
            let name = process_name_from_pid(pid)?.to_ascii_lowercase();
            (!name.is_empty()).then_some((pid, name))
        })
        .collect();
    select_cli_ancestor_from_chain(&live_chain)
}

#[derive(Debug, Clone)]
pub struct DiscoveredCliAgent {
    pub agent: &'static str,
    pub pid: u32,
    pub hwnd: u64,
    pub title: String,
}

pub fn classify_cli_executable_name(proc_name: &str) -> Option<&'static str> {
    match proc_name.trim().to_ascii_lowercase().as_str() {
        "claude.exe" => Some("claude_code"),
        "opencode.exe" | "opencode-cli.exe" => Some("opencode"),
        "codex.exe" => Some("codex"),
        "agy.exe" => Some("agy"),
        "dsh.exe" => Some("deepseek_harness"),
        _ => None,
    }
}

/// Discover CLI agents already running before Hanbao Desktop started,
/// combining dedicated CLI executables and terminal/IDE windows whose title names an agent.
pub fn discover_running_cli_agents() -> Vec<DiscoveredCliAgent> {
    let mut out = Vec::new();
    let mut seen_hwnds: HashSet<(&'static str, u64)> = HashSet::new();
    let mut seen_pids: HashSet<u32> = HashSet::new();

    let windows = enumerate_visible_app_windows();
    let fg_hwnd = unsafe { GetForegroundWindow().0 as usize as u64 };

    if let Ok(snapshot) = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) } {
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok() {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe_name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                if let Some(agent) = classify_cli_executable_name(&exe_name) {
                    let pid = entry.th32ProcessID;
                    if pid != 0 && is_process_alive(pid) && seen_pids.insert(pid) {
                        let ancestors = ancestor_pids(pid);
                        let mut matched_win: Option<(u64, String)> = None;
                        for anc_pid in ancestors {
                            let matches: Vec<&VisibleAppWindow> =
                                windows.iter().filter(|w| w.pid == anc_pid).collect();
                            if matches.len() == 1 {
                                matched_win = Some((matches[0].hwnd, matches[0].title.clone()));
                                break;
                            } else if matches.len() > 1 {
                                if let Some(best) =
                                    pick_best_window(&matches, None, None, Some(agent), fg_hwnd)
                                {
                                    matched_win = Some((best.hwnd, best.title.clone()));
                                    break;
                                }
                            }
                        }
                        let (hwnd, title) = matched_win.unwrap_or_else(|| (0, String::new()));
                        if hwnd != 0 {
                            seen_hwnds.insert((agent, hwnd));
                        }
                        out.push(DiscoveredCliAgent {
                            agent,
                            pid,
                            hwnd,
                            title,
                        });
                    }
                }
                if unsafe { Process32NextW(snapshot, &mut entry) }.is_err() {
                    break;
                }
            }
        }
        unsafe {
            let _ = CloseHandle(snapshot);
        }
    }

    const TITLE_AGENTS: [&str; 7] = [
        "claude_code",
        "opencode",
        "codex",
        "agy",
        "gemini_cli",
        "qwen_code",
        "deepseek_harness",
    ];
    for win in &windows {
        let lower_proc = win.proc_name.to_ascii_lowercase();
        let host_ok = is_terminal_host(&lower_proc)
            || matches!(
                lower_proc.as_str(),
                "code.exe" | "code - insiders.exe" | "cursor.exe" | "trae.exe" | "trae cn.exe"
            );
        if !host_ok {
            continue;
        }
        let lower_title = win.title.to_ascii_lowercase();
        for &agent in &TITLE_AGENTS {
            if title_matches_specific_agent(&lower_title, agent)
                && seen_hwnds.insert((agent, win.hwnd))
            {
                out.push(DiscoveredCliAgent {
                    agent,
                    pid: 0,
                    hwnd: win.hwnd,
                    title: win.title.clone(),
                });
            }
        }
    }

    out
}

fn cwd_basename_lower(cwd: &str) -> Option<String> {
    let trimmed = cwd.trim().trim_end_matches(['\\', '/']);
    let base = trimmed
        .rsplit(['\\', '/'])
        .next()
        .map(str::trim)
        .filter(|s| s.chars().count() >= 2)?;
    Some(base.to_ascii_lowercase())
}

fn is_cli_agent(agent: &str) -> bool {
    matches!(
        agent.trim().to_ascii_lowercase().as_str(),
        "agy" | "claude_code" | "codex" | "opencode" | "gemini_cli" | "qwen_code" | "deepseek_harness"
    )
}

fn is_terminal_host(lower_proc: &str) -> bool {
    matches!(
        lower_proc,
        "windowsterminal.exe"
            | "pwsh.exe"
            | "powershell.exe"
            | "cmd.exe"
            | "conhost.exe"
            | "wezterm-gui.exe"
            | "alacritty.exe"
            | "mintty.exe"
            | "warp.exe"
            | "tabby.exe"
            | "hyper.exe"
    )
}

fn title_matches_specific_agent(lower_title: &str, agent: &str) -> bool {
    match agent.trim().to_ascii_lowercase().as_str() {
        "agy" => lower_title.contains("agy") || lower_title.contains("antigravity"),
        "claude_code" => lower_title.contains("claude"),
        "codex" => lower_title.contains("codex"),
        "opencode" => lower_title.contains("opencode"),
        "gemini_cli" => lower_title.contains("gemini"),
        "qwen_code" => lower_title.contains("qwen"),
        "workbuddy" => lower_title.contains("workbuddy"),
        "codebuddy" => lower_title.contains("codebuddy"),
        "cursor" => lower_title.contains("cursor"),
        "trae" => lower_title.contains("trae"),
        "deepseek_harness" => lower_title.contains("dsh") || lower_title.contains("deepseek"),
        _ => false,
    }
}

fn score_window_match(
    title: &str,
    proc_name: &str,
    cwd_hint: Option<&str>,
    title_hint: Option<&str>,
    agent_hint: Option<&str>,
) -> i32 {
    let lower_title = title.to_ascii_lowercase();
    let lower_proc = proc_name.to_ascii_lowercase();
    let mut score = 0i32;

    let cwd_base = cwd_hint.and_then(cwd_basename_lower);
    if let Some(ref base) = cwd_base {
        if lower_title.contains(base.as_str()) {
            score += 55;
        }
    }

    if let Some(th) = title_hint
        .map(str::trim)
        .filter(|s| s.chars().count() >= 2)
    {
        let th_lower = th.to_ascii_lowercase();
        if cwd_base.as_deref() != Some(th_lower.as_str()) && lower_title.contains(th_lower.as_str()) {
            score += 35;
        }
    }

    if let Some(agent) = agent_hint.map(str::trim) {
        let dedicated_match = match agent.to_ascii_lowercase().as_str() {
            "cursor" => lower_proc == "cursor.exe",
            "trae" => matches!(lower_proc.as_str(), "trae.exe" | "trae cn.exe"),
            "workbuddy" => lower_proc == "workbuddy.exe",
            _ => false,
        };
        if dedicated_match {
            score += 50;
        }
        if title_matches_specific_agent(&lower_title, agent) {
            score += 70;
        } else if [
            "agy",
            "antigravity",
            "claude",
            "codex",
            "opencode",
            "gemini",
            "qwen",
            "codebuddy",
            "workbuddy",
            "cursor",
            "trae",
            "dsh",
        ]
        .iter()
        .any(|kw| lower_title.contains(kw))
        {
            score += 15;
        }

        if is_cli_agent(agent) && is_terminal_host(&lower_proc) {
            score += 40;
        }
    }

    let known_host = is_terminal_host(&lower_proc)
        || matches!(
            lower_proc.as_str(),
            "code.exe"
                | "code - insiders.exe"
                | "cursor.exe"
                | "trae.exe"
                | "workbuddy.exe"
                | "antigravity.exe"
        );
    if known_host {
        score += 20;
    }

    score
}

fn pick_best_window<'a>(
    candidates: &[&'a VisibleAppWindow],
    cwd_hint: Option<&str>,
    title_hint: Option<&str>,
    agent_hint: Option<&str>,
    fg_hwnd: u64,
) -> Option<&'a VisibleAppWindow> {
    let mut best: Option<(&VisibleAppWindow, i32)> = None;
    for &win in candidates {
        let mut score = score_window_match(&win.title, &win.proc_name, cwd_hint, title_hint, agent_hint);
        if fg_hwnd != 0 && win.hwnd == fg_hwnd {
            score += 45;
        }
        match best {
            None => best = Some((win, score)),
            Some((_, best_score)) if score > best_score => best = Some((win, score)),
            _ => {}
        }
    }
    best.map(|(w, _)| w)
}

/// Resolve the visible top-level window belonging to `caller_pid` or its nearest
/// ancestor process. Returns `(hwnd, owner_pid)`.
pub fn find_window_for_caller_pid(
    caller_pid: u32,
    cwd_hint: Option<&str>,
    title_hint: Option<&str>,
    agent_hint: Option<&str>,
) -> Option<(u64, u32)> {
    let ancestors = ancestor_pids(caller_pid);
    if ancestors.is_empty() {
        return None;
    }
    let windows = enumerate_visible_app_windows();
    let fg_hwnd = unsafe { GetForegroundWindow().0 as usize as u64 };
    for anc_pid in ancestors {
        let matches: Vec<&VisibleAppWindow> =
            windows.iter().filter(|w| w.pid == anc_pid).collect();
        if matches.len() == 1 {
            return Some((matches[0].hwnd, matches[0].pid));
        }
        if matches.len() > 1 {
            if let Some(best) = pick_best_window(&matches, cwd_hint, title_hint, agent_hint, fg_hwnd) {
                return Some((best.hwnd, best.pid));
            }
        }
    }
    None
}

fn bring_window_to_foreground(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return false;
        }
        // Only restore minimized windows; calling SW_RESTORE on a maximized
        // window un-maximizes it.
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }

        if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
            return true;
        }

        let cur_tid = GetCurrentThreadId();
        let fg = GetForegroundWindow();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let target_tid = GetWindowThreadProcessId(hwnd, None);

        let attached_fg = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let attached_target = target_tid != 0
            && target_tid != cur_tid
            && target_tid != fg_tid
            && AttachThreadInput(cur_tid, target_tid, true).as_bool();

        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetActiveWindow(hwnd);

        if attached_target {
            let _ = AttachThreadInput(cur_tid, target_tid, false);
        }
        if attached_fg {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
        true
    }
}

/// Bring the terminal/IDE window for an Agent session to the foreground.
pub fn focus_agent_window(
    saved_hwnd: Option<u64>,
    saved_pid: Option<u32>,
    agent_id: &str,
    cwd: Option<&str>,
    title: Option<&str>,
) -> bool {
    if let Some(h) = saved_hwnd.filter(|&h| h != 0) {
        let hwnd = HWND(h as usize as *mut core::ffi::c_void);
        if unsafe { IsWindow(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() } {
            return bring_window_to_foreground(hwnd);
        }
    }

    let windows = enumerate_visible_app_windows();
    let fg_hwnd = unsafe { GetForegroundWindow().0 as usize as u64 };
    if let Some(pid) = saved_pid.filter(|&p| p != 0) {
        let pid_matches: Vec<&VisibleAppWindow> =
            windows.iter().filter(|w| w.pid == pid).collect();
        if let Some(best) = pick_best_window(&pid_matches, cwd, title, Some(agent_id), fg_hwnd) {
            let hwnd = HWND(best.hwnd as usize as *mut core::ffi::c_void);
            return bring_window_to_foreground(hwnd);
        }
    }

    let cli = is_cli_agent(agent_id);
    let mut best: Option<(&VisibleAppWindow, i32)> = None;
    for win in &windows {
        if cli && is_browser_process(&win.proc_name) {
            continue;
        }
        let score = score_window_match(&win.title, &win.proc_name, cwd, title, Some(agent_id));
        if score >= 50 {
            match best {
                None => best = Some((win, score)),
                Some((_, best_score)) if score > best_score => best = Some((win, score)),
                _ => {}
            }
        }
    }
    if let Some((win, _)) = best {
        let hwnd = HWND(win.hwnd as usize as *mut core::ffi::c_void);
        return bring_window_to_foreground(hwnd);
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_process_matches_case_insensitively() {
        assert!(is_browser_process("Chrome.EXE"));
        assert!(is_browser_process("msedge.exe"));
        assert!(is_browser_process("firefox.exe"));
        assert!(!is_browser_process("notepad.exe"));
        assert!(!is_browser_process(""));
    }

    #[test]
    fn rects_overlap_respects_margin() {
        let island = (800, 0, 1120, 52);
        let covering = (700, 0, 1400, 900);
        let beside = (1130, 0, 1500, 600);
        let just_touching = (1122, 0, 1500, 600);
        assert!(rects_overlap(covering, island, 4));
        assert!(!rects_overlap(beside, island, 4));
        assert!(rects_overlap(just_touching, island, 4));
        assert!(!rects_overlap(just_touching, island, 0));
    }

    #[test]
    fn fullscreen_game_hints_distinguish_games_from_browsers_and_players() {
        assert_eq!(game_window_hint("UnrealWindow", ""), Some(true));
        assert_eq!(game_window_hint("UnityWndClass", "Example.exe"), Some(true));
        assert_eq!(
            game_window_hint("CustomWindow", "DeltaForceClient-Win64-Shipping.exe"),
            Some(true)
        );
        assert_eq!(game_window_hint("GxWindowClassD3d", "Wow.exe"), Some(true));
        assert_eq!(game_window_hint("UnrealWindow", "UnrealEditor.exe"), Some(false));
        assert_eq!(game_window_hint("Chrome_WidgetWin_1", "msedge.exe"), Some(false));
        assert_eq!(game_window_hint("QtWindow", "vlc.exe"), Some(false));
        assert_eq!(game_window_hint("Chrome_WidgetWin_1", "Code.exe"), Some(false));
        assert_eq!(game_window_hint("TscShellContainerClass", "mstsc.exe"), Some(false));
        assert_eq!(game_window_hint("CustomWindow", "Viewer.exe"), None);
    }

    #[test]
    fn borderless_fullscreen_style_detects_captionless_windows() {
        assert!(is_borderless_fullscreen_style(WS_POPUP.0));
        assert!(is_borderless_fullscreen_style(0));
        assert!(!is_borderless_fullscreen_style(WS_CAPTION.0));
        assert!(!is_borderless_fullscreen_style(WS_THICKFRAME.0));
        assert!(!is_borderless_fullscreen_style(WS_POPUP.0 | WS_THICKFRAME.0));
    }

    #[test]
    fn passthrough_key_vk_maps_supported_keys() {
        assert_eq!(passthrough_key_vk("Alt"), VK_MENU.0);
        assert_eq!(passthrough_key_vk("ctrl"), VK_CONTROL.0);
        assert_eq!(passthrough_key_vk("Shift"), VK_SHIFT.0);
        assert_eq!(passthrough_key_vk("f1"), VK_F1.0);
        assert_eq!(passthrough_key_vk("F12"), VK_F12.0);
        assert_eq!(passthrough_key_vk("unknown"), VK_MENU.0);
    }

    #[test]
    fn minimal_island_bar_hit_test_matches_bar_and_ignores_transparent_area() {
        // Top docked at 100% DPI: 320x52 window at (800, 0)
        assert!(is_point_in_minimal_island_bar(DockEdge::Top, 800, 0, 320, 52, 1.0, 960, 9));
        assert!(!is_point_in_minimal_island_bar(DockEdge::Top, 800, 0, 320, 52, 1.0, 960, 32));
        assert!(!is_point_in_minimal_island_bar(DockEdge::Top, 800, 0, 320, 52, 1.0, 820, 9));

        // Bottom docked at 150% DPI: 480x78 window at (600, 1300)
        assert!(is_point_in_minimal_island_bar(DockEdge::Bottom, 600, 1300, 480, 78, 1.5, 840, 1368));
        assert!(!is_point_in_minimal_island_bar(DockEdge::Bottom, 600, 1300, 480, 78, 1.5, 840, 1320));

        // Left & Right docked at 100% DPI: 58x204 window at (0, 400)
        assert!(is_point_in_minimal_island_bar(DockEdge::Left, 0, 400, 58, 204, 1.0, 9, 502));
        assert!(!is_point_in_minimal_island_bar(DockEdge::Left, 0, 400, 58, 204, 1.0, 40, 502));
        assert!(is_point_in_minimal_island_bar(DockEdge::Right, 1862, 400, 58, 204, 1.0, 1910, 502));
        assert!(!is_point_in_minimal_island_bar(DockEdge::Right, 1862, 400, 58, 204, 1.0, 1875, 502));
    }

    #[test]
    fn score_window_match_prefers_cwd_and_dedicated_agent_host() {
        let wt_match = score_window_match(
            "hanbaodesktop — agy",
            "WindowsTerminal.exe",
            Some(r"E:\个人网站\hanbaodesktop"),
            Some("hanbaodesktop"),
            Some("agy"),
        );
        let wt_other = score_window_match(
            "other-repo — pwsh",
            "WindowsTerminal.exe",
            Some(r"E:\个人网站\hanbaodesktop"),
            Some("hanbaodesktop"),
            Some("agy"),
        );
        let browser_same_repo = score_window_match(
            "hanbaodesktop — Antigravity Docs",
            "msedge.exe",
            Some(r"E:\个人网站\hanbaodesktop"),
            Some("hanbaodesktop"),
            Some("agy"),
        );
        assert!(wt_match > wt_other);
        assert!(wt_match > browser_same_repo);
        assert!(wt_match >= 160);
        assert_eq!(wt_other, 60);

        let cursor_score = score_window_match(
            "notes.md - Cursor",
            "Cursor.exe",
            Some(r"E:\workspace\app"),
            None,
            Some("cursor"),
        );
        assert!(cursor_score >= 120);
    }

    #[test]
    fn classifies_known_cli_executables() {
        assert_eq!(classify_cli_executable_name("claude.exe"), Some("claude_code"));
        assert_eq!(classify_cli_executable_name("OpenCode.EXE"), Some("opencode"));
        assert_eq!(classify_cli_executable_name("opencode-cli.exe"), Some("opencode"));
        assert_eq!(classify_cli_executable_name("codex.exe"), Some("codex"));
        assert_eq!(classify_cli_executable_name("agy.exe"), Some("agy"));
        assert_eq!(classify_cli_executable_name("dsh.exe"), Some("deepseek_harness"));
        assert_eq!(classify_cli_executable_name("powershell.exe"), None);
        assert_eq!(classify_cli_executable_name("node.exe"), None);
    }

    #[test]
    fn selects_stable_cli_ancestor_across_all_cli_and_ide_patterns() {
        // Claude Code: powershell hook -> bash -> claude.exe -> WindowsTerminal.exe
        let cc_chain = vec![
            (5001, "powershell.exe".to_string()),
            (4001, "claude.exe".to_string()),
            (3001, "windowsterminal.exe".to_string()),
        ];
        assert_eq!(select_cli_ancestor_from_chain(&cc_chain), Some(4001));

        // OpenCode in-process: opencode.exe -> WindowsTerminal.exe
        let oc_chain = vec![
            (6001, "opencode.exe".to_string()),
            (3001, "windowsterminal.exe".to_string()),
        ];
        assert_eq!(select_cli_ancestor_from_chain(&oc_chain), Some(6001));

        // npm/Node-hosted CLI with ephemeral helper worker: powershell -> node(worker) -> node(cli) -> WindowsTerminal
        let npm_chain = vec![
            (7005, "powershell.exe".to_string()),
            (7004, "node.exe".to_string()),
            (7001, "node.exe".to_string()),
            (3001, "windowsterminal.exe".to_string()),
        ];
        assert_eq!(select_cli_ancestor_from_chain(&npm_chain), Some(7001));

        // IDE hook: powershell -> Cursor.exe -> explorer.exe
        let ide_chain = vec![
            (8002, "powershell.exe".to_string()),
            (8001, "cursor.exe".to_string()),
            (1000, "explorer.exe".to_string()),
        ];
        assert_eq!(select_cli_ancestor_from_chain(&ide_chain), Some(8001));
    }

    #[test]
    fn minimal_island_bar_wide_expands_hit_region() {
        // Window 300x100 at (0, 0), scale 1.0, Top edge.
        // Center bar is [88..212]. Narrow padding is 8 (80..220), thick is 19.
        // Wide padding is 24 (64..236), thick is 30.
        assert!(!is_point_in_minimal_island_bar_ex(
            DockEdge::Top, 0, 0, 300, 100, 1.0, 150, 24, false
        ));
        assert!(is_point_in_minimal_island_bar_ex(
            DockEdge::Top, 0, 0, 300, 100, 1.0, 150, 24, true
        ));
        assert!(!is_point_in_minimal_island_bar_ex(
            DockEdge::Top, 0, 0, 300, 100, 1.0, 70, 10, false
        ));
        assert!(is_point_in_minimal_island_bar_ex(
            DockEdge::Top, 0, 0, 300, 100, 1.0, 70, 10, true
        ));
    }
}

//! Privacy-preserving global keyboard/mouse activity counter via Win32 Raw Input.
//!
//! Uses `RegisterRawInputDevices` (`RIDEV_INPUTSINK`) on a dedicated `HWND_MESSAGE`
//! window instead of `WH_KEYBOARD_LL` / `WH_MOUSE_LL`. Only counts key down edges
//! (filtering key-repeat via a 256-entry `bool` pressed table) and mouse button down
//! transitions in memory — never records key codes, text, coordinates, or windows.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64};
    use std::sync::mpsc;
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};
    use tracing::warn;
    use windows::core::{w, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{
        OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::Input::{
        GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
        RAWINPUTHEADER, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
    };
    use windows::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
        GetMessageW, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, PostMessageW,
        PostQuitMessage, RegisterClassW, SetWindowLongPtrW, TranslateMessage, GWLP_USERDATA,
        HWND_MESSAGE, MSG, RI_KEY_BREAK, RI_MOUSE_HWHEEL, RI_MOUSE_LEFT_BUTTON_DOWN,
        RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_WHEEL, WINDOW_EX_STYLE,
        WINDOW_STYLE, WM_CLOSE, WM_DESTROY, WM_INPUT, WNDCLASSW,
    };

    const WHEEL_DELTA: i32 = 120;
    const RAW_SILENCE_FALLBACK_MS: u64 = 450;
    const RAW_KEY_STATE_RESET_GAP_MS: u64 = 2000;
    const MOUSE_FALLBACK_VKS: [i32; 3] = [0x01, 0x02, 0x04];

    fn is_tracked_keyboard_vk(vk: i32) -> bool {
        matches!(vk, 0x08..=0xFE) && !matches!(vk, 0x10 | 0x11 | 0x12 | 0xE7 | 0xFF)
    }

    fn foreground_may_block_raw_input() -> bool {
        unsafe {
            if let Ok(state) = SHQueryUserNotificationState() {
                if state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_BUSY {
                    return true;
                }
            }
            let hwnd = GetForegroundWindow();
            if hwnd.0.is_null() {
                return false;
            }
            let mut pid = 0u32;
            let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 {
                return false;
            }
            let proc_handle = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                Ok(h) => h,
                Err(_) => return true, // Access denied / protected anti-cheat process
            };

            let mut is_explorer = false;
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            if QueryFullProcessImageNameW(
                proc_handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok()
                && len > 0
            {
                let full = String::from_utf16_lossy(&buf[..len as usize]);
                if let Some(name) = Path::new(&full).file_name().and_then(|n| n.to_str()) {
                    is_explorer = name.eq_ignore_ascii_case("explorer.exe");
                }
            }

            if !is_explorer {
                let mut rect = RECT::default();
                if GetWindowRect(hwnd, &mut rect).is_ok() {
                    let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                    let mut mon_info = MONITORINFO {
                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if GetMonitorInfoW(hmon, &mut mon_info).as_bool() {
                        let m = mon_info.rcMonitor;
                        if rect.left <= m.left
                            && rect.top <= m.top
                            && rect.right >= m.right
                            && rect.bottom >= m.bottom
                        {
                            let _ = CloseHandle(proc_handle);
                            return true;
                        }
                    }
                }
            }

            let mut token = windows::Win32::Foundation::HANDLE::default();
            if OpenProcessToken(proc_handle, TOKEN_QUERY, &mut token).is_err() {
                let _ = CloseHandle(proc_handle);
                return true; // Access denied / elevated process
            }
            let mut elevation = TOKEN_ELEVATION::default();
            let mut ret_len = 0u32;
            let elevated = GetTokenInformation(
                token,
                TokenElevation,
                Some((&mut elevation as *mut TOKEN_ELEVATION).cast::<c_void>()),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut ret_len,
            )
            .is_ok()
                && elevation.TokenIsElevated != 0;
            let _ = CloseHandle(token);
            let _ = CloseHandle(proc_handle);
            elevated
        }
    }

    struct RawInputState {
        key_count: Arc<AtomicU32>,
        click_count: Arc<AtomicU32>,
        origin: Instant,
        last_raw_input_ms: Arc<AtomicU64>,
        keys_down: [bool; 256],
        wheel_accum: i32,
    }

    pub struct InputCounterHandle {
        key_count: Arc<AtomicU32>,
        click_count: Arc<AtomicU32>,
        hwnd: AtomicIsize,
        stop_flag: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
        fallback_thread: Option<JoinHandle<()>>,
    }

    impl InputCounterHandle {
        pub fn start() -> Result<Self, String> {
            let key_count = Arc::new(AtomicU32::new(0));
            let click_count = Arc::new(AtomicU32::new(0));
            let origin = Instant::now();
            let last_raw_input_ms = Arc::new(AtomicU64::new(0));
            let stop_flag = Arc::new(AtomicBool::new(false));
            let kc = key_count.clone();
            let cc = click_count.clone();
            let last_raw_for_sink = last_raw_input_ms.clone();
            let (tx, rx) = mpsc::sync_channel::<Result<isize, String>>(1);

            let thread = std::thread::Builder::new()
                .name("hanbao-raw-input".to_string())
                .spawn(move || unsafe {
                    let hinstance: HINSTANCE = match GetModuleHandleW(PCWSTR::null()) {
                        Ok(h) => h.into(),
                        Err(e) => {
                            let _ = tx.send(Err(format!("GetModuleHandleW failed: {e}")));
                            return;
                        }
                    };

                    let class_name = w!("HanbaoRawInputSinkClass");
                    let wc = WNDCLASSW {
                        lpfnWndProc: Some(raw_input_wnd_proc),
                        hInstance: hinstance,
                        lpszClassName: class_name,
                        ..Default::default()
                    };
                    // RegisterClassW returns 0 if already registered by an earlier start(); ignore that case.
                    let _ = RegisterClassW(&wc);

                    let hwnd = match CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        class_name,
                        w!(""),
                        WINDOW_STYLE(0),
                        0,
                        0,
                        0,
                        0,
                        HWND_MESSAGE,
                        None,
                        hinstance,
                        None,
                    ) {
                        Ok(h) if !h.0.is_null() => h,
                        Ok(_) => {
                            let _ = tx.send(Err("CreateWindowExW returned null HWND".to_string()));
                            return;
                        }
                        Err(e) => {
                            let _ = tx.send(Err(format!("CreateWindowExW failed: {e}")));
                            return;
                        }
                    };

                    let mut state = Box::new(RawInputState {
                        key_count: kc,
                        click_count: cc,
                        origin,
                        last_raw_input_ms: last_raw_for_sink,
                        keys_down: [false; 256],
                        wheel_accum: 0,
                    });
                    SetWindowLongPtrW(
                        hwnd,
                        GWLP_USERDATA,
                        (&mut *state as *mut RawInputState) as isize,
                    );

                    let devices = [
                        RAWINPUTDEVICE {
                            usUsagePage: 0x01,
                            usUsage: 0x06,
                            dwFlags: RIDEV_INPUTSINK,
                            hwndTarget: hwnd,
                        },
                        RAWINPUTDEVICE {
                            usUsagePage: 0x01,
                            usUsage: 0x02,
                            dwFlags: RIDEV_INPUTSINK,
                            hwndTarget: hwnd,
                        },
                    ];

                    if let Err(e) = RegisterRawInputDevices(
                        &devices,
                        std::mem::size_of::<RAWINPUTDEVICE>() as u32,
                    ) {
                        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                        let _ = DestroyWindow(hwnd);
                        let _ = tx.send(Err(format!("RegisterRawInputDevices failed: {e}")));
                        return;
                    }

                    let _ = tx.send(Ok(hwnd.0 as isize));

                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }

                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(state);
                })
                .map_err(|e| format!("failed to spawn raw input thread: {e}"))?;

            let hwnd = match rx.recv() {
                Ok(Ok(hwnd)) => hwnd,
                Ok(Err(err)) => {
                    let _ = thread.join();
                    return Err(err);
                }
                Err(_) => {
                    let _ = thread.join();
                    return Err("raw input thread exited before initialization".to_string());
                }
            };

            let fb_kc = key_count.clone();
            let fb_cc = click_count.clone();
            let fb_last_raw = last_raw_input_ms.clone();
            let fb_stop = stop_flag.clone();
            let fallback_thread = std::thread::Builder::new()
                .name("hanbao-raw-input-fallback".to_string())
                .spawn(move || {
                    let mut prev_down = [false; 256];
                    let mut primed = false;
                    let mut may_block = false;
                    let mut check_tick: u32 = 0;

                    while !fb_stop.load(Ordering::Acquire) {
                        if !may_block || check_tick % 10 == 0 {
                            may_block = foreground_may_block_raw_input();
                        }
                        check_tick = check_tick.wrapping_add(1);

                        if !may_block {
                            primed = false;
                            std::thread::sleep(Duration::from_millis(250));
                            continue;
                        }

                        let now_ms = origin.elapsed().as_millis() as u64;
                        let raw_silent = now_ms
                            .saturating_sub(fb_last_raw.load(Ordering::Relaxed))
                            >= RAW_SILENCE_FALLBACK_MS;

                        let mut added_clicks = 0u32;
                        let mut added_keys = 0u32;

                        unsafe {
                            for &vk in &MOUSE_FALLBACK_VKS {
                                let down = (GetAsyncKeyState(vk) as u16 & 0x8000) != 0;
                                let idx = vk as usize;
                                if primed && down && !prev_down[idx] && raw_silent {
                                    added_clicks = added_clicks.saturating_add(1);
                                }
                                prev_down[idx] = down;
                            }
                            for vk in 0x08..=0xFE {
                                if !is_tracked_keyboard_vk(vk) {
                                    continue;
                                }
                                let down = (GetAsyncKeyState(vk) as u16 & 0x8000) != 0;
                                let idx = vk as usize;
                                if primed && down && !prev_down[idx] && raw_silent {
                                    added_keys = added_keys.saturating_add(1);
                                }
                                prev_down[idx] = down;
                            }
                        }

                        if !primed {
                            primed = true;
                        } else {
                            if added_clicks > 0 {
                                fb_cc.fetch_add(added_clicks, Ordering::Relaxed);
                            }
                            if added_keys > 0 {
                                fb_kc.fetch_add(added_keys, Ordering::Relaxed);
                            }
                        }

                        std::thread::sleep(Duration::from_millis(25));
                    }
                })
                .ok();

            Ok(Self {
                key_count,
                click_count,
                hwnd: AtomicIsize::new(hwnd),
                stop_flag,
                thread: Some(thread),
                fallback_thread,
            })
        }

        pub fn take_counts(&self) -> (u32, u32) {
            let keys = self.key_count.swap(0, Ordering::AcqRel);
            let clicks = self.click_count.swap(0, Ordering::AcqRel);
            (keys, clicks)
        }

        pub fn stop(&mut self) {
            self.stop_flag.store(true, Ordering::Release);
            let raw_hwnd = self.hwnd.swap(0, Ordering::AcqRel);
            if raw_hwnd != 0 {
                unsafe {
                    let hwnd = HWND(raw_hwnd as *mut c_void);
                    if let Err(e) = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)) {
                        warn!("PostMessageW(WM_CLOSE) to raw input sink failed: {e}");
                    }
                }
            }
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
            if let Some(handle) = self.fallback_thread.take() {
                let _ = handle.join();
            }
        }
    }

    impl Drop for InputCounterHandle {
        fn drop(&mut self) {
            self.stop();
        }
    }

    unsafe extern "system" fn raw_input_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_INPUT => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RawInputState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    let mut raw = RAWINPUT::default();
                    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
                    let header_size = std::mem::size_of::<RAWINPUTHEADER>() as u32;
                    let read = GetRawInputData(
                        HRAWINPUT(lparam.0 as *mut c_void),
                        RID_INPUT,
                        Some((&mut raw as *mut RAWINPUT).cast::<c_void>()),
                        &mut size,
                        header_size,
                    );
                    if read != u32::MAX && read >= header_size {
                        if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
                            let now_ms = state.origin.elapsed().as_millis() as u64;
                            let prev_ms = state.last_raw_input_ms.swap(now_ms, Ordering::Relaxed);
                            if now_ms.saturating_sub(prev_ms) > RAW_KEY_STATE_RESET_GAP_MS {
                                state.keys_down = [false; 256];
                            }
                            let kb = raw.data.keyboard;
                            let vkey = kb.VKey;
                            if vkey != 0xFF {
                                let idx = (vkey as usize) & 0xFF;
                                if (kb.Flags & (RI_KEY_BREAK as u16)) != 0 {
                                    state.keys_down[idx] = false;
                                } else if !state.keys_down[idx] {
                                    state.keys_down[idx] = true;
                                    state.key_count.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                        } else if raw.header.dwType == RIM_TYPEMOUSE.0 {
                            let now_ms = state.origin.elapsed().as_millis() as u64;
                            let _ = state.last_raw_input_ms.swap(now_ms, Ordering::Relaxed);
                            let flags = raw.data.mouse.Anonymous.Anonymous.usButtonFlags as u32;
                            let mut clicks = 0u32;
                            if (flags & RI_MOUSE_LEFT_BUTTON_DOWN) != 0 {
                                clicks += 1;
                            }
                            if (flags & RI_MOUSE_RIGHT_BUTTON_DOWN) != 0 {
                                clicks += 1;
                            }
                            if (flags & RI_MOUSE_MIDDLE_BUTTON_DOWN) != 0 {
                                clicks += 1;
                            }
                            if (flags & (RI_MOUSE_WHEEL | RI_MOUSE_HWHEEL)) != 0 {
                                let delta = (raw.data.mouse.Anonymous.Anonymous.usButtonData as i16)
                                    .unsigned_abs() as i32;
                                state.wheel_accum = state.wheel_accum.saturating_add(delta);
                                if state.wheel_accum >= WHEEL_DELTA {
                                    let notches = (state.wheel_accum / WHEEL_DELTA) as u32;
                                    state.wheel_accum %= WHEEL_DELTA;
                                    clicks = clicks.saturating_add(notches.min(2));
                                }
                            }
                            if clicks > 0 {
                                state.click_count.fetch_add(clicks, Ordering::Relaxed);
                            }
                        }
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct InputCounterHandle;

    impl InputCounterHandle {
        pub fn start() -> Result<Self, String> {
            Ok(Self)
        }

        pub fn take_counts(&self) -> (u32, u32) {
            (0, 0)
        }

        pub fn stop(&mut self) {}
    }
}

pub use imp::InputCounterHandle;

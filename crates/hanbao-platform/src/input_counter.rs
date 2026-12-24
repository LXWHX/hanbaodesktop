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
    use std::sync::atomic::AtomicIsize;
    use std::sync::mpsc;
    use std::thread::JoinHandle;
    use tracing::warn;
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::{
        GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
        RAWINPUTHEADER, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        GetWindowLongPtrW, PostMessageW, PostQuitMessage, RegisterClassW, SetWindowLongPtrW,
        TranslateMessage, GWLP_USERDATA, HWND_MESSAGE, MSG, RI_KEY_BREAK,
        RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_DOWN,
        RI_MOUSE_WHEEL, RI_MOUSE_HWHEEL, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_DESTROY,
        WM_INPUT, WNDCLASSW,
    };

    const WHEEL_DELTA: i32 = 120;

    struct RawInputState {
        key_count: Arc<AtomicU32>,
        click_count: Arc<AtomicU32>,
        keys_down: [bool; 256],
        wheel_accum: i32,
    }

    pub struct InputCounterHandle {
        key_count: Arc<AtomicU32>,
        click_count: Arc<AtomicU32>,
        hwnd: AtomicIsize,
        thread: Option<JoinHandle<()>>,
    }

    impl InputCounterHandle {
        pub fn start() -> Result<Self, String> {
            let key_count = Arc::new(AtomicU32::new(0));
            let click_count = Arc::new(AtomicU32::new(0));
            let kc = key_count.clone();
            let cc = click_count.clone();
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

            match rx.recv() {
                Ok(Ok(hwnd)) => Ok(Self {
                    key_count,
                    click_count,
                    hwnd: AtomicIsize::new(hwnd),
                    thread: Some(thread),
                }),
                Ok(Err(err)) => {
                    let _ = thread.join();
                    Err(err)
                }
                Err(_) => {
                    let _ = thread.join();
                    Err("raw input thread exited before initialization".to_string())
                }
            }
        }

        pub fn take_counts(&self) -> (u32, u32) {
            let keys = self.key_count.swap(0, Ordering::AcqRel);
            let clicks = self.click_count.swap(0, Ordering::AcqRel);
            (keys, clicks)
        }

        pub fn stop(&mut self) {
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

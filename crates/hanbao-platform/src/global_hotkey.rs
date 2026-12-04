use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use tracing::{info, warn};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_NOREPEAT, VK_SPACE,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, PostThreadMessageW, MSG, SW_SHOWNORMAL, WM_HOTKEY, WM_QUIT,
};

const HOTKEY_ID_TOGGLE_ISLAND: i32 = 0x4842;

pub struct GlobalHotkeyHandle {
    thread_id: Arc<AtomicU32>,
    stopped: Arc<AtomicBool>,
}

impl GlobalHotkeyHandle {
    pub fn unregister(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let tid = self.thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Register `Alt + Space` globally on a dedicated Win32 message thread.
pub fn install_toggle_island_hotkey<F>(on_trigger: F) -> GlobalHotkeyHandle
where
    F: Fn() + Send + Sync + 'static,
{
    let thread_id = Arc::new(AtomicU32::new(0));
    let stopped = Arc::new(AtomicBool::new(false));
    let tid_c = thread_id.clone();
    let stop_c = stopped.clone();

    let _ = std::thread::Builder::new()
        .name("hanbao-hotkey".into())
        .spawn(move || unsafe {
            let tid = GetCurrentThreadId();
            tid_c.store(tid, Ordering::SeqCst);

            let mods = MOD_ALT | MOD_NOREPEAT;
            if let Err(err) = RegisterHotKey(HWND::default(), HOTKEY_ID_TOGGLE_ISLAND, mods, VK_SPACE.0 as u32) {
                warn!("RegisterHotKey Alt+Space failed (maybe bound by another app): {}", err);
                return;
            }
            info!("registered global hotkey Alt+Space");

            let mut msg = MSG::default();
            while !stop_c.load(Ordering::Relaxed) && GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                if msg.message == WM_HOTKEY && msg.wParam.0 as i32 == HOTKEY_ID_TOGGLE_ISLAND {
                    on_trigger();
                }
            }

            let _ = UnregisterHotKey(HWND::default(), HOTKEY_ID_TOGGLE_ISLAND);
        });

    GlobalHotkeyHandle { thread_id, stopped }
}

/// Open a local file or folder with the Windows shell default handler.
pub fn shell_open_path(path: &str) -> Result<(), String> {
    let op = HSTRING::from("open");
    let file = HSTRING::from(path);
    let inst = unsafe {
        ShellExecuteW(
            HWND::default(),
            &op,
            &file,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (inst.0 as isize) <= 32 {
        Err(format!("ShellExecuteW failed ({})", inst.0 as isize))
    } else {
        Ok(())
    }
}

/// Reveal a local file or folder in Windows Explorer with item selected.
pub fn shell_reveal_path(path: &str) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("empty path".to_string());
    }
    std::process::Command::new("explorer.exe")
        .arg(format!("/select,{}", trimmed))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("failed to reveal path in explorer: {}", e))
}

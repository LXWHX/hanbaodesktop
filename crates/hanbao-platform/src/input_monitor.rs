//! Win32 Caps Lock & IME / input language switch monitor (MIT-compatible, inspired by xiaotang-daozai).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tracing::{info, warn};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, GetKeyboardLayout, VK_CAPITAL, VK_NUMLOCK, VK_SCROLL,
};
use windows::Win32::UI::TextServices::{
    CLSID_TF_InputProcessorProfiles, GUID_TFCAT_TIP_KEYBOARD, ITfInputProcessorProfileMgr,
    TF_INPUTPROCESSORPROFILE, TF_PROFILETYPE_INPUTPROCESSOR,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetGUIThreadInfo, GetMessageW, GetWindowThreadProcessId,
    PeekMessageW, PostThreadMessageW, SendMessageTimeoutW, SetWindowsHookExW, UnhookWindowsHookEx,
    GUITHREADINFO, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, PM_NOREMOVE, SMTO_ABORTIFHUNG,
    SMTO_ERRORONEXIT, WH_KEYBOARD_LL, WM_IME_CONTROL, WM_KEYDOWN, WM_KEYFIRST, WM_KEYLAST,
    WM_QUIT, WM_SYSKEYDOWN,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputState {
    pub context: (usize, usize),
    pub layout: usize,
    pub profile: Option<(u128, u128)>,
    pub native: Option<bool>,
}

impl InputState {
    pub fn label(self) -> &'static str {
        if self.native == Some(false) {
            return "英语";
        }
        match self.layout & 0x3ff {
            4 => "中文",
            9 => "英语",
            17 => "日语",
            18 => "韩语",
            _ => "已切换",
        }
    }

    pub fn short_label(self) -> &'static str {
        if self.native == Some(false) {
            return "英";
        }
        match self.layout & 0x3ff {
            4 => "中",
            9 => "英",
            17 => "日",
            18 => "韩",
            _ => "Aa",
        }
    }

    pub fn is_native_active(self) -> bool {
        if self.native == Some(false) {
            return false;
        }
        matches!(self.layout & 0x3ff, 4 | 17 | 18)
    }

    pub fn read() -> Option<Self> {
        Self::read_details(true)
    }

    pub(crate) fn identity() -> Option<Self> {
        Self::read_details(false)
    }

    fn read_details(details: bool) -> Option<Self> {
        unsafe {
            let foreground = GetForegroundWindow();
            if foreground.0.is_null() {
                return None;
            }
            let thread = GetWindowThreadProcessId(foreground, None);
            let mut info = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            let focus = if GetGUIThreadInfo(thread, &mut info).is_ok() && !info.hwndFocus.0.is_null()
            {
                info.hwndFocus
            } else {
                foreground
            };
            let layout = GetKeyboardLayout(GetWindowThreadProcessId(focus, None)).0 as usize;
            let mut native = None;
            if details && [4, 17, 18].contains(&(layout & 0x3ff)) {
                let ime = ImmGetDefaultIMEWnd(focus);
                if !ime.0.is_null() {
                    let query = |command: usize| {
                        let mut value = 0usize;
                        let ok = SendMessageTimeoutW(
                            ime,
                            WM_IME_CONTROL,
                            WPARAM(command),
                            LPARAM(0),
                            SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                            30,
                            Some(&mut value),
                        );
                        (ok.0 != 0).then_some(value)
                    };
                    // Query foreground IME window so cross-process IMCs stay readable.
                    native = query(0x0005).and_then(|open| {
                        if open == 0 {
                            Some(false)
                        } else {
                            query(0x0001).map(|mode| mode & 1 != 0)
                        }
                    });
                }
            }
            let profile = if details { active_profile(layout) } else { None };
            if GetForegroundWindow() != foreground {
                return None;
            }
            let current_focus =
                if GetGUIThreadInfo(thread, &mut info).is_ok() && !info.hwndFocus.0.is_null() {
                    info.hwndFocus
                } else {
                    foreground
                };
            if current_focus != focus {
                return None;
            }
            Some(Self {
                context: (foreground.0 as usize, focus.0 as usize),
                layout,
                profile,
                native,
            })
        }
    }
}

fn active_profile(layout: usize) -> Option<(u128, u128)> {
    thread_local! {
        static MANAGER: Option<ITfInputProcessorProfileMgr> = unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER).ok()
        };
    }
    MANAGER.with(|manager| unsafe {
        let mut profile = TF_INPUTPROCESSORPROFILE::default();
        manager
            .as_ref()?
            .GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut profile)
            .ok()?;
        (profile.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR
            && profile.langid == layout as u16
            && (profile.hklSubstitute.0.is_null() || profile.hklSubstitute.0 as usize == layout))
            .then_some((profile.clsid.to_u128(), profile.guidProfile.to_u128()))
    })
}

pub struct InputMonitor {
    last: Option<InputState>,
}

impl InputMonitor {
    pub fn new(initial: Option<InputState>) -> Self {
        Self { last: initial }
    }

    pub fn observe(&mut self, next: Option<InputState>, manual: bool) -> Option<&'static str> {
        let mut next = next.filter(|state| state.layout != 0)?;
        if self.last.is_some_and(|old| old.context != next.context) {
            self.last = Some(next);
            return None;
        }
        let changed = self.last.is_some_and(|old| {
            old.layout != next.layout
                || old
                    .profile
                    .zip(next.profile)
                    .is_some_and(|(a, b)| a != b)
                || old.native.zip(next.native).is_some_and(|(a, b)| a != b)
        });
        if let Some(old) = self.last.filter(|old| old.layout == next.layout) {
            if next.native.is_none()
                && !old
                    .profile
                    .zip(next.profile)
                    .is_some_and(|(a, b)| a != b)
            {
                next.native = old.native;
            }
            if next.profile.is_none() {
                next.profile = old.profile;
            }
        }
        self.last = Some(next);
        (changed && manual).then(|| next.label())
    }

    pub fn current(&self) -> Option<InputState> {
        self.last
    }
}

#[derive(Default)]
pub struct SwitchKeys {
    held: u8,
    used: bool,
    context: (usize, usize),
    pending: Option<((usize, usize), Instant)>,
}

impl SwitchKeys {
    pub fn modifier(vk: u32) -> u8 {
        match vk {
            0x10 | 0xa0 | 0xa1 => 1,
            0x11 | 0xa2 | 0xa3 => 2,
            0x12 | 0xa4 | 0xa5 => 4,
            0x5b | 0x5c => 8,
            _ => 0,
        }
    }

    /// Record a key event without querying foreground/focus windows on ordinary typing keys.
    /// Queries `context` only when a modifier changes or Space is pressed while Win is held,
    /// and never holds the mutex during the Win32 query.
    pub fn record(
        keys: &Mutex<Self>,
        vk: u32,
        down: bool,
        context: impl FnOnce() -> (usize, usize),
        now: Instant,
    ) -> Option<bool> {
        let context = if Self::modifier(vk) != 0 {
            context()
        } else {
            if !down {
                return None;
            }
            if vk == 0x20 && keys.try_lock().ok()?.held == 8 {
                context()
            } else {
                (0, 0)
            }
        };
        let mut guard = keys.try_lock().ok()?;
        let before = guard.pending;
        guard.key(vk, down, context, now);
        (before != guard.pending).then_some(guard.pending.is_some())
    }

    pub fn key(&mut self, vk: u32, down: bool, context: (usize, usize), now: Instant) {
        let bit = Self::modifier(vk);
        if bit == 0 {
            if down {
                self.pending = if vk == 0x20 && self.held == 8 {
                    Some((context, now))
                } else {
                    None
                };
                self.used = true;
            }
            return;
        }
        if down && self.held == 0 {
            self.used = false;
            self.context = context;
        }
        if self.context != context {
            self.used = true;
            self.pending = None;
        }
        let before = self.held;
        if down {
            self.held |= bit;
        } else {
            self.held &= !bit;
        }
        let chord = if down { self.held } else { before };
        // Shift, Ctrl+Shift, Alt+Shift; typing another key cancels switch intent.
        if !self.used && chord & 1 != 0 && chord & 8 == 0 {
            self.pending = Some((context, now));
        }
    }

    pub fn allows(&mut self, context: (usize, usize), now: Instant) -> bool {
        if self.pending.is_some_and(|(target, at)| {
            target != context || now.saturating_duration_since(at) > Duration::from_millis(500)
        }) {
            self.pending = None;
        }
        self.pending.is_some()
    }

    pub fn clear(&mut self) {
        self.pending = None;
        self.used = true;
    }
}

static SWITCH_AT: AtomicU64 = AtomicU64::new(0);
static HOOK_ACTIVE: AtomicBool = AtomicBool::new(false);

fn shared_switch_keys() -> &'static Mutex<SwitchKeys> {
    static KEYS: OnceLock<Mutex<SwitchKeys>> = OnceLock::new();
    KEYS.get_or_init(|| Mutex::new(SwitchKeys::default()))
}

fn switch_recent() -> bool {
    let at = SWITCH_AT.load(Ordering::Relaxed);
    at != 0 && unsafe { GetTickCount64() }.saturating_sub(at) <= 500
}

unsafe extern "system" fn on_ll_key(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == 0 && HOOK_ACTIVE.load(Ordering::Relaxed) {
        let event = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        if !event.flags.contains(LLKHF_INJECTED) {
            let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let context = || {
                let foreground = GetForegroundWindow();
                let thread = GetWindowThreadProcessId(foreground, None);
                let mut info = GUITHREADINFO {
                    cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                    ..Default::default()
                };
                let focus =
                    if GetGUIThreadInfo(thread, &mut info).is_ok() && !info.hwndFocus.0.is_null() {
                        info.hwndFocus
                    } else {
                        foreground
                    };
                (foreground.0 as usize, focus.0 as usize)
            };
            if let Some(pending) = SwitchKeys::record(
                shared_switch_keys(),
                event.vkCode,
                down,
                context,
                Instant::now(),
            ) {
                let at = if pending { GetTickCount64() } else { 0 };
                SWITCH_AT.store(at, Ordering::Relaxed);
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

/// Read the current Windows Caps Lock, Num Lock, and Scroll Lock toggle states.
pub fn read_lock_keys() -> (bool, bool, bool) {
    unsafe {
        let _ = PeekMessageW(
            &mut MSG::default(),
            HWND::default(),
            WM_KEYFIRST,
            WM_KEYLAST,
            PM_NOREMOVE,
        );
        let toggled = |vk: u16| (GetKeyState(i32::from(vk)) & 1) != 0;
        (
            toggled(VK_CAPITAL.0),
            toggled(VK_NUMLOCK.0),
            toggled(VK_SCROLL.0),
        )
    }
}

/// Read the current Windows Caps Lock toggle state.
pub fn is_caps_lock_on() -> bool {
    read_lock_keys().0
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputMonitorEvent {
    CapsLockChanged {
        on: bool,
    },
    InputLanguageChanged {
        label: &'static str,
        short: &'static str,
        is_native: bool,
        caps_lock_on: bool,
    },
    StateSynced {
        caps_lock: bool,
        num_lock: bool,
        scroll_lock: bool,
        lang_label: &'static str,
        lang_short: &'static str,
        is_native: bool,
    },
}

pub struct InputMonitorHandle {
    stopped: Arc<AtomicBool>,
    hook_thread_id: Arc<AtomicU32>,
}

impl InputMonitorHandle {
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        HOOK_ACTIVE.store(false, Ordering::SeqCst);
        let tid = self.hook_thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for InputMonitorHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Start monitoring Caps Lock and IME/input language switches on background threads.
pub fn install_input_monitor<F, G>(enabled_fn: F, on_event: G) -> InputMonitorHandle
where
    F: Fn() -> (bool, bool) + Send + Sync + 'static,
    G: Fn(InputMonitorEvent) + Send + Sync + 'static,
{
    let stopped = Arc::new(AtomicBool::new(false));
    let hook_thread_id = Arc::new(AtomicU32::new(0));

    let stop_hook = stopped.clone();
    let tid_hook = hook_thread_id.clone();
    let _ = std::thread::Builder::new()
        .name("hanbao-input-hook".into())
        .spawn(move || unsafe {
            let tid = GetCurrentThreadId();
            tid_hook.store(tid, Ordering::SeqCst);
            let hmod = match GetModuleHandleW(None) {
                Ok(m) => HINSTANCE(m.0),
                Err(err) => {
                    warn!("GetModuleHandleW failed for input hook: {}", err);
                    return;
                }
            };
            let hook: HHOOK = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_ll_key), hmod, 0) {
                Ok(h) => h,
                Err(err) => {
                    warn!("SetWindowsHookExW(WH_KEYBOARD_LL) failed: {}", err);
                    return;
                }
            };
            info!("installed low-level keyboard switch monitor hook");
            let mut msg = MSG::default();
            while !stop_hook.load(Ordering::Relaxed)
                && GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool()
            {}
            let _ = UnhookWindowsHookEx(hook);
        });

    let stop_poll = stopped.clone();
    let _ = std::thread::Builder::new()
        .name("hanbao-input-poll".into())
        .spawn(move || {
            let (mut last_caps, _, _) = read_lock_keys();
            let mut monitor = InputMonitor::new(InputState::read());
            let mut last_input_at = Instant::now();
            let mut was_ime_enabled = false;
            let mut last_synced: Option<(bool, bool, bool, &'static str, &'static str, bool)> = None;

            while !stop_poll.load(Ordering::Relaxed) {
                let (caps_enabled, ime_enabled) = enabled_fn();
                HOOK_ACTIVE.store(ime_enabled, Ordering::Relaxed);

                if !caps_enabled && !ime_enabled {
                    was_ime_enabled = false;
                    if let Ok(mut keys) = shared_switch_keys().lock() {
                        keys.clear();
                    }
                    SWITCH_AT.store(0, Ordering::Relaxed);
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }

                let (caps_now, num_now, scroll_now) = read_lock_keys();
                if caps_now != last_caps {
                    last_caps = caps_now;
                    if caps_enabled {
                        on_event(InputMonitorEvent::CapsLockChanged { on: caps_now });
                    }
                }

                if ime_enabled {
                    if !was_ime_enabled {
                        was_ime_enabled = true;
                        monitor = InputMonitor::new(InputState::read());
                        last_input_at = Instant::now();
                    } else {
                        let identity = InputState::identity();
                        let prev = monitor.current();
                        let layout_or_ctx_changed = identity.map(|s| (s.context, s.layout))
                            != prev.map(|s| (s.context, s.layout));
                        if layout_or_ctx_changed
                            || switch_recent()
                            || last_input_at.elapsed() >= Duration::from_secs(1)
                        {
                            let next = InputState::read();
                            last_input_at = Instant::now();
                            let manual = next
                                .and_then(|s| {
                                    shared_switch_keys()
                                        .lock()
                                        .ok()
                                        .map(|mut k| k.allows(s.context, Instant::now()))
                                })
                                .unwrap_or(false);
                            if let Some(label) = monitor.observe(next, manual) {
                                if let Ok(mut keys) = shared_switch_keys().lock() {
                                    keys.clear();
                                }
                                SWITCH_AT.store(0, Ordering::Relaxed);
                                let cur = monitor.current();
                                let short = cur.map(|s| s.short_label()).unwrap_or("Aa");
                                let is_native = cur.map(|s| s.is_native_active()).unwrap_or(false);
                                on_event(InputMonitorEvent::InputLanguageChanged {
                                    label,
                                    short,
                                    is_native,
                                    caps_lock_on: caps_now,
                                });
                            }
                        }
                    }
                } else {
                    was_ime_enabled = false;
                }

                let cur_state = monitor.current();
                let lang_label = cur_state.map(|s| s.label()).unwrap_or("英语");
                let lang_short = cur_state.map(|s| s.short_label()).unwrap_or("英");
                let is_native = cur_state.map(|s| s.is_native_active()).unwrap_or(false);
                let synced_tuple = (
                    caps_now,
                    num_now,
                    scroll_now,
                    lang_label,
                    lang_short,
                    is_native,
                );
                if last_synced != Some(synced_tuple) {
                    last_synced = Some(synced_tuple);
                    on_event(InputMonitorEvent::StateSynced {
                        caps_lock: caps_now,
                        num_lock: num_now,
                        scroll_lock: scroll_now,
                        lang_label,
                        lang_short,
                        is_native,
                    });
                }

                std::thread::sleep(Duration::from_millis(100));
            }
        });

    InputMonitorHandle {
        stopped,
        hook_thread_id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chinese(native: Option<bool>) -> InputState {
        InputState {
            context: (1, 11),
            layout: 0xe0200804,
            profile: Some((1, 2)),
            native,
        }
    }

    #[test]
    fn shift_changes_between_chinese_and_english_without_changing_layout() {
        let mut monitor = InputMonitor::new(Some(chinese(Some(true))));
        assert_eq!(monitor.observe(Some(chinese(Some(false))), true), Some("英语"));
        assert_eq!(monitor.observe(Some(chinese(Some(true))), true), Some("中文"));
        assert_eq!(monitor.observe(Some(chinese(Some(true))), true), None);
    }

    #[test]
    fn window_switch_synchronizes_silently() {
        let mut monitor = InputMonitor::new(Some(chinese(Some(true))));
        let other = InputState {
            context: (2, 22),
            native: Some(false),
            ..chinese(Some(true))
        };
        assert_eq!(monitor.observe(Some(other), false), None);
        assert_eq!(monitor.observe(Some(chinese(Some(true))), false), None);
    }

    #[test]
    fn automatic_mode_change_without_switch_key_is_silent() {
        let mut monitor = InputMonitor::new(Some(chinese(Some(true))));
        assert_eq!(monitor.observe(Some(chinese(Some(false))), false), None);
    }

    #[test]
    fn switch_keys_recognize_input_shortcuts_and_reject_typing_chords() {
        let now = Instant::now();
        let ctx = (1, 11);
        for (first, second) in [(0xa2, 0xa0), (0xa0, 0xa2), (0xa4, 0xa0), (0x5b, 0x20)] {
            let mut keys = SwitchKeys::default();
            keys.key(first, true, ctx, now);
            keys.key(second, true, ctx, now);
            assert!(keys.allows(ctx, now));
        }

        let mut typing = SwitchKeys::default();
        typing.key(0xa0, true, ctx, now);
        typing.key(0x41, true, ctx, now);
        typing.key(0x41, false, ctx, now);
        typing.key(0xa0, false, ctx, now);
        assert!(!typing.allows(ctx, now));

        let mut ctrl_shift_n = SwitchKeys::default();
        ctrl_shift_n.key(0xa2, true, ctx, now);
        ctrl_shift_n.key(0xa0, true, ctx, now);
        ctrl_shift_n.key(0x4e, true, ctx, now);
        ctrl_shift_n.key(0xa0, false, ctx, now);
        ctrl_shift_n.key(0xa2, false, ctx, now);
        assert!(!ctrl_shift_n.allows(ctx, now));
    }

    #[test]
    fn switch_keys_expire_after_500ms_and_across_contexts() {
        let now = Instant::now();
        let ctx = (1, 11);
        let mut keys = SwitchKeys::default();
        keys.key(0xa0, true, ctx, now);
        keys.key(0xa0, false, ctx, now);
        assert!(!keys.allows(ctx, now + Duration::from_millis(501)));

        keys.key(0xa0, true, ctx, now);
        keys.key(0xa0, false, ctx, now);
        assert!(!keys.allows((2, 22), now));
    }

    #[test]
    fn normal_typing_skips_foreground_queries_and_cancels_shift() {
        let keys = Mutex::new(SwitchKeys::default());
        let context = || {
            assert!(keys.try_lock().is_ok());
            (1, 11)
        };
        let press = |vk, down| {
            SwitchKeys::record(
                &keys,
                vk,
                down,
                || panic!("ordinary typing key must not query foreground window"),
                Instant::now(),
            )
        };
        assert_eq!(SwitchKeys::record(&keys, 0xa0, true, context, Instant::now()), Some(true));
        assert_eq!(press(0x41, true), Some(false));
        for vk in [0x41, 0x20, 0x31, 0x0d, 0x70] {
            for down in [true, false] {
                assert_eq!(press(vk, down), None);
            }
        }
        assert_eq!(SwitchKeys::record(&keys, 0xa0, false, context, Instant::now()), None);
        SwitchKeys::record(&keys, 0x5b, true, context, Instant::now());
        assert_eq!(SwitchKeys::record(&keys, 0x20, true, context, Instant::now()), Some(true));
        assert!(keys.lock().unwrap().allows((1, 11), Instant::now()));
    }
}

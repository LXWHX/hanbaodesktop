use crate::registry::{BoxModuleFuture, Module, ModuleContext};
use hanbao_core::{AppEvent, InputStatusPayload, ModuleCategory, ModuleManifest};
use hanbao_platform::{install_input_monitor, read_lock_keys, InputMonitorEvent, InputState};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio_util::sync::CancellationToken;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct InputStatusSettings {
    pub show_lang_indicator: bool,
    pub show_caps_indicator: bool,
    pub show_num_indicator: bool,
    pub show_scroll_indicator: bool,
    pub caps_lock_hud: bool,
    pub input_language_hud: bool,
}

impl Default for InputStatusSettings {
    fn default() -> Self {
        Self {
            show_lang_indicator: true,
            show_caps_indicator: true,
            show_num_indicator: false,
            show_scroll_indicator: false,
            caps_lock_hud: true,
            input_language_hud: true,
        }
    }
}

impl InputStatusSettings {
    pub fn from_json(v: &serde_json::Value) -> Self {
        serde_json::from_value(v.clone()).unwrap_or_default()
    }
}

#[derive(Debug, Clone)]
struct LiveInputState {
    caps_lock: bool,
    num_lock: bool,
    scroll_lock: bool,
    lang_label: String,
    lang_short: String,
    is_native: bool,
}

impl Default for LiveInputState {
    fn default() -> Self {
        let (caps, num, scroll) = read_lock_keys();
        let st = InputState::read();
        Self {
            caps_lock: caps,
            num_lock: num,
            scroll_lock: scroll,
            lang_label: st.map(|s| s.label()).unwrap_or("英语").to_string(),
            lang_short: st.map(|s| s.short_label()).unwrap_or("英").to_string(),
            is_native: st.map(|s| s.is_native_active()).unwrap_or(false),
        }
    }
}

struct InputStatusInner {
    settings: Mutex<InputStatusSettings>,
    live: Mutex<LiveInputState>,
}

impl InputStatusInner {
    fn build_payload(&self) -> InputStatusPayload {
        let s = self
            .settings
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let l = self.live.lock().map(|g| g.clone()).unwrap_or_default();
        InputStatusPayload {
            caps_lock: l.caps_lock,
            num_lock: l.num_lock,
            scroll_lock: l.scroll_lock,
            lang_label: l.lang_label,
            lang_short: l.lang_short,
            is_native: l.is_native,
            show_lang_indicator: s.show_lang_indicator,
            show_caps_indicator: s.show_caps_indicator,
            show_num_indicator: s.show_num_indicator,
            show_scroll_indicator: s.show_scroll_indicator,
            caps_lock_hud: s.caps_lock_hud,
            input_language_hud: s.input_language_hud,
            updated_at_ms: now_ms(),
        }
    }

    fn emit(&self, ctx: &Arc<ModuleContext>) {
        if let Ok(val) = serde_json::to_value(self.build_payload()) {
            ctx.emit_data("input-status", val);
        }
    }
}

pub struct InputStatusModule {
    inner: Arc<InputStatusInner>,
}

impl InputStatusModule {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(InputStatusInner {
                settings: Mutex::new(InputStatusSettings::default()),
                live: Mutex::new(LiveInputState::default()),
            }),
        }
    }

    pub fn apply_settings(
        &self,
        ctx: &Arc<ModuleContext>,
        patch: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let updated = {
            let mut guard = self
                .inner
                .settings
                .lock()
                .map_err(|_| "input-status lock poisoned".to_string())?;
            if let Some(v) = patch.get("show_lang_indicator").and_then(|x| x.as_bool()) {
                guard.show_lang_indicator = v;
            }
            if let Some(v) = patch.get("show_caps_indicator").and_then(|x| x.as_bool()) {
                guard.show_caps_indicator = v;
            }
            if let Some(v) = patch.get("show_num_indicator").and_then(|x| x.as_bool()) {
                guard.show_num_indicator = v;
            }
            if let Some(v) = patch.get("show_scroll_indicator").and_then(|x| x.as_bool()) {
                guard.show_scroll_indicator = v;
            }
            if let Some(v) = patch.get("caps_lock_hud").and_then(|x| x.as_bool()) {
                guard.caps_lock_hud = v;
            }
            if let Some(v) = patch.get("input_language_hud").and_then(|x| x.as_bool()) {
                guard.input_language_hud = v;
            }
            guard.clone()
        };
        self.inner.emit(ctx);
        serde_json::to_value(&updated).map_err(|e| e.to_string())
    }

    pub fn export_settings_json(&self) -> serde_json::Value {
        self.inner
            .settings
            .lock()
            .ok()
            .and_then(|g| serde_json::to_value(&*g).ok())
            .unwrap_or_else(|| serde_json::json!({}))
    }
}

impl Default for InputStatusModule {
    fn default() -> Self {
        Self::new()
    }
}

impl Module for InputStatusModule {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: "input-status".to_string(),
            name: "输入状态灯".to_string(),
            description: "灵动岛常驻中英文输入模式、大小写/数字/滚动锁定灯与切换短提示".to_string(),
            category: ModuleCategory::System,
            icon: "keyboard".to_string(),
            default_enabled: false,
            requires_permissions: vec![],
            phase: "Phase 2".to_string(),
            coming_soon: false,
            overhead_hint: "事件驱动 · 关闭零钩子".to_string(),
        }
    }

    fn start(
        &self,
        settings: serde_json::Value,
        ctx: Arc<ModuleContext>,
        cancel: CancellationToken,
    ) -> BoxModuleFuture {
        let parsed = InputStatusSettings::from_json(&settings);
        if let Ok(mut guard) = self.inner.settings.lock() {
            *guard = parsed;
        }
        if let Ok(mut live) = self.inner.live.lock() {
            *live = LiveInputState::default();
        }
        let inner = self.inner.clone();

        Box::pin(async move {
            inner.emit(&ctx);

            let inner_cfg = inner.clone();
            let inner_ev = inner.clone();
            let ctx_ev = ctx.clone();

            let monitor_handle = install_input_monitor(
                move || {
                    inner_cfg
                        .settings
                        .lock()
                        .map(|s| {
                            let locks = s.show_caps_indicator
                                || s.show_num_indicator
                                || s.show_scroll_indicator
                                || s.caps_lock_hud;
                            let ime = s.show_lang_indicator || s.input_language_hud;
                            (locks, ime)
                        })
                        .unwrap_or((true, true))
                },
                move |ev| match ev {
                    InputMonitorEvent::CapsLockChanged { on } => {
                        if let Ok(mut l) = inner_ev.live.lock() {
                            l.caps_lock = on;
                        }
                        let hud_on = inner_ev
                            .settings
                            .lock()
                            .map(|s| s.caps_lock_hud)
                            .unwrap_or(true);
                        inner_ev.emit(&ctx_ev);
                        if hud_on {
                            ctx_ev.sink.emit(AppEvent::InputHudNotice {
                                kind: "caps_lock".to_string(),
                                label: if on { "已开启" } else { "已关闭" }.to_string(),
                                active: on,
                                caps_lock_on: on,
                            });
                        }
                    }
                    InputMonitorEvent::InputLanguageChanged {
                        label,
                        short,
                        is_native,
                        caps_lock_on,
                    } => {
                        if let Ok(mut l) = inner_ev.live.lock() {
                            l.caps_lock = caps_lock_on;
                            l.lang_label = label.to_string();
                            l.lang_short = short.to_string();
                            l.is_native = is_native;
                        }
                        let hud_on = inner_ev
                            .settings
                            .lock()
                            .map(|s| s.input_language_hud)
                            .unwrap_or(true);
                        inner_ev.emit(&ctx_ev);
                        if hud_on {
                            ctx_ev.sink.emit(AppEvent::InputHudNotice {
                                kind: "input_language".to_string(),
                                label: label.to_string(),
                                active: is_native,
                                caps_lock_on,
                            });
                        }
                    }
                    InputMonitorEvent::StateSynced {
                        caps_lock,
                        num_lock,
                        scroll_lock,
                        lang_label,
                        lang_short,
                        is_native,
                    } => {
                        if let Ok(mut l) = inner_ev.live.lock() {
                            l.caps_lock = caps_lock;
                            l.num_lock = num_lock;
                            l.scroll_lock = scroll_lock;
                            l.lang_label = lang_label.to_string();
                            l.lang_short = lang_short.to_string();
                            l.is_native = is_native;
                        }
                        inner_ev.emit(&ctx_ev);
                    }
                },
            );

            cancel.cancelled().await;
            drop(monitor_handle);
        })
    }
}

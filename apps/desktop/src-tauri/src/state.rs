use hanbao_core::{
    AppConfig, AppEvent, AppEventEnvelope, AppRuntimeState, AppSnapshot, BatteryResidentLocation,
    DockEdge, OnboardingProgress, PetForm, PetIslandMode, UpdateStatusDto,
};
use hanbao_modules::{
    AiAgentHudModule, AiQuotaModule, ClipboardShelfModule, HealthReminderModule, InputStatusModule,
    LivePayModule, MediaSmtcModule, ModuleContext, ModuleEventSink, ModuleRegistry,
    PomodoroFocusModule, WeatherModule, WirelessBatteryModule, WordCardsModule,
};
use hanbao_platform::{
    clear_pet_region, compute_capsule_in_open_offset_with_capsule_h,
    compute_docked_island_physical_rect_with_capsule,
    compute_docked_island_physical_rect_with_capsule_h, compute_docked_island_rect,
    compute_lyrics_overlay_physical_rect, configure_island_window, configure_lyrics_window,
    configure_pet_window, configure_taskbar_widget_window,
    cursor_screen_physical, evaluate_capsule_drag_point, evaluate_edge_snap_zone,
    evaluate_edge_snap_zone_physical, get_foreground_window_info, get_monitor_work_area,
    get_monitor_work_area_at_point, get_monitor_work_area_at_window_center,
    get_window_physical_rect, hide_window_raw, is_any_mouse_button_down, is_browser_process,
    is_point_in_minimal_island_bar_ex, is_primary_mouse_down, is_vk_down, monitor_rect_at_point,
    move_pet_window_noactivate, move_pet_window_physical_noactivate, passthrough_key_vk,
    position_taskbar_widget_left_of_chevron, rects_overlap, set_island_click_through,
    set_island_input_focus, set_lyrics_click_through, set_pet_click_through, set_pet_logical_rect_noactivate,
    set_pet_logical_size_noactivate,
    set_pet_orbit_hit_test_config, set_pet_topmost_noactivate, set_pet_window_input_focus,
    set_window_exclude_from_capture,
    set_window_physical_bounds_noactivate, show_island_window_noactivate,
    show_pet_window_noactivate, show_lyrics_window_noactivate, sync_island_webview_size, window_dpi, ForegroundHookHandle,
    GlobalHotkeyHandle, MonitorWorkArea, OrbitHitTestConfig, CAPSULE_HORIZ_H, CAPSULE_HORIZ_MAX_H,
    CAPSULE_HORIZ_MAX_VIS_W, CAPSULE_HORIZ_VIS_W, CAPSULE_PAD_ALONG, CAPSULE_VERT_MAX_VIS_H,
    CAPSULE_VERT_VIS_H, ISLAND_OPEN_H, ISLAND_OPEN_W, LYRICS_OVERLAY_DEFAULT_H,
    LYRICS_OVERLAY_DEFAULT_W,
};
use hanbao_storage::Storage;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::ipc::Channel;
use tauri::{
    AppHandle, DragDropEvent, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use tracing::{info, warn};

pub const PET_LOGICAL_SIZE: i32 = 220;

pub fn hwnd_from_window(win: &WebviewWindow) -> Option<isize> {
    let handle = win.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

pub struct ChannelBus {
    seq: AtomicU64,
    channels: Mutex<HashMap<String, Channel<AppEventEnvelope>>>,
    inner_state: Mutex<Option<Arc<AppState>>>,
    activity_tx: tokio::sync::broadcast::Sender<hanbao_core::ActivityEvent>,
}

impl ChannelBus {
    pub fn new() -> Self {
        let (activity_tx, _) = tokio::sync::broadcast::channel(128);
        Self {
            seq: AtomicU64::new(1),
            channels: Mutex::new(HashMap::new()),
            inner_state: Mutex::new(None),
            activity_tx,
        }
    }

    pub fn subscribe_activity(&self) -> tokio::sync::broadcast::Receiver<hanbao_core::ActivityEvent> {
        self.activity_tx.subscribe()
    }

    pub fn emit_activity(&self, event: hanbao_core::ActivityEvent) {
        let _ = self.activity_tx.send(event);
    }

    pub fn attach_state(&self, state: Arc<AppState>) {
        if let Ok(mut guard) = self.inner_state.lock() {
            *guard = Some(state);
        }
    }

    pub fn register_channel(&self, label: String, ch: Channel<AppEventEnvelope>) -> u64 {
        if let Ok(mut map) = self.channels.lock() {
            map.insert(label, ch);
        }
        self.seq.load(Ordering::SeqCst)
    }

    pub fn unregister_channel(&self, label: &str) {
        if let Ok(mut map) = self.channels.lock() {
            map.remove(label);
        }
    }

    pub fn broadcast(&self, event: AppEvent) {
        let suppress = if let Ok(guard) = self.inner_state.lock() {
            if let Some(state) = guard.as_ref() {
                state.sync_from_event(&event);
                matches!(event, AppEvent::InputHudNotice { .. })
                    && state.should_suppress_input_hud()
            } else {
                false
            }
        } else {
            false
        };
        if suppress {
            return;
        }
        let seq = self.seq.fetch_add(1, Ordering::SeqCst);
        let env = AppEventEnvelope { seq, event };
        let channels = self
            .channels
            .lock()
            .map(|m| m.values().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        for ch in channels {
            let _ = ch.send(env.clone());
        }
    }

    pub fn send_to(&self, label: &str, event: AppEvent) {
        let seq = self.seq.fetch_add(1, Ordering::SeqCst);
        let env = AppEventEnvelope { seq, event };
        let ch = self
            .channels
            .lock()
            .ok()
            .and_then(|m| m.get(label).cloned());
        if let Some(ch) = ch {
            let _ = ch.send(env);
        }
    }
}

impl ModuleEventSink for ChannelBus {
    fn emit(&self, event: AppEvent) {
        self.broadcast(event);
    }

    fn emit_activity(&self, event: hanbao_core::ActivityEvent) {
        let _ = self.activity_tx.send(event);
    }
}

pub struct TrayCheckItems {
    pub autostart: tauri::menu::CheckMenuItem<tauri::Wry>,
    pub minimal_capsule: tauri::menu::CheckMenuItem<tauri::Wry>,
    pub hover_open_module: tauri::menu::CheckMenuItem<tauri::Wry>,
    pub auto_avoid: tauri::menu::CheckMenuItem<tauri::Wry>,
    pub lyrics_overlay: tauri::menu::CheckMenuItem<tauri::Wry>,
    pub lyrics_unlock: tauri::menu::MenuItem<tauri::Wry>,
}

pub struct AppState {
    pub storage: Storage,
    pub bus: Arc<ChannelBus>,
    pub registry: Mutex<ModuleRegistry>,
    pub module_ctx: Arc<ModuleContext>,
    pub weather_mod: Arc<WeatherModule>,
    pub clipboard_mod: Arc<ClipboardShelfModule>,
    pub pomodoro_mod: Arc<PomodoroFocusModule>,
    pub health_mod: Arc<HealthReminderModule>,
    pub battery_mod: Arc<WirelessBatteryModule>,
    pub ai_quota_mod: Arc<AiQuotaModule>,
    pub ai_agent_hud_mod: Arc<AiAgentHudModule>,
    pub live_pay_mod: Arc<LivePayModule>,
    pub input_status_mod: Arc<InputStatusModule>,
    pub word_cards_mod: Arc<WordCardsModule>,
    pub media_smtc_mod: Arc<MediaSmtcModule>,
    pub config: Mutex<AppConfig>,
    pub runtime: Mutex<AppRuntimeState>,
    pub mood: Mutex<String>,
    pub form: Mutex<PetForm>,
    pub docked: Mutex<bool>,
    pub dock_edge: Mutex<DockEdge>,
    pub dock_ratio: Mutex<f64>,
    pub last_island_page: Mutex<Option<String>>,
    pub island_open: Mutex<bool>,
    pub pet_visible: Mutex<bool>,
    pub pet_hwnd: Mutex<isize>,
    pub island_hwnd: Mutex<isize>,
    pub pet_menu_hwnd: Mutex<isize>,
    pub taskbar_battery_hwnd: Mutex<isize>,
    pub taskbar_battery_size: Mutex<(f64, f64)>,
    pub taskbar_is_light: AtomicBool,
    pub capsule_horiz_vis_w: Mutex<f64>,
    pub capsule_horiz_h: Mutex<f64>,
    pub capsule_vert_vis_h: Mutex<f64>,
    pub app_handle: OnceLock<AppHandle>,
    pub lyrics_overlay_hwnd: Mutex<isize>,
    pub lyrics_overlay_drag_active: AtomicBool,
    pub lyrics_overlay_building: AtomicBool,
    pub lyrics_overlay_has_content: AtomicBool,
    pub lyrics_overlay_anchor: Mutex<Option<(i32, i32)>>,
    pub lyrics_overlay_ratio_x: Mutex<f64>,
    pub lyrics_overlay_ratio_y: Mutex<f64>,
    pub pet_menu_open: AtomicBool,
    pub pet_menu_pinned: AtomicBool,
    pub pet_menu_seq: AtomicU64,
    pub island_anchored_to_pet: AtomicBool,
    pub pet_sleep_dnd: AtomicBool,
    pub last_user_activity_at: Mutex<std::time::Instant>,
    pub onboarding_progress: Mutex<OnboardingProgress>,
    pub fg_hook: Mutex<Option<ForegroundHookHandle>>,
    pub hotkey_handle: Mutex<Option<GlobalHotkeyHandle>>,
    pub caps_lock_on: AtomicBool,
    pub transition_seq: AtomicU64,
    pub drag_seq: AtomicU64,
    pub drag_active: AtomicBool,
    pub in_snap_zone: Mutex<Option<(DockEdge, f64)>>,
    pub dock_monitor_anchor: Mutex<Option<(i32, i32)>>,
    pub follow_mouse_pending: Mutex<Option<((i32, i32, i32, i32), std::time::Instant)>>,
    pub auto_avoiding: AtomicBool,
    pub fullscreen_hidden: AtomicBool,
    pub pet_auto_hidden: AtomicBool,
    pub passthrough_active: AtomicBool,
    pub pet_custom_rect_active: AtomicBool,
    pub pet_window_extra_pad_px: AtomicI32,
    pub oled_shift_px: Mutex<(i32, i32)>,
    pub tray_items: Mutex<Option<TrayCheckItems>>,
    pub update_status: Mutex<UpdateStatusDto>,
    pub mcp_bridge: Mutex<Option<crate::mcp::McpBridge>>,
    pub distribution_meta: crate::extension::DistributionMeta,
    pub family_instance_guard: Mutex<Option<hanbao_platform::SingleInstanceGuard>>,
    pub quitting: AtomicBool,
}

pub struct Phase1Handles {
    pub weather_mod: Arc<WeatherModule>,
    pub clipboard_mod: Arc<ClipboardShelfModule>,
    pub pomodoro_mod: Arc<PomodoroFocusModule>,
    pub health_mod: Arc<HealthReminderModule>,
    pub battery_mod: Arc<WirelessBatteryModule>,
    pub ai_quota_mod: Arc<AiQuotaModule>,
    pub ai_agent_hud_mod: Arc<AiAgentHudModule>,
    pub live_pay_mod: Arc<LivePayModule>,
    pub input_status_mod: Arc<InputStatusModule>,
    pub word_cards_mod: Arc<WordCardsModule>,
    pub media_smtc_mod: Arc<MediaSmtcModule>,
}

impl AppState {
    pub fn new(
        storage: Storage,
        bus: Arc<ChannelBus>,
        registry: ModuleRegistry,
        handles: Phase1Handles,
        config: AppConfig,
        runtime: AppRuntimeState,
        distribution_meta: crate::extension::DistributionMeta,
    ) -> Arc<Self> {
        #[cfg(feature = "pet-window")]
        let (mut pet_visible, docked) = (runtime.pet_visible, runtime.docked);
        #[cfg(not(feature = "pet-window"))]
        let (mut pet_visible, docked) = (false, true);
        if !pet_visible && !docked {
            pet_visible = true;
        }
        let dock_edge = runtime.dock_edge;
        let dock_ratio = runtime.dock_ratio;
        let dock_monitor_anchor = runtime.dock_monitor_anchor;
        let last_island_page = runtime.last_island_page.clone();
        let lyrics_overlay_anchor = runtime.lyrics_overlay_anchor;
        let lyrics_overlay_ratio_x = runtime.lyrics_overlay_ratio_x;
        let lyrics_overlay_ratio_y = runtime.lyrics_overlay_ratio_y;
        let module_ctx = registry.context();
        let state = Arc::new(Self {
            storage,
            bus: bus.clone(),
            registry: Mutex::new(registry),
            module_ctx,
            weather_mod: handles.weather_mod,
            clipboard_mod: handles.clipboard_mod,
            pomodoro_mod: handles.pomodoro_mod,
            health_mod: handles.health_mod,
            battery_mod: handles.battery_mod,
            ai_quota_mod: handles.ai_quota_mod,
            ai_agent_hud_mod: handles.ai_agent_hud_mod,
            live_pay_mod: handles.live_pay_mod,
            input_status_mod: handles.input_status_mod,
            word_cards_mod: handles.word_cards_mod,
            media_smtc_mod: handles.media_smtc_mod,
            config: Mutex::new(config),
            runtime: Mutex::new(runtime),
            mood: Mutex::new("idle".to_string()),
            form: Mutex::new(PetForm::Full),
            docked: Mutex::new(docked),
            dock_edge: Mutex::new(dock_edge),
            dock_ratio: Mutex::new(dock_ratio),
            last_island_page: Mutex::new(last_island_page),
            island_open: Mutex::new(false),
            pet_visible: Mutex::new(pet_visible),
            pet_hwnd: Mutex::new(0),
            island_hwnd: Mutex::new(0),
            pet_menu_hwnd: Mutex::new(0),
            taskbar_battery_hwnd: Mutex::new(0),
            taskbar_battery_size: Mutex::new((116.0, 32.0)),
            taskbar_is_light: AtomicBool::new(false),
            capsule_horiz_vis_w: Mutex::new(CAPSULE_HORIZ_VIS_W),
            capsule_horiz_h: Mutex::new(CAPSULE_HORIZ_H),
            capsule_vert_vis_h: Mutex::new(CAPSULE_VERT_VIS_H),
            app_handle: OnceLock::new(),
            lyrics_overlay_hwnd: Mutex::new(0),
            lyrics_overlay_drag_active: AtomicBool::new(false),
            lyrics_overlay_building: AtomicBool::new(false),
            lyrics_overlay_has_content: AtomicBool::new(false),
            lyrics_overlay_anchor: Mutex::new(lyrics_overlay_anchor),
            lyrics_overlay_ratio_x: Mutex::new(lyrics_overlay_ratio_x),
            lyrics_overlay_ratio_y: Mutex::new(lyrics_overlay_ratio_y),
            pet_menu_open: AtomicBool::new(false),
            pet_menu_pinned: AtomicBool::new(false),
            pet_menu_seq: AtomicU64::new(0),
            island_anchored_to_pet: AtomicBool::new(false),
            pet_sleep_dnd: AtomicBool::new(false),
            last_user_activity_at: Mutex::new(std::time::Instant::now()),
            onboarding_progress: Mutex::new(OnboardingProgress::default()),
            fg_hook: Mutex::new(None),
            hotkey_handle: Mutex::new(None),
            caps_lock_on: AtomicBool::new(hanbao_platform::is_caps_lock_on()),
            transition_seq: AtomicU64::new(0),
            drag_seq: AtomicU64::new(0),
            drag_active: AtomicBool::new(false),
            in_snap_zone: Mutex::new(None),
            dock_monitor_anchor: Mutex::new(dock_monitor_anchor),
            follow_mouse_pending: Mutex::new(None),
            auto_avoiding: AtomicBool::new(false),
            fullscreen_hidden: AtomicBool::new(false),
            pet_auto_hidden: AtomicBool::new(false),
            passthrough_active: AtomicBool::new(false),
            pet_custom_rect_active: AtomicBool::new(false),
            pet_window_extra_pad_px: AtomicI32::new(0),
            oled_shift_px: Mutex::new((0, 0)),
            tray_items: Mutex::new(None),
            update_status: Mutex::new(UpdateStatusDto::default()),
            mcp_bridge: Mutex::new(None),
            distribution_meta,
            family_instance_guard: Mutex::new(None),
            quitting: AtomicBool::new(false),
        });
        bus.attach_state(state.clone());
        state
    }

    pub fn sync_autostart(&self, desired: bool) -> Result<(), String> {
        hanbao_platform::autostart::sync_for(
            desired,
            self.distribution_meta.autostart_app_name,
            self.distribution_meta.legacy_autostart_names,
        )
    }

    pub fn enable_autostart(&self) -> Result<(), String> {
        hanbao_platform::autostart::enable_for(
            self.distribution_meta.autostart_app_name,
            self.distribution_meta.legacy_autostart_names,
        )
    }

    pub fn disable_autostart(&self) -> Result<(), String> {
        hanbao_platform::autostart::disable_for(
            self.distribution_meta.autostart_app_name,
            self.distribution_meta.legacy_autostart_names,
        )
    }

    pub fn is_autostart_enabled(&self) -> bool {
        hanbao_platform::autostart::is_enabled_for(self.distribution_meta.autostart_app_name)
    }

    pub fn is_coexistence_mode(&self) -> bool {
        self.config
            .lock()
            .map(|c| c.general.coexistence_mode)
            .unwrap_or(false)
    }

    pub fn sync_mcp_bridge(self: &Arc<Self>) {
        let enabled = self
            .config
            .lock()
            .map(|c| c.general.mcp_enabled)
            .unwrap_or(false);
        let Ok(mut slot) = self.mcp_bridge.lock() else {
            return;
        };
        if enabled {
            if slot.is_none() {
                match crate::mcp::McpBridge::start(self.clone()) {
                    Ok(bridge) => {
                        info!("local MCP bridge started");
                        *slot = Some(bridge);
                    }
                    Err(err) => {
                        warn!("failed to start local MCP bridge: {}", err);
                    }
                }
            }
        } else if slot.take().is_some() {
            info!("local MCP bridge stopped");
        }
    }

    pub fn should_suppress_input_hud(&self) -> bool {
        if self.fullscreen_hidden.load(Ordering::SeqCst)
            || self.auto_avoiding.load(Ordering::SeqCst)
        {
            return true;
        }
        self.config
            .lock()
            .map(|c| c.general.minimal_capsule)
            .unwrap_or(false)
    }

    pub fn sync_tray_checks(&self) {
        let (autostart, minimal_capsule, hover_open_module, auto_avoid) = self
            .config
            .lock()
            .map(|c| {
                (
                    c.general.autostart,
                    c.general.minimal_capsule,
                    c.general.hover_open_module,
                    c.general.auto_avoid,
                )
            })
            .unwrap_or((false, false, false, false));
        if let Ok(guard) = self.tray_items.lock() {
            if let Some(items) = guard.as_ref() {
                let _ = items.autostart.set_checked(autostart);
                let _ = items.minimal_capsule.set_checked(minimal_capsule);
                let _ = items.hover_open_module.set_checked(hover_open_module);
                let _ = items.auto_avoid.set_checked(auto_avoid);
                let (ov_enabled, ov_locked) = self.lyrics_overlay_flags();
                let _ = items.lyrics_overlay.set_checked(ov_enabled);
                let _ = items.lyrics_unlock.set_enabled(ov_enabled && ov_locked);
            }
        }
    }

    pub fn pet_logical_size(&self) -> i32 {
        self.config
            .lock()
            .map(|c| c.pet.size_px as i32)
            .unwrap_or(PET_LOGICAL_SIZE)
            .clamp(140, 320)
    }

    pub fn pet_island_mode(&self) -> PetIslandMode {
        self.config
            .lock()
            .map(|c| c.pet.pet_island_mode)
            .unwrap_or(PetIslandMode::Orbit)
    }

    pub fn is_orbit_mode(&self) -> bool {
        self.pet_island_mode() == PetIslandMode::Orbit
    }

    pub fn orbit_ring_radius(burger_size: i32) -> f64 {
        ((burger_size as f64) * 0.44 + 22.0).clamp(96.0, 158.0)
    }

    pub fn orbit_tunnel_y_offset(radius: f64) -> f64 {
        radius * 0.87
    }

    pub fn pet_window_logical_size(&self) -> i32 {
        let burger = self.pet_logical_size();
        let base = if self.is_orbit_mode() {
            ((Self::orbit_ring_radius(burger) + 28.0) * 2.0).round() as i32
        } else {
            burger
        };
        let extra = self.pet_window_extra_pad_px.load(Ordering::SeqCst).clamp(0, 200);
        base + extra
    }

    pub fn set_pet_window_extra_pad(&self, pad_px: i32) {
        let clamped = pad_px.clamp(0, 200);
        let prev = self.pet_window_extra_pad_px.swap(clamped, Ordering::SeqCst);
        if prev != clamped && !self.pet_custom_rect_active.load(Ordering::SeqCst) {
            self.sync_pet_window_geometry_preserve_center();
        }
    }

    pub fn pet_monitor_logical_work_size(&self) -> (i32, i32) {
        let work = self.current_work_area();
        let scale = work.scale().max(1.0);
        let w = ((work.right - work.left) as f64 / scale).round() as i32;
        let h = ((work.bottom - work.top) as f64 / scale).round() as i32;
        (w.max(640), h.max(480))
    }

    fn apply_orbit_hit_test_config(&self, hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        if self.is_orbit_mode() {
            let burger = self.pet_logical_size();
            let r = Self::orbit_ring_radius(burger);
            set_pet_orbit_hit_test_config(
                hwnd,
                Some(OrbitHitTestConfig {
                    burger_radius: (burger as f64) * 0.39,
                    ring_inner_r: r - 22.0,
                    ring_outer_r: r + 24.0,
                    tunnel_half_w: (r * 0.92).clamp(108.0, 136.0),
                    tunnel_center_y_offset: -Self::orbit_tunnel_y_offset(r),
                    tunnel_half_h: 20.0,
                }),
            );
        } else {
            set_pet_orbit_hit_test_config(hwnd, None);
        }
    }

    pub fn set_pet_window_custom_rect(&self, width: i32, height: i32) {
        let hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
        if hwnd == 0 {
            return;
        }
        self.pet_custom_rect_active.store(true, Ordering::SeqCst);
        set_pet_orbit_hit_test_config(hwnd, None);
        let _ = set_pet_logical_rect_noactivate(hwnd, width, height);
    }

    pub fn restore_pet_window_default_size(&self) {
        if !self.pet_custom_rect_active.swap(false, Ordering::SeqCst) {
            return;
        }
        let hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
        if hwnd == 0 {
            return;
        }
        let size = self.pet_window_logical_size();
        self.apply_orbit_hit_test_config(hwnd);
        let _ = set_pet_logical_size_noactivate(hwnd, size);
    }

    pub fn capsule_vis_dims(&self) -> (f64, f64) {
        let hw = self
            .capsule_horiz_vis_w
            .lock()
            .map(|v| *v)
            .unwrap_or(CAPSULE_HORIZ_VIS_W)
            .clamp(140.0, CAPSULE_HORIZ_MAX_VIS_W);
        let vh = self
            .capsule_vert_vis_h
            .lock()
            .map(|v| *v)
            .unwrap_or(CAPSULE_VERT_VIS_H)
            .clamp(128.0, CAPSULE_VERT_MAX_VIS_H);
        (hw, vh)
    }

    pub fn capsule_horiz_h_val(&self) -> f64 {
        self.capsule_horiz_h
            .lock()
            .map(|v| *v)
            .unwrap_or(CAPSULE_HORIZ_H)
            .clamp(CAPSULE_HORIZ_H, CAPSULE_HORIZ_MAX_H)
    }

    pub fn set_capsule_vis_dims(&self, horiz_vis_w: f64, vert_vis_h: f64, horiz_vis_h: Option<f64>) {
        let hw = horiz_vis_w.clamp(140.0, CAPSULE_HORIZ_MAX_VIS_W);
        let vh = vert_vis_h.clamp(128.0, CAPSULE_VERT_MAX_VIS_H);
        let hh = horiz_vis_h
            .unwrap_or(CAPSULE_HORIZ_H)
            .clamp(CAPSULE_HORIZ_H, CAPSULE_HORIZ_MAX_H);
        if let Ok(mut slot) = self.capsule_horiz_vis_w.lock() {
            *slot = hw;
        }
        if let Ok(mut slot) = self.capsule_vert_vis_h.lock() {
            *slot = vh;
        }
        if let Ok(mut slot) = self.capsule_horiz_h.lock() {
            *slot = hh;
        }
        let open = self.island_open.lock().map(|b| *b).unwrap_or(false);
        let dragging = self.drag_active.load(Ordering::SeqCst);
        let pet_anchored = self.island_anchored_to_pet.load(Ordering::SeqCst);
        let docked = self.docked.lock().map(|b| *b).unwrap_or(false);
        if !open
            && !dragging
            && !pet_anchored
            && !self.fullscreen_hidden.load(Ordering::SeqCst)
            && (docked || self.is_coexistence_mode())
        {
            let _ = self.position_island_for_state(false);
        }
    }

    pub fn lyrics_overlay_flags(&self) -> (bool, bool) {
        self.config
            .lock()
            .map(|c| {
                let m = c.modules.get("media-smtc");
                let mod_enabled = m.is_some_and(|mc| mc.enabled);
                let ov_enabled = m
                    .and_then(|mc| mc.settings.get("overlay_enabled"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let ov_locked = m
                    .and_then(|mc| mc.settings.get("overlay_locked"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                (mod_enabled && ov_enabled, ov_locked)
            })
            .unwrap_or((false, false))
    }

    pub fn lyrics_overlay_work_area(&self) -> MonitorWorkArea {
        let anchor = self.lyrics_overlay_anchor.lock().ok().and_then(|a| *a);
        if let Some((ax, ay)) = anchor {
            if let Ok(w) = get_monitor_work_area_at_point(ax, ay) {
                return w;
            }
        }
        get_monitor_work_area(0).unwrap_or(MonitorWorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
            dpi: 96,
        })
    }

    pub fn desired_lyrics_overlay_logical_size(&self) -> (f64, f64) {
        let (font_size, max_lines, has_bg) = self
            .config
            .lock()
            .map(|c| {
                let s = c.modules.get("media-smtc").map(|m| &m.settings);
                let fs = s
                    .and_then(|v| v.get("overlay_font_size"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(24.0)
                    .clamp(16.0, 48.0);
                let ml = s
                    .and_then(|v| v.get("overlay_max_lines"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(2)
                    .clamp(1, 3);
                let bg = s
                    .and_then(|v| v.get("overlay_bg_style"))
                    .and_then(|v| v.as_str())
                    .is_some_and(|st| st != "none");
                (fs, ml, bg)
            })
            .unwrap_or((24.0, 2, false));

        // Toolbar (36px + 6px gap) + root padding (16px) + optional bg padding (20px) + safety (16px)
        let toolbar_and_chrome = 36.0 + 6.0 + 16.0 + if has_bg { 20.0 } else { 0.0 } + 16.0;
        let mut lines_h = font_size * 1.32;
        if max_lines >= 2 {
            lines_h += font_size * 0.72 * 1.28 + 4.0;
        }
        if max_lines >= 3 {
            lines_h += font_size * 0.56 * 1.28 + 4.0;
        }
        let logical_h = (toolbar_and_chrome + lines_h)
            .max(LYRICS_OVERLAY_DEFAULT_H)
            .ceil()
            .clamp(124.0, 320.0);
        (LYRICS_OVERLAY_DEFAULT_W, logical_h)
    }

    pub fn position_lyrics_overlay(&self) {
        let hwnd = self.lyrics_overlay_hwnd.lock().map(|h| *h).unwrap_or(0);
        if hwnd == 0 {
            return;
        }
        let work = self.lyrics_overlay_work_area();
        let rx = self.lyrics_overlay_ratio_x.lock().map(|v| *v).unwrap_or(0.5);
        let ry = self.lyrics_overlay_ratio_y.lock().map(|v| *v).unwrap_or(0.88);
        let (lw, lh) = self.desired_lyrics_overlay_logical_size();
        let (px, py, pw, ph) = compute_lyrics_overlay_physical_rect(work, rx, ry, lw, lh);
        let _ = set_window_physical_bounds_noactivate(hwnd, px, py, pw, ph);
        let _ = sync_island_webview_size(hwnd);
    }

    pub fn set_app_handle(&self, app: AppHandle) {
        let _ = self.app_handle.set(app);
    }

    fn payload_has_lyrics_content(payload: &serde_json::Value) -> bool {
        let has_session = payload
            .get("has_session")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !has_session {
            return false;
        }
        let hide_when_paused = payload
            .get("hide_lyrics_when_paused")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if hide_when_paused {
            let status = payload
                .get("playback_status")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if status != "playing" {
                return false;
            }
        }
        true
    }

    /// Apply lyrics-overlay click-through and show/hide state.
    /// Must be called on the Win32 main UI thread.
    fn apply_lyrics_overlay_visibility(&self, app: &AppHandle) {
        let (still_want, cur_locked) = self.lyrics_overlay_flags();
        if !still_want {
            return;
        }
        let cur_hide_game = self.fullscreen_hidden.load(Ordering::SeqCst);
        let cur_has_content = self.lyrics_overlay_has_content.load(Ordering::SeqCst);
        let cur_should_show = cur_has_content && !cur_hide_game;
        let hwnd = self.lyrics_overlay_hwnd.lock().map(|h| *h).unwrap_or(0);
        if hwnd != 0 {
            let _ = set_lyrics_click_through(hwnd, cur_locked || !cur_should_show);
            if cur_should_show {
                self.position_lyrics_overlay();
                let _ = show_lyrics_window_noactivate(hwnd);
            } else {
                let _ = hide_window_raw(hwnd);
            }
        } else if !cur_should_show {
            if let Some(win) = app.get_webview_window("lyrics-overlay") {
                let _ = win.hide();
            }
        }
    }

    /// Lazy on-demand lifecycle for the desktop lyrics overlay window.
    /// Never pre-created at startup; destroyed via `close()` when disabled.
    /// All Win32 subclassing and visibility/click-through mutations run on the main UI thread.
    pub fn sync_lyrics_overlay_window(self: &Arc<Self>, app: &AppHandle) {
        let (want_visible, _) = self.lyrics_overlay_flags();
        let hide_for_game = self.fullscreen_hidden.load(Ordering::SeqCst);

        if !want_visible {
            if let Some(win) = app.get_webview_window("lyrics-overlay") {
                let _ = win.close();
            }
            if let Ok(mut slot) = self.lyrics_overlay_hwnd.lock() {
                *slot = 0;
            }
            self.bus.unregister_channel("lyrics-overlay");
            self.lyrics_overlay_building.store(false, Ordering::SeqCst);
            return;
        }

        if app.get_webview_window("lyrics-overlay").is_some() {
            let state = self.clone();
            let app_ui = app.clone();
            let _ = app.run_on_main_thread(move || {
                state.apply_lyrics_overlay_visibility(&app_ui);
            });
            return;
        }

        if hide_for_game {
            return;
        }

        if self
            .lyrics_overlay_building
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }

        let state = self.clone();
        let app_clone = app.clone();
        tauri::async_runtime::spawn(async move {
            let work = state.lyrics_overlay_work_area();
            let rx = state.lyrics_overlay_ratio_x.lock().map(|v| *v).unwrap_or(0.5);
            let ry = state.lyrics_overlay_ratio_y.lock().map(|v| *v).unwrap_or(0.88);
            let (lw, lh) = state.desired_lyrics_overlay_logical_size();
            let (px, py, _, _) = compute_lyrics_overlay_physical_rect(work, rx, ry, lw, lh);
            let scale = work.scale();
            let lx = (px as f64) / scale;
            let ly = (py as f64) / scale;
            let res = WebviewWindowBuilder::new(
                &app_clone,
                "lyrics-overlay",
                WebviewUrl::App("src/lyrics/index.html".into()),
            )
            .title("")
            .position(lx, ly)
            .inner_size(lw, lh)
            .transparent(true)
            .decorations(false)
            .shadow(false)
            .resizable(false)
            .skip_taskbar(true)
            .always_on_top(true)
            .visible(false)
            .build();

            match res {
                Ok(win) => {
                    let state_ev = state.clone();
                    let app_ev = app_clone.clone();
                    win.on_window_event(move |ev| match ev {
                        WindowEvent::Destroyed => {
                            if let Ok(mut slot) = state_ev.lyrics_overlay_hwnd.lock() {
                                *slot = 0;
                            }
                            state_ev.bus.unregister_channel("lyrics-overlay");
                        }
                        WindowEvent::ScaleFactorChanged { .. } => {
                            if !state_ev.lyrics_overlay_drag_active.load(Ordering::SeqCst) {
                                let st = state_ev.clone();
                                let _ = app_ev.run_on_main_thread(move || {
                                    st.position_lyrics_overlay();
                                });
                            }
                        }
                        _ => {}
                    });
                    let state_ui = state.clone();
                    let win_ui = win.clone();
                    let ui_res = app_clone.run_on_main_thread(move || {
                        if let Some(hwnd) = hwnd_from_window(&win_ui) {
                            if let Ok(mut slot) = state_ui.lyrics_overlay_hwnd.lock() {
                                *slot = hwnd;
                            }
                            let (still_want, cur_locked) = state_ui.lyrics_overlay_flags();
                            let cur_has_content =
                                state_ui.lyrics_overlay_has_content.load(Ordering::SeqCst);
                            let cur_should_show = still_want
                                && cur_has_content
                                && !state_ui.fullscreen_hidden.load(Ordering::SeqCst);
                            let _ = configure_lyrics_window(hwnd, cur_locked || !cur_should_show);
                            state_ui.apply_capture_exclusion();
                            state_ui.position_lyrics_overlay();
                            if cur_should_show {
                                let _ = show_lyrics_window_noactivate(hwnd);
                            } else if !still_want {
                                let _ = win_ui.close();
                                if let Ok(mut slot) = state_ui.lyrics_overlay_hwnd.lock() {
                                    *slot = 0;
                                }
                                state_ui.bus.unregister_channel("lyrics-overlay");
                            } else {
                                let _ = hide_window_raw(hwnd);
                            }
                        }
                        state_ui
                            .lyrics_overlay_building
                            .store(false, Ordering::SeqCst);
                    });
                    if ui_res.is_err() {
                        state.lyrics_overlay_building.store(false, Ordering::SeqCst);
                    }
                }
                Err(err) => {
                    warn!("failed to create lyrics-overlay window: {err}");
                    state.lyrics_overlay_building.store(false, Ordering::SeqCst);
                }
            }
        });
    }

    pub fn begin_lyrics_overlay_drag(self: &Arc<Self>) {
        if self
            .lyrics_overlay_drag_active
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let hwnd = self.lyrics_overlay_hwnd.lock().map(|h| *h).unwrap_or(0);
        if hwnd == 0 {
            self.lyrics_overlay_drag_active.store(false, Ordering::SeqCst);
            return;
        }
        let Ok((start_x, start_y, w, h)) = get_window_physical_rect(hwnd) else {
            self.lyrics_overlay_drag_active.store(false, Ordering::SeqCst);
            return;
        };
        let Some((cx0, cy0)) = cursor_screen_physical() else {
            self.lyrics_overlay_drag_active.store(false, Ordering::SeqCst);
            return;
        };
        let state = self.clone();
        let (lw, lh) = self.desired_lyrics_overlay_logical_size();
        let grab_rx = ((cx0 - start_x) as f64 / (w.max(1) as f64)).clamp(0.0, 1.0);
        let grab_ry = ((cy0 - start_y) as f64 / (h.max(1) as f64)).clamp(0.0, 1.0);
        std::thread::Builder::new()
            .name("hanbao-lyrics-drag".to_string())
            .spawn(move || {
                let mut cur_w = w;
                let mut cur_h = h;
                while is_primary_mouse_down() {
                    if let Some((cx, cy)) = cursor_screen_physical() {
                        let mut size_changed = false;
                        if let Ok(mon) = get_monitor_work_area_at_point(cx, cy) {
                            let (_, _, target_w, target_h) =
                                compute_lyrics_overlay_physical_rect(mon, 0.5, 0.5, lw, lh);
                            if target_w != cur_w || target_h != cur_h {
                                cur_w = target_w;
                                cur_h = target_h;
                                size_changed = true;
                            }
                        }
                        let nx = cx - (grab_rx * cur_w as f64).round() as i32;
                        let ny = cy - (grab_ry * cur_h as f64).round() as i32;
                        let _ = set_window_physical_bounds_noactivate(hwnd, nx, ny, cur_w, cur_h);
                        if size_changed {
                            let _ = sync_island_webview_size(hwnd);
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(8));
                }
                if let Ok((fx, fy, fw, fh)) = get_window_physical_rect(hwnd) {
                    let center_x = fx + fw / 2;
                    let center_y = fy + fh / 2;
                    let work = get_monitor_work_area_at_point(center_x, center_y)
                        .unwrap_or(MonitorWorkArea {
                            left: 0,
                            top: 0,
                            right: 1920,
                            bottom: 1040,
                            dpi: 96,
                        });
                    let (_, _, target_w, target_h) =
                        compute_lyrics_overlay_physical_rect(work, 0.5, 0.5, lw, lh);
                    let margin = (24.0 * work.scale()).round() as i32;
                    let avail_w = (work.width() - target_w).max(1) as f64;
                    let avail_h = (work.height() - target_h - margin).max(1) as f64;
                    let rx = ((fx - work.left) as f64 / avail_w).clamp(0.0, 1.0);
                    let ry = ((fy - work.top) as f64 / avail_h).clamp(0.0, 1.0);
                    if let Ok(mut slot) = state.lyrics_overlay_anchor.lock() {
                        *slot = Some((center_x, center_y));
                    }
                    if let Ok(mut slot) = state.lyrics_overlay_ratio_x.lock() {
                        *slot = rx;
                    }
                    if let Ok(mut slot) = state.lyrics_overlay_ratio_y.lock() {
                        *slot = ry;
                    }
                    state.persist_runtime();
                    if let Some(app) = state.app_handle.get() {
                        let st = state.clone();
                        let _ = app.run_on_main_thread(move || {
                            st.position_lyrics_overlay();
                        });
                    } else {
                        state.position_lyrics_overlay();
                    }
                }
                state.lyrics_overlay_drag_active.store(false, Ordering::SeqCst);
            })
            .ok();
    }

    pub fn reset_lyrics_overlay_position(&self) {
        if let Ok(mut slot) = self.lyrics_overlay_anchor.lock() {
            *slot = None;
        }
        if let Ok(mut slot) = self.lyrics_overlay_ratio_x.lock() {
            *slot = 0.5;
        }
        if let Ok(mut slot) = self.lyrics_overlay_ratio_y.lock() {
            *slot = 0.88;
        }
        self.position_lyrics_overlay();
        self.persist_runtime();
    }

    pub fn set_media_smtc_settings_patch(self: &Arc<Self>, app: &AppHandle, patch: serde_json::Value) {
        let mut next_settings = serde_json::json!({});
        let snapshot_cfg = if let Ok(mut cfg) = self.config.lock() {
            let entry = cfg.modules.entry("media-smtc".to_string()).or_insert_with(|| {
                hanbao_core::ModuleConfig {
                    enabled: false,
                    settings: serde_json::json!({}),
                }
            });
            if !entry.settings.is_object() {
                entry.settings = serde_json::json!({});
            }
            if let (Some(dst), Some(src)) = (entry.settings.as_object_mut(), patch.as_object()) {
                for (k, v) in src {
                    dst.insert(k.clone(), v.clone());
                }
            }
            next_settings = entry.settings.clone();
            Some(cfg.clone())
        } else {
            None
        };
        if let Ok(mut reg) = self.registry.lock() {
            let _ = reg.update_settings("media-smtc", next_settings.clone());
        }
        self.media_smtc_mod.apply_settings(&next_settings);
        self.persist_config();
        self.sync_lyrics_overlay_window(app);
        self.sync_tray_checks();
        if let Some(cfg) = snapshot_cfg {
            self.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
        }
    }

    pub fn sync_from_event(self: &Arc<Self>, event: &AppEvent) {
        match event {
            AppEvent::PetMoodChanged { mood, .. } => {
                if let Ok(mut m) = self.mood.lock() {
                    *m = mood.clone();
                }
            }
            AppEvent::ModuleDataUpdated { module_id, payload } if module_id == "media-smtc" => {
                let has_content = Self::payload_has_lyrics_content(payload);
                let prev = self
                    .lyrics_overlay_has_content
                    .swap(has_content, Ordering::SeqCst);
                if prev != has_content {
                    if let Some(app) = self.app_handle.get() {
                        let app_ui = app.clone();
                        let state_ui = self.clone();
                        let _ = app.run_on_main_thread(move || {
                            let (want_enabled, _) = state_ui.lyrics_overlay_flags();
                            if !want_enabled {
                                return;
                            }
                            if app_ui.get_webview_window("lyrics-overlay").is_some() {
                                state_ui.apply_lyrics_overlay_visibility(&app_ui);
                            } else {
                                state_ui.sync_lyrics_overlay_window(&app_ui);
                            }
                        });
                    }
                }
            }
            _ => {}
        }
    }

    pub fn set_update_status(&self, next: UpdateStatusDto) {
        if let Ok(mut slot) = self.update_status.lock() {
            *slot = next.clone();
        }
        self.bus.broadcast(AppEvent::UpdateStatusChanged(next));
    }

    pub fn snapshot(&self) -> AppSnapshot {
        let config = self.config.lock().map(|c| c.clone()).unwrap_or_default();
        let mood = self
            .mood
            .lock()
            .map(|m| m.clone())
            .unwrap_or_else(|_| "idle".to_string());
        let form = self.form.lock().map(|f| *f).unwrap_or(PetForm::Full);
        let docked = self.docked.lock().map(|b| *b).unwrap_or(false);
        let dock_edge = self
            .dock_edge
            .lock()
            .map(|e| *e)
            .unwrap_or(DockEdge::Top);
        let dock_ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
        let island_open = self.island_open.lock().map(|b| *b).unwrap_or(false);
        let pet_visible = self.pet_visible.lock().map(|b| *b).unwrap_or(true);
        let onboarding_progress = self
            .onboarding_progress
            .lock()
            .map(|p| p.clone())
            .unwrap_or_default();

        let (modules, module_data) = match self.registry.lock() {
            Ok(reg) => (reg.statuses(), reg.snapshot_data()),
            Err(_) => (Vec::new(), HashMap::new()),
        };

        AppSnapshot {
            seq: self.bus.seq.load(Ordering::SeqCst),
            config,
            mood,
            form,
            docked,
            dock_edge,
            dock_ratio,
            island_open,
            pet_visible,
            modules,
            module_data,
            onboarding_progress,
            auto_avoiding: self.auto_avoiding.load(Ordering::SeqCst),
            pet_sleep_dnd: self.pet_sleep_dnd.load(Ordering::SeqCst),
            last_island_page: self
                .last_island_page
                .lock()
                .ok()
                .and_then(|p| p.clone()),
            caps_lock_on: self.caps_lock_on.load(Ordering::SeqCst),
            update: self
                .update_status
                .lock()
                .map(|u| u.clone())
                .unwrap_or_default(),
        }
    }

    pub fn persist_config(&self) {
        if let Ok(cfg) = self.config.lock() {
            if let Err(err) = self.storage.save_config(&cfg) {
                warn!("failed to save config.json: {}", err);
            }
        }
    }

    pub fn persist_runtime(&self) {
        if let Ok(mut rt) = self.runtime.lock() {
            rt.docked = self.docked.lock().map(|b| *b).unwrap_or(false);
            rt.dock_edge = self
                .dock_edge
                .lock()
                .map(|e| *e)
                .unwrap_or(DockEdge::Top);
            rt.dock_ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
            rt.dock_monitor_anchor = self.dock_monitor_anchor.lock().ok().and_then(|a| *a);
            rt.pet_visible = self.pet_visible.lock().map(|b| *b).unwrap_or(true);
            rt.last_island_page = self
                .last_island_page
                .lock()
                .ok()
                .and_then(|p| p.clone());
            rt.lyrics_overlay_anchor = self.lyrics_overlay_anchor.lock().ok().and_then(|a| *a);
            rt.lyrics_overlay_ratio_x = self
                .lyrics_overlay_ratio_x
                .lock()
                .map(|v| *v)
                .unwrap_or(0.5);
            rt.lyrics_overlay_ratio_y = self
                .lyrics_overlay_ratio_y
                .lock()
                .map(|v| *v)
                .unwrap_or(0.88);
            if let Err(err) = self.storage.save_state(&rt) {
                warn!("failed to save state.json: {}", err);
            }
        }
    }

    /// Clear any HRGN on the pet HWND and sync its physical size to `pet_window_logical_size()`.
    pub fn sync_pet_window_geometry(&self) {
        let hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
        if hwnd == 0 {
            return;
        }
        let _ = clear_pet_region(hwnd);
        self.apply_orbit_hit_test_config(hwnd);
        let size = self.pet_window_logical_size();
        let _ = set_pet_logical_size_noactivate(hwnd, size);
    }

    /// Resize the pet window (e.g. toggling orbit mode or changing burger size) while keeping its center fixed.
    pub fn sync_pet_window_geometry_preserve_center(&self) {
        let hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
        if hwnd == 0 {
            return;
        }
        let _ = clear_pet_region(hwnd);
        self.apply_orbit_hit_test_config(hwnd);
        let win_size = self.pet_window_logical_size();
        let burger_size = self.pet_logical_size();
        if let Ok((old_x, old_y, old_w, old_h)) = get_window_physical_rect(hwnd) {
            let cx = old_x + old_w / 2;
            let cy = old_y + old_h / 2;
            let work = get_monitor_work_area_at_point(cx, cy)
                .unwrap_or_else(|_| self.current_work_area());
            let scale = work.scale();
            let new_phys = ((win_size as f64) * scale).round() as i32;
            let cand_px = cx - new_phys / 2;
            let cand_py = cy - new_phys / 2;
            if let Ok((nx_phys, ny_phys, actual_work)) =
                move_pet_window_physical_noactivate(hwnd, cand_px, cand_py, win_size, burger_size)
            {
                let s = actual_work.scale();
                let lx = (nx_phys as f64) / s;
                let ly = (ny_phys as f64) / s;
                if let Ok(mut cfg) = self.config.lock() {
                    cfg.pet.x = lx;
                    cfg.pet.y = ly;
                }
                if let Ok(mut rt) = self.runtime.lock() {
                    rt.last_x = lx;
                    rt.last_y = ly;
                }
                self.persist_config();
                self.persist_runtime();
            }
        } else {
            let _ = set_pet_logical_size_noactivate(hwnd, win_size);
        }
    }

    fn current_work_area(&self) -> hanbao_platform::MonitorWorkArea {
        let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
        let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
        if pet_hwnd != 0 {
            if let Ok(w) = get_monitor_work_area_at_window_center(pet_hwnd) {
                return w;
            }
        }
        if let Some((px, py)) = cursor_screen_physical() {
            if let Ok(w) = get_monitor_work_area_at_point(px, py) {
                return w;
            }
        }
        get_monitor_work_area(if island_hwnd != 0 { island_hwnd } else { pet_hwnd }).unwrap_or(
            hanbao_platform::MonitorWorkArea {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
                dpi: 96,
            },
        )
    }

    fn set_dock_monitor(&self, work: MonitorWorkArea) {
        let cx = work.left + work.width() / 2;
        let cy = work.top + work.height() / 2;
        if let Ok(mut guard) = self.dock_monitor_anchor.lock() {
            *guard = Some((cx, cy));
        }
    }

    pub fn docked_work_area(&self) -> MonitorWorkArea {
        if let Ok(guard) = self.dock_monitor_anchor.lock() {
            if let Some((ax, ay)) = *guard {
                if let Ok(w) = get_monitor_work_area_at_point(ax, ay) {
                    return w;
                }
            }
        }
        let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
        if island_hwnd != 0 {
            if let Ok(w) = get_monitor_work_area_at_window_center(island_hwnd) {
                return w;
            }
        }
        self.current_work_area()
    }

    pub fn apply_capture_exclusion(&self) {
        let exclude = self
            .config
            .lock()
            .map(|c| c.general.hide_from_capture)
            .unwrap_or(false);
        let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
        if pet_hwnd != 0 {
            let _ = set_window_exclude_from_capture(pet_hwnd, exclude);
        }
        let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
        if island_hwnd != 0 {
            let _ = set_window_exclude_from_capture(island_hwnd, exclude);
        }
        let pet_menu_hwnd = self.pet_menu_hwnd.lock().map(|h| *h).unwrap_or(0);
        if pet_menu_hwnd != 0 {
            let _ = set_window_exclude_from_capture(pet_menu_hwnd, exclude);
        }
        let tb_hwnd = self.taskbar_battery_hwnd.lock().map(|h| *h).unwrap_or(0);
        if tb_hwnd != 0 {
            let _ = set_window_exclude_from_capture(tb_hwnd, exclude);
        }
        let ov_hwnd = self.lyrics_overlay_hwnd.lock().map(|h| *h).unwrap_or(0);
        if ov_hwnd != 0 {
            let _ = set_window_exclude_from_capture(ov_hwnd, exclude);
        }
    }

    pub fn tick_oled_shift(&self, elapsed_secs: u64) {
        let enabled = self
            .config
            .lock()
            .map(|c| c.general.oled_pixel_shift)
            .unwrap_or(false);
        let docked = self.docked.lock().map(|b| *b).unwrap_or(false);
        let coexist = self.is_coexistence_mode();
        let is_open = self.island_open.lock().map(|b| *b).unwrap_or(false);
        let dragging = self.drag_active.load(Ordering::SeqCst);

        if !enabled {
            let changed = if let Ok(mut guard) = self.oled_shift_px.lock() {
                if *guard != (0, 0) {
                    *guard = (0, 0);
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if changed && (docked || coexist) && !is_open && !dragging {
                let _ = self.position_island_for_state(false);
            }
            return;
        }

        if !(docked || coexist) || is_open || dragging {
            return;
        }

        let edge = self.dock_edge.lock().map(|e| *e).unwrap_or(DockEdge::Top);
        let target = compute_oled_shift(true, edge, elapsed_secs);
        let changed = if let Ok(mut guard) = self.oled_shift_px.lock() {
            let cur = *guard;
            let next = (
                cur.0 + (target.0 - cur.0).clamp(-1, 1),
                cur.1 + (target.1 - cur.1).clamp(-1, 1),
            );
            if next != cur {
                *guard = next;
                true
            } else {
                false
            }
        } else {
            false
        };
        if changed {
            let _ = self.position_island_for_state(false);
        }
    }

    pub fn evaluate_auto_avoid(&self) {
        let (
            auto_avoid,
            avoid_browsers,
            avoid_fullscreen,
            avoid_apps,
            fullscreen_game_guard,
        ) = self
            .config
            .lock()
            .map(|c| {
                (
                    c.general.auto_avoid,
                    c.general.avoid_browsers,
                    c.general.avoid_fullscreen,
                    c.general.avoid_apps.clone(),
                    c.general.fullscreen_game_guard,
                )
            })
            .unwrap_or((false, true, true, Vec::new(), true));

        let docked = self.docked.lock().map(|b| *b).unwrap_or(false);
        let coexist = self.is_coexistence_mode();
        let pet_anchored = self.island_anchored_to_pet.load(Ordering::SeqCst);
        let island_active = (docked || coexist) && !pet_anchored;
        let pet_visible = self.pet_visible.lock().map(|b| *b).unwrap_or(true);
        let pet_should_be_shown = pet_visible && (!docked || coexist);
        let dragging = self.drag_active.load(Ordering::SeqCst);

        let mut should_avoid = false;
        let mut should_hide_for_game = false;
        let mut should_hide_pet = false;

        if (island_active || pet_should_be_shown) && (auto_avoid || fullscreen_game_guard) {
            if let Some(info) = get_foreground_window_info() {
                if island_active {
                    let work = self.docked_work_area();
                    let edge = self.dock_edge.lock().map(|e| *e).unwrap_or(DockEdge::Top);
                    let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
                    let (hw, vh) = self.capsule_vis_dims();
                    let (px, py, pw, ph) = compute_docked_island_physical_rect_with_capsule(
                        work, edge, ratio, false, hw, vh,
                    );
                    let island_rect = (px, py, px + pw, py + ph);
                    let island_monitor = monitor_rect_at_point(
                        work.left + work.width() / 2,
                        work.top + work.height() / 2,
                    );
                    let same_monitor = island_monitor.is_none_or(|m| m == info.monitor_rect);

                    should_hide_for_game =
                        fullscreen_game_guard && info.is_fullscreen_game && same_monitor;

                    if auto_avoid && !should_hide_for_game {
                        let overlaps = rects_overlap(info.rect, island_rect, 4);
                        should_avoid = (avoid_fullscreen && info.is_fullscreen && same_monitor)
                            || (overlaps && avoid_browsers && is_browser_process(&info.process_name))
                            || (overlaps
                                && avoid_apps.iter().any(|a| {
                                    a.process_name.eq_ignore_ascii_case(&info.process_name)
                                        || match (
                                            a.package_family_name.as_deref(),
                                            info.package_family_name.as_deref(),
                                        ) {
                                            (Some(ap), Some(ip)) if !ap.is_empty() => {
                                                ap.eq_ignore_ascii_case(ip)
                                            }
                                            _ => false,
                                        }
                                }));
                    }
                }

                if pet_should_be_shown && !dragging {
                    let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
                    if pet_hwnd != 0 {
                        if let Ok((pl, pt, pw, ph)) = get_window_physical_rect(pet_hwnd) {
                            let pet_rect = (pl, pt, pl + pw, pt + ph);
                            let pet_monitor = monitor_rect_at_point(pl + pw / 2, pt + ph / 2);
                            let pet_same_monitor =
                                pet_monitor.is_none_or(|m| m == info.monitor_rect);
                            let pet_overlaps = rects_overlap(info.rect, pet_rect, 4);
                            let pet_game_hide =
                                fullscreen_game_guard && info.is_fullscreen_game && pet_same_monitor;
                            let pet_avoid_hide = auto_avoid
                                && ((avoid_fullscreen && info.is_fullscreen && pet_same_monitor)
                                    || (pet_overlaps
                                        && avoid_browsers
                                        && is_browser_process(&info.process_name))
                                    || (pet_overlaps
                                        && avoid_apps.iter().any(|a| {
                                            a.process_name.eq_ignore_ascii_case(&info.process_name)
                                                || match (
                                                    a.package_family_name.as_deref(),
                                                    info.package_family_name.as_deref(),
                                                ) {
                                                    (Some(ap), Some(ip)) if !ap.is_empty() => {
                                                        ap.eq_ignore_ascii_case(ip)
                                                    }
                                                    _ => false,
                                                }
                                        })));
                            should_hide_pet = pet_game_hide || pet_avoid_hide;
                        }
                    }
                }
            }
        }

        let prev_hidden = self
            .fullscreen_hidden
            .swap(should_hide_for_game, Ordering::SeqCst);
        if prev_hidden != should_hide_for_game {
            let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
            if should_hide_for_game {
                let was_open = self
                    .island_open
                    .lock()
                    .map(|mut o| {
                        let prev = *o;
                        *o = false;
                        prev
                    })
                    .unwrap_or(false);
                if island_hwnd != 0 {
                    let _ = set_island_input_focus(island_hwnd, false);
                    let _ = set_island_click_through(island_hwnd, true);
                    let _ = hide_window_raw(island_hwnd);
                }
                let ov_hwnd = self.lyrics_overlay_hwnd.lock().map(|h| *h).unwrap_or(0);
                if ov_hwnd != 0 {
                    let _ = hide_window_raw(ov_hwnd);
                }
                if was_open {
                    let work = self.docked_work_area();
                    let edge = self.dock_edge.lock().map(|e| *e).unwrap_or(DockEdge::Top);
                    let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
                    let (hw, vh) = self.capsule_vis_dims();
                    let hh = self.capsule_horiz_h_val();
                    let (cap_x, cap_y) =
                        compute_capsule_in_open_offset_with_capsule_h(work, edge, ratio, hw, vh, hh);
                    self.bus.broadcast(AppEvent::DockStateChanged {
                        docked: true,
                        edge,
                        ratio,
                        open: false,
                        capsule_x: Some(cap_x),
                        capsule_y: Some(cap_y),
                        pet_anchored: false,
                        focus_module_id: None,
                    });
                    self.bus
                        .broadcast(AppEvent::IslandVisibilityChanged { open: false });
                }
            } else if island_active && !self.drag_active.load(Ordering::SeqCst) {
                self.position_island_for_state(false);
                if island_hwnd != 0 {
                    let _ = show_island_window_noactivate(island_hwnd);
                }
            }
            if !should_hide_for_game {
                let (want_ov, cur_locked) = self.lyrics_overlay_flags();
                let has_content = self.lyrics_overlay_has_content.load(Ordering::SeqCst);
                let ov_hwnd = self.lyrics_overlay_hwnd.lock().map(|h| *h).unwrap_or(0);
                if want_ov && ov_hwnd != 0 {
                    if let Some(app) = self.app_handle.get() {
                        let app_ui = app.clone();
                        let _ = app.run_on_main_thread(move || {
                            app_ui
                                .state::<Arc<AppState>>()
                                .apply_lyrics_overlay_visibility(&app_ui);
                        });
                    } else if has_content {
                        let _ = set_lyrics_click_through(ov_hwnd, cur_locked);
                        self.position_lyrics_overlay();
                        let _ = show_lyrics_window_noactivate(ov_hwnd);
                    }
                }
            }
            self.sync_mouse_passthrough();
        }

        if self.auto_avoiding.swap(should_avoid, Ordering::SeqCst) != should_avoid {
            self.bus.broadcast(AppEvent::AutoAvoidStateChanged {
                avoiding: should_avoid,
            });
            self.sync_mouse_passthrough();
        }

        let prev_pet_hidden = self.pet_auto_hidden.swap(should_hide_pet, Ordering::SeqCst);
        if prev_pet_hidden != should_hide_pet {
            let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
            if should_hide_pet {
                if pet_hwnd != 0 {
                    let _ = set_pet_click_through(pet_hwnd, true);
                    let _ = hide_window_raw(pet_hwnd);
                }
                if self.pet_menu_open.swap(false, Ordering::SeqCst) {
                    let menu_hwnd = self.pet_menu_hwnd.lock().map(|h| *h).unwrap_or(0);
                    if menu_hwnd != 0 {
                        let _ = hide_window_raw(menu_hwnd);
                    }
                }
                if self.island_anchored_to_pet.swap(false, Ordering::SeqCst) {
                    let was_open = self
                        .island_open
                        .lock()
                        .map(|mut o| {
                            let prev = *o;
                            *o = false;
                            prev
                        })
                        .unwrap_or(false);
                    let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
                    if island_hwnd != 0 {
                        let _ = set_island_input_focus(island_hwnd, false);
                        let _ = hide_window_raw(island_hwnd);
                    }
                    if was_open {
                        self.bus.broadcast(AppEvent::DockStateChanged {
                            docked,
                            edge: self.dock_edge.lock().map(|e| *e).unwrap_or(DockEdge::Top),
                            ratio: self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5),
                            open: false,
                            capsule_x: None,
                            capsule_y: None,
                            pet_anchored: false,
                            focus_module_id: None,
                        });
                        self.bus
                            .broadcast(AppEvent::IslandVisibilityChanged { open: false });
                    }
                }
            } else if pet_should_be_shown && !dragging && pet_hwnd != 0 {
                let _ = set_pet_click_through(pet_hwnd, false);
                let _ = show_pet_window_noactivate(pet_hwnd);
                let _ = set_pet_topmost_noactivate(pet_hwnd);
            }
        }
    }

    pub fn sync_mouse_passthrough(&self) {
        let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
        if island_hwnd == 0 {
            self.passthrough_active.store(false, Ordering::SeqCst);
            return;
        }
        let (enabled, key_name, minimal_capsule, minimal_hover_wide) = self
            .config
            .lock()
            .map(|c| {
                (
                    c.general.mouse_passthrough_enabled,
                    c.general.mouse_passthrough_key.clone(),
                    c.general.minimal_capsule,
                    c.general.minimal_hover_wide,
                )
            })
            .unwrap_or((false, "Alt".to_string(), false, false));
        let docked = self.docked.lock().map(|b| *b).unwrap_or(false);
        let coexist = self.is_coexistence_mode();
        let pet_anchored = self.island_anchored_to_pet.load(Ordering::SeqCst);
        let hidden = self.fullscreen_hidden.load(Ordering::SeqCst);
        let dragging = self.drag_active.load(Ordering::SeqCst);
        let open = self.island_open.lock().map(|b| *b).unwrap_or(false);
        let auto_avoiding = self.auto_avoiding.load(Ordering::SeqCst);
        let minimal_visual = !open && !pet_anchored && (minimal_capsule || auto_avoiding);

        let key_passthrough = enabled && is_vk_down(passthrough_key_vk(&key_name));
        let minimal_outside_passthrough = if minimal_visual {
            let edge = self
                .dock_edge
                .lock()
                .map(|e| *e)
                .unwrap_or(DockEdge::Top);
            match (
                cursor_screen_physical(),
                get_window_physical_rect(island_hwnd),
            ) {
                (Some((px, py)), Ok((rx, ry, rw, rh))) => {
                    let scale = (window_dpi(island_hwnd) as f64) / 96.0;
                    !is_point_in_minimal_island_bar_ex(
                        edge,
                        rx,
                        ry,
                        rw,
                        rh,
                        scale,
                        px,
                        py,
                        minimal_hover_wide,
                    )
                }
                _ => false,
            }
        } else {
            false
        };

        let prev_active = self.passthrough_active.load(Ordering::SeqCst);
        let next_active = if !(docked || coexist || pet_anchored) || hidden || dragging {
            false
        } else if is_any_mouse_button_down() {
            prev_active
        } else {
            key_passthrough || minimal_outside_passthrough
        };

        if next_active != prev_active {
            self.passthrough_active.store(next_active, Ordering::SeqCst);
            let _ = set_island_click_through(island_hwnd, next_active);
        }
    }

    pub fn sync_follow_mouse_display(&self, px: i32, py: i32) {
        let enabled = self
            .config
            .lock()
            .map(|c| c.general.follow_mouse_display)
            .unwrap_or(false);
        if !enabled {
            if let Ok(mut pending) = self.follow_mouse_pending.lock() {
                *pending = None;
            }
            return;
        }
        let docked = self.docked.lock().map(|b| *b).unwrap_or(false);
        let coexist = self.is_coexistence_mode();
        let open = self.island_open.lock().map(|b| *b).unwrap_or(false);
        let dragging = self.drag_active.load(Ordering::SeqCst);
        let hidden = self.fullscreen_hidden.load(Ordering::SeqCst);
        let pet_anchored = self.island_anchored_to_pet.load(Ordering::SeqCst);
        if !(docked || coexist) || open || dragging || hidden || pet_anchored {
            if let Ok(mut pending) = self.follow_mouse_pending.lock() {
                *pending = None;
            }
            return;
        }
        let Ok(target_work) = get_monitor_work_area_at_point(px, py) else {
            return;
        };
        let target_key = (
            target_work.left,
            target_work.top,
            target_work.right,
            target_work.bottom,
        );
        let current_work = self.docked_work_area();
        let current_key = (
            current_work.left,
            current_work.top,
            current_work.right,
            current_work.bottom,
        );
        if target_key == current_key {
            if let Ok(mut pending) = self.follow_mouse_pending.lock() {
                *pending = None;
            }
            return;
        }
        let should_switch = if let Ok(mut pending) = self.follow_mouse_pending.lock() {
            match *pending {
                Some((k, since)) if k == target_key => {
                    if since.elapsed() >= std::time::Duration::from_millis(350) {
                        *pending = None;
                        true
                    } else {
                        false
                    }
                }
                _ => {
                    *pending = Some((target_key, std::time::Instant::now()));
                    false
                }
            }
        } else {
            false
        };
        if should_switch {
            self.set_dock_monitor(target_work);
            let _ = self.position_island_for_state(false);
            self.persist_runtime();
        }
    }

    pub fn position_island_for_state(&self, open: bool) -> MonitorWorkArea {
        let work = self.docked_work_area();
        let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
        if island_hwnd == 0 {
            return work;
        }
        let edge = self
            .dock_edge
            .lock()
            .map(|e| *e)
            .unwrap_or(DockEdge::Top);
        let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
        let (hw, vh) = self.capsule_vis_dims();
        let hh = self.capsule_horiz_h_val();
        let (mut px, mut py, pw, ph) =
            compute_docked_island_physical_rect_with_capsule_h(work, edge, ratio, open, hw, vh, hh);
        if !open {
            let (sx, sy) = self.oled_shift_px.lock().map(|s| *s).unwrap_or((0, 0));
            px = (px + sx).clamp(work.left, (work.right - pw).max(work.left));
            py = (py + sy).clamp(work.top, (work.bottom - ph).max(work.top));
        }
        let _ = set_window_physical_bounds_noactivate(island_hwnd, px, py, pw, ph);
        let _ = sync_island_webview_size(island_hwnd);
        work
    }

    /// Build the hidden island window once (safe in `.setup()` or async task).
    pub fn build_island_window_sync(self: &Arc<Self>, app: &AppHandle) -> Option<WebviewWindow> {
        if let Some(win) = app.get_webview_window("island") {
            return Some(win);
        }
        let work = self.docked_work_area();
        let edge = self
            .dock_edge
            .lock()
            .map(|e| *e)
            .unwrap_or(DockEdge::Top);
        let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
        let (ix, iy, iw, ih) = compute_docked_island_rect(work, edge, ratio, false);

        match WebviewWindowBuilder::new(
            app,
            "island",
            WebviewUrl::App("src/island/index.html".into()),
        )
        .title("")
        .position(ix, iy)
        .inner_size(iw, ih)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .build()
        {
            Ok(win) => {
                let state_cfg = self.clone();
                let win_cfg = win.clone();
                let _ = app.run_on_main_thread(move || {
                    if let Some(hwnd) = hwnd_from_window(&win_cfg) {
                        if let Ok(mut slot) = state_cfg.island_hwnd.lock() {
                            *slot = hwnd;
                        }
                        let _ = configure_island_window(hwnd);
                        state_cfg.apply_capture_exclusion();
                        let _ = state_cfg.position_island_for_state(false);
                    }
                });
                let state_ev = self.clone();
                let app_ev = app.clone();
                let win_ev = win.clone();
                win.on_window_event(move |event| match event {
                    WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        let _ = win_ev.hide();
                    }
                    WindowEvent::DragDrop(DragDropEvent::Enter { .. })
                    | WindowEvent::DragDrop(DragDropEvent::Over { .. }) => {
                        state_ev.expand_island(&app_ev);
                    }
                    WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                        let strs: Vec<String> = paths
                            .iter()
                            .filter_map(|p| p.to_str().map(|s| s.to_string()))
                            .collect();
                        if !strs.is_empty() {
                            let _ = state_ev
                                .clipboard_mod
                                .add_shelf_paths(&state_ev.module_ctx, strs);
                            state_ev.expand_island(&app_ev);
                        }
                    }
                    _ => {}
                });
                Some(win)
            }
            Err(err) => {
                warn!("failed to create island window: {}", err);
                None
            }
        }
    }

    /// Build the hidden `taskbar-battery` window once in `.setup()`.
    pub fn build_taskbar_battery_window_sync(
        self: &Arc<Self>,
        app: &AppHandle,
    ) -> Option<WebviewWindow> {
        if let Some(win) = app.get_webview_window("taskbar-battery") {
            return Some(win);
        }
        match WebviewWindowBuilder::new(
            app,
            "taskbar-battery",
            WebviewUrl::App("src/taskbar-battery/index.html".into()),
        )
        .title("")
        .inner_size(116.0, 32.0)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .build()
        {
            Ok(win) => {
                if let Some(hwnd) = hwnd_from_window(&win) {
                    if let Ok(mut slot) = self.taskbar_battery_hwnd.lock() {
                        *slot = hwnd;
                    }
                    let _ = configure_taskbar_widget_window(hwnd);
                    let _ = clear_pet_region(hwnd);
                    self.apply_capture_exclusion();
                    self.sync_taskbar_battery_window();
                }
                let win_ev = win.clone();
                win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = win_ev.hide();
                    }
                });
                Some(win)
            }
            Err(err) => {
                warn!("failed to create taskbar-battery window: {}", err);
                None
            }
        }
    }

    pub fn sync_taskbar_battery_window(&self) {
        let hwnd = self.taskbar_battery_hwnd.lock().map(|h| *h).unwrap_or(0);
        if hwnd == 0 || self.quitting.load(Ordering::SeqCst) {
            return;
        }
        let (mod_enabled, location) = self
            .config
            .lock()
            .map(|c| {
                let en = c
                    .modules
                    .get("wireless-battery")
                    .map(|m| m.enabled)
                    .unwrap_or(false);
                (en, c.battery_widget.location)
            })
            .unwrap_or((false, BatteryResidentLocation::Both));

        let show_in_taskbar = mod_enabled
            && matches!(
                location,
                BatteryResidentLocation::Taskbar | BatteryResidentLocation::Both
            );
        if !show_in_taskbar {
            let _ = hide_window_raw(hwnd);
            return;
        }

        let (w, h) = self
            .taskbar_battery_size
            .lock()
            .map(|s| *s)
            .unwrap_or((116.0, 32.0));
        if let Ok(Some(is_light)) = position_taskbar_widget_left_of_chevron(hwnd, w, h) {
            let prev = self.taskbar_is_light.swap(is_light, Ordering::Relaxed);
            if prev != is_light {
                self.bus.send_to(
                    "taskbar-battery",
                    AppEvent::TaskbarThemeChanged { dark: !is_light },
                );
            }
        }
    }

    /// Build the hidden `pet-menu` window once in `.setup()` (never synchronously inside commands).
    pub fn build_pet_menu_window_sync(self: &Arc<Self>, app: &AppHandle) -> Option<WebviewWindow> {
        if let Some(win) = app.get_webview_window("pet-menu") {
            return Some(win);
        }
        match WebviewWindowBuilder::new(
            app,
            "pet-menu",
            WebviewUrl::App("src/pet-menu/index.html".into()),
        )
        .title("")
        .inner_size(360.0, 360.0)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .build()
        {
            Ok(win) => {
                if let Some(hwnd) = hwnd_from_window(&win) {
                    if let Ok(mut slot) = self.pet_menu_hwnd.lock() {
                        *slot = hwnd;
                    }
                    let _ = configure_pet_window(hwnd);
                    let _ = clear_pet_region(hwnd);
                    self.apply_capture_exclusion();
                }
                let win_ev = win.clone();
                let state_ev = self.clone();
                win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        state_ev.pet_menu_open.store(false, Ordering::SeqCst);
                        let _ = win_ev.hide();
                    }
                });
                Some(win)
            }
            Err(err) => {
                warn!("failed to create pet-menu window: {}", err);
                None
            }
        }
    }

    pub fn open_pet_menu(self: &Arc<Self>, app: &AppHandle, mode: &str) {
        self.touch_user_activity();
        if self.drag_active.load(Ordering::SeqCst) {
            return;
        }
        self.hover_hide_pet_island(app, true);

        let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
        let menu_hwnd = self.pet_menu_hwnd.lock().map(|h| *h).unwrap_or(0);
        if pet_hwnd == 0 || menu_hwnd == 0 {
            return;
        }

        let work = get_monitor_work_area_at_window_center(pet_hwnd)
            .unwrap_or_else(|_| self.current_work_area());
        let scale = work.scale();
        let (pl, pt, pw, ph) = get_window_physical_rect(pet_hwnd).unwrap_or((
            work.left + 120,
            work.top + 120,
            220,
            220,
        ));
        let pr = pl + pw;
        let pcx = pl + pw / 2;
        let pcy = pt + ph / 2;

        let margin = (10.0 * scale).round() as i32;
        let (mw, mh, mx, my, sector_dir) = if mode == "context" || mode == "game" {
            let (lw, lh) = if mode == "game" {
                (360.0, 580.0)
            } else if app
                .try_state::<crate::extension::ProCapabilities>()
                .map(|c| c.has_pet_game)
                .unwrap_or(false)
            {
                (276.0, 440.0)
            } else {
                let lh = if self.is_orbit_mode() { 372.0 } else { 342.0 };
                (228.0, lh)
            };
            let mw = (lw * scale).round() as i32;
            let mh = (lh * scale).round() as i32;
            let gap = (8.0 * scale).round() as i32;
            let right_fits = pr + gap + mw <= work.right - margin;
            let mx = if right_fits {
                pr + gap
            } else {
                (pl - gap - mw).max(work.left + margin)
            };
            let my = (pcy - mh / 2).clamp(work.top + margin, (work.bottom - mh - margin).max(work.top + margin));
            let dir = if right_fits { "right" } else { "left" };
            (mw, mh, mx, my, dir.to_string())
        } else {
            let lw = 360.0;
            let lh = 360.0;
            let mw = (lw * scale).round() as i32;
            let mh = (lh * scale).round() as i32;
            let mx = (pcx - mw / 2).clamp(work.left + margin, (work.right - mw - margin).max(work.left + margin));
            let my = (pcy - mh / 2).clamp(work.top + margin, (work.bottom - mh - margin).max(work.top + margin));

            let near_left = pcx - work.left < mw / 2;
            let near_right = work.right - pcx < mw / 2;
            let near_top = pcy - work.top < mh / 2;
            let near_bottom = work.bottom - pcy < mh / 2;
            let sector = match (near_top, near_bottom, near_left, near_right) {
                (true, false, true, false) => "bottom-right",
                (true, false, false, true) => "bottom-left",
                (false, true, true, false) => "top-right",
                (false, true, false, true) => "top-left",
                (true, false, false, false) => "bottom",
                (false, true, false, false) => "top",
                (false, false, true, false) => "right",
                (false, false, false, true) => "left",
                _ => "full",
            };
            (mw, mh, mx, my, sector.to_string())
        };

        let _ = set_pet_window_input_focus(menu_hwnd, false);
        let _ = set_window_physical_bounds_noactivate(menu_hwnd, mx, my, mw, mh);
        let _ = show_pet_window_noactivate(menu_hwnd);
        if let Some(win) = app.get_webview_window("pet-menu") {
            let _ = win.show();
        }
        let _ = set_pet_topmost_noactivate(menu_hwnd);
        let seq = self.pet_menu_seq.fetch_add(1, Ordering::SeqCst) + 1;
        self.pet_menu_open.store(true, Ordering::SeqCst);
        self.pet_menu_pinned.store(false, Ordering::SeqCst);

        let state_c = self.clone();
        let app_c = app.clone();
        tauri::async_runtime::spawn(async move {
            let mut was_down = is_any_mouse_button_down();
            while state_c.pet_menu_open.load(Ordering::SeqCst)
                && state_c.pet_menu_seq.load(Ordering::SeqCst) == seq
            {
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                if !state_c.pet_menu_open.load(Ordering::SeqCst)
                    || state_c.pet_menu_seq.load(Ordering::SeqCst) != seq
                {
                    break;
                }
                let down = is_any_mouse_button_down();
                if !state_c.pet_menu_pinned.load(Ordering::SeqCst) && down && !was_down {
                    if let Some((px, py)) = cursor_screen_physical() {
                        let inside_menu = get_window_physical_rect(menu_hwnd)
                            .map(|(l, t, w, h)| {
                                px >= l && px <= l + w && py >= t && py <= t + h
                            })
                            .unwrap_or(false);
                        if !inside_menu {
                            state_c.close_pet_menu(&app_c);
                            break;
                        }
                    }
                }
                was_down = down;
            }
        });

        let anchor_lx = ((pcx - mx) as f64) / scale;
        let anchor_ly = ((pcy - my) as f64) / scale;
        self.bus.broadcast(AppEvent::PetMenuStateChanged {
            mode: mode.to_string(),
            open: true,
            anchor_x: anchor_lx,
            anchor_y: anchor_ly,
            sector_dir,
        });
    }

    pub fn resize_pet_menu(self: &Arc<Self>, logical_w: f64, logical_h: f64, pinned: bool) {
        self.pet_menu_pinned.store(pinned, Ordering::SeqCst);
        if !self.pet_menu_open.load(Ordering::SeqCst) {
            return;
        }
        let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
        let menu_hwnd = self.pet_menu_hwnd.lock().map(|h| *h).unwrap_or(0);
        if pet_hwnd == 0 || menu_hwnd == 0 {
            return;
        }
        let work = get_monitor_work_area_at_window_center(pet_hwnd)
            .unwrap_or_else(|_| self.current_work_area());
        let scale = work.scale();
        let (pl, pt, pw, ph) = get_window_physical_rect(pet_hwnd).unwrap_or((
            work.left + 120,
            work.top + 120,
            220,
            220,
        ));
        let pr = pl + pw;
        let pcy = pt + ph / 2;

        let margin = (10.0 * scale).round() as i32;
        let gap = (8.0 * scale).round() as i32;
        let lw = logical_w.clamp(220.0, 680.0);
        let lh = logical_h.clamp(260.0, 720.0);
        let mw = (lw * scale).round() as i32;
        let mh = (lh * scale).round() as i32;
        let right_fits = pr + gap + mw <= work.right - margin;
        let mx = if right_fits {
            pr + gap
        } else {
            (pl - gap - mw).max(work.left + margin)
        };
        let my = (pcy - mh / 2)
            .clamp(work.top + margin, (work.bottom - mh - margin).max(work.top + margin));
        let _ = set_window_physical_bounds_noactivate(menu_hwnd, mx, my, mw, mh);
        let _ = set_pet_topmost_noactivate(menu_hwnd);
    }

    pub fn close_pet_menu(self: &Arc<Self>, app: &AppHandle) {
        self.pet_menu_seq.fetch_add(1, Ordering::SeqCst);
        self.pet_menu_pinned.store(false, Ordering::SeqCst);
        if !self.pet_menu_open.swap(false, Ordering::SeqCst) {
            return;
        }
        let menu_hwnd = self.pet_menu_hwnd.lock().map(|h| *h).unwrap_or(0);
        if menu_hwnd != 0 {
            let _ = set_pet_window_input_focus(menu_hwnd, false);
            let _ = hide_window_raw(menu_hwnd);
        }
        if let Some(win) = app.get_webview_window("pet-menu") {
            let _ = win.hide();
        }
        self.bus.broadcast(AppEvent::PetMenuStateChanged {
            mode: "radial".to_string(),
            open: false,
            anchor_x: 180.0,
            anchor_y: 180.0,
            sector_dir: "full".to_string(),
        });
    }

    fn compute_pet_anchored_geometry(
        &self,
    ) -> Option<(
        MonitorWorkArea,
        DockEdge,
        (i32, i32, i32, i32),
        (i32, i32, i32, i32),
        (f64, f64),
    )> {
        let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
        if pet_hwnd == 0 {
            return None;
        }
        let work = get_monitor_work_area_at_window_center(pet_hwnd)
            .unwrap_or_else(|_| self.current_work_area());
        let scale = work.scale();
        let (pl, pt, pw, ph) = get_window_physical_rect(pet_hwnd).unwrap_or((
            work.left + 120,
            work.top + 120,
            220,
            220,
        ));
        let (hw, _vh) = self.capsule_vis_dims();
        let cap_w = ((hw + CAPSULE_PAD_ALONG) * scale).round() as i32;
        let cap_h = (CAPSULE_HORIZ_H * scale).round() as i32;
        let open_w = (ISLAND_OPEN_W * scale).round() as i32;
        let open_h = (ISLAND_OPEN_H * scale).round() as i32;
        let margin = (10.0 * scale).round() as i32;

        let pcx = pl + pw / 2;
        let cap_x = (pcx - cap_w / 2)
            .clamp(work.left + margin, (work.right - cap_w - margin).max(work.left + margin));
        let open_x = (pcx - open_w / 2)
            .clamp(work.left + margin, (work.right - open_w - margin).max(work.left + margin));

        let (anchor_edge, cap_y, open_y, cap_lx, cap_ly) = if self.is_orbit_mode() {
            let burger_size = self.pet_logical_size();
            let win_size = self.pet_window_logical_size();
            let orbit_r = Self::orbit_ring_radius(burger_size);
            let tunnel_y_off = Self::orbit_tunnel_y_offset(orbit_r);
            let lifted_center_y = pt + ((win_size as f64 * 0.5 - tunnel_y_off - 6.0) * scale).round() as i32;
            let pill_h = (32.0 * scale).round() as i32;
            let pill_top = lifted_center_y - pill_h / 2;
            let pill_bottom = pill_top + pill_h;
            if pill_bottom - open_h >= work.top + margin {
                let cy = (pill_top - (14.0 * scale).round() as i32)
                    .clamp(work.top + margin, (work.bottom - cap_h - margin).max(work.top + margin));
                let oy = (pill_bottom + (6.0 * scale).round() as i32 - open_h)
                    .clamp(work.top + margin, (work.bottom - open_h - margin).max(work.top + margin));
                let lx = ((cap_x - open_x) as f64) / scale + 18.0;
                let ly = ((pill_top - oy) as f64) / scale;
                (DockEdge::Bottom, cy, oy, lx, ly)
            } else {
                let cy = (pill_top - (6.0 * scale).round() as i32)
                    .clamp(work.top + margin, (work.bottom - cap_h - margin).max(work.top + margin));
                let oy = cy
                    .clamp(work.top + margin, (work.bottom - open_h - margin).max(work.top + margin));
                let lx = ((cap_x - open_x) as f64) / scale + 18.0;
                let ly = ((pill_top - oy) as f64) / scale;
                (DockEdge::Top, cy, oy, lx, ly)
            }
        } else {
            let vis_top = pt + ((ph as f64) * 0.24).round() as i32;
            let vis_bottom = pt + ((ph as f64) * 0.87).round() as i32;
            let vis_gap = (2.0 * scale).round() as i32;
            let above = vis_top - open_h - vis_gap >= work.top + margin;
            if above {
                let anchor_bottom = vis_top - vis_gap;
                let cy = (anchor_bottom - cap_h)
                    .clamp(work.top + margin, (work.bottom - cap_h - margin).max(work.top + margin));
                let oy = (anchor_bottom - open_h)
                    .clamp(work.top + margin, (work.bottom - open_h - margin).max(work.top + margin));
                let lx = ((cap_x - open_x) as f64) / scale + 18.0;
                let ly = ((cy - oy) as f64) / scale + 14.0;
                (DockEdge::Bottom, cy, oy, lx, ly)
            } else {
                let anchor_top = vis_bottom + vis_gap;
                let cy = anchor_top
                    .clamp(work.top + margin, (work.bottom - cap_h - margin).max(work.top + margin));
                let oy = anchor_top
                    .clamp(work.top + margin, (work.bottom - open_h - margin).max(work.top + margin));
                let lx = ((cap_x - open_x) as f64) / scale + 18.0;
                let ly = ((cy - oy) as f64) / scale + 6.0;
                (DockEdge::Top, cy, oy, lx, ly)
            }
        };

        Some((
            work,
            anchor_edge,
            (cap_x, cap_y, cap_w, cap_h),
            (open_x, open_y, open_w, open_h),
            (cap_lx, cap_ly),
        ))
    }

    pub fn hover_show_pet_island(self: &Arc<Self>, app: &AppHandle) {
        if self.drag_active.load(Ordering::SeqCst) || self.pet_menu_open.load(Ordering::SeqCst) {
            return;
        }
        if self.pet_island_mode() != PetIslandMode::Hover {
            return;
        }
        if self.is_coexistence_mode() {
            self.expand_island(app);
            return;
        }
        let docked = self.docked.lock().map(|b| *b).unwrap_or(false);
        if docked {
            self.expand_island(app);
            return;
        }
        if self.island_anchored_to_pet.load(Ordering::SeqCst) {
            return;
        }
        let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
        if island_hwnd == 0 {
            return;
        }
        let Some((_, anchor_edge, (cx, cy, cw, ch), _, (cap_lx, cap_ly))) =
            self.compute_pet_anchored_geometry()
        else {
            return;
        };

        self.island_anchored_to_pet.store(true, Ordering::SeqCst);
        if let Ok(mut o) = self.island_open.lock() {
            *o = false;
        }
        let _ = set_window_physical_bounds_noactivate(island_hwnd, cx, cy, cw, ch);
        let _ = show_island_window_noactivate(island_hwnd);
        if let Some(win) = app.get_webview_window("island") {
            let _ = win.show();
        }
        let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
        self.bus.broadcast(AppEvent::DockStateChanged {
            docked: false,
            edge: anchor_edge,
            ratio,
            open: false,
            capsule_x: Some(cap_lx),
            capsule_y: Some(cap_ly),
            pet_anchored: true,
            focus_module_id: None,
        });
        self.bus
            .broadcast(AppEvent::IslandVisibilityChanged { open: false });
    }

    pub fn hover_hide_pet_island(self: &Arc<Self>, app: &AppHandle, force: bool) {
        if !self.island_anchored_to_pet.load(Ordering::SeqCst) {
            return;
        }
        if !force {
            if let Some((cx, cy)) = cursor_screen_physical() {
                let in_rect = |hwnd: isize, pad: i32| -> bool {
                    if hwnd == 0 {
                        return false;
                    }
                    if let Ok((x, y, w, h)) = get_window_physical_rect(hwnd) {
                        cx >= x - pad && cx <= x + w + pad && cy >= y - pad && cy <= y + h + pad
                    } else {
                        false
                    }
                };
                let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
                let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
                if in_rect(island_hwnd, 12) {
                    return;
                }
                if in_rect(pet_hwnd, 14) {
                    if self.island_open.lock().map(|b| *b).unwrap_or(false) {
                        self.collapse_pet_anchored_to_capsule(app);
                    }
                    return;
                }
            }
        }

        self.island_anchored_to_pet.store(false, Ordering::SeqCst);
        if let Ok(mut o) = self.island_open.lock() {
            *o = false;
        }
        let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
        if island_hwnd != 0 {
            let _ = set_island_input_focus(island_hwnd, false);
            let _ = hide_window_raw(island_hwnd);
        }
        if let Some(win) = app.get_webview_window("island") {
            let _ = win.hide();
        }
        let edge = self.dock_edge.lock().map(|e| *e).unwrap_or(DockEdge::Top);
        let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
        self.bus.broadcast(AppEvent::DockStateChanged {
            docked: false,
            edge,
            ratio,
            open: false,
            capsule_x: None,
            capsule_y: None,
            pet_anchored: false,
            focus_module_id: None,
        });
        self.bus
            .broadcast(AppEvent::IslandVisibilityChanged { open: false });
    }

    pub fn open_orbit_island(self: &Arc<Self>, app: &AppHandle, module_id: Option<String>) {
        self.touch_user_activity();
        if self.drag_active.load(Ordering::SeqCst) || self.pet_menu_open.load(Ordering::SeqCst) {
            return;
        }
        if self.is_coexistence_mode() {
            let was_docked = self.docked.lock().map(|b| *b).unwrap_or(false);
            if !was_docked {
                let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
                let edge = self.dock_edge.lock().map(|e| *e).unwrap_or(DockEdge::Top);
                self.dock_pet_to_edge(app, edge, ratio, true);
            } else if !self.island_open.lock().map(|b| *b).unwrap_or(false) {
                self.expand_island(app);
            }
            if let Some(mid) = module_id {
                let edge = self.dock_edge.lock().map(|e| *e).unwrap_or(DockEdge::Top);
                let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
                let work = self.docked_work_area();
                let (hw, vh) = self.capsule_vis_dims();
                let hh = self.capsule_horiz_h_val();
                let (cap_x, cap_y) =
                    compute_capsule_in_open_offset_with_capsule_h(work, edge, ratio, hw, vh, hh);
                self.bus.broadcast(AppEvent::DockStateChanged {
                    docked: true,
                    edge,
                    ratio,
                    open: true,
                    capsule_x: Some(cap_x),
                    capsule_y: Some(cap_y),
                    pet_anchored: false,
                    focus_module_id: Some(mid),
                });
            }
            return;
        }
        let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
        if island_hwnd == 0 {
            return;
        }
        self.transition_seq.fetch_add(1, Ordering::SeqCst);
        self.close_pet_menu(app);
        self.island_anchored_to_pet.store(true, Ordering::SeqCst);
        if let Ok(mut o) = self.island_open.lock() {
            *o = true;
        }
        let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
        let (anchor_edge, cap_lx, cap_ly) =
            if let Some((_, edge, _, (ox, oy, ow, oh), (lx, ly))) =
                self.compute_pet_anchored_geometry()
            {
                let _ = set_window_physical_bounds_noactivate(island_hwnd, ox, oy, ow, oh);
                let _ = show_island_window_noactivate(island_hwnd);
                if let Some(win) = app.get_webview_window("island") {
                    let _ = win.show();
                }
                (edge, lx, ly)
            } else {
                (DockEdge::Top, 18.0, 6.0)
            };
        self.bus.broadcast(AppEvent::DockStateChanged {
            docked: false,
            edge: anchor_edge,
            ratio,
            open: true,
            capsule_x: Some(cap_lx),
            capsule_y: Some(cap_ly),
            pet_anchored: true,
            focus_module_id: module_id,
        });
        self.bus
            .broadcast(AppEvent::IslandVisibilityChanged { open: true });
    }

    pub fn touch_user_activity(&self) {
        if let Ok(mut ts) = self.last_user_activity_at.lock() {
            *ts = std::time::Instant::now();
        }
        self.module_ctx.set_idle_bored(false);
    }

    pub fn toggle_pet_sleep(&self) -> bool {
        self.touch_user_activity();
        let next = !self.pet_sleep_dnd.load(Ordering::SeqCst);
        self.pet_sleep_dnd.store(next, Ordering::SeqCst);
        self.module_ctx.set_dnd_sleep(next);
        if !next {
            self.module_ctx.trigger_transient_mood("waking");
        }
        next
    }

    pub fn wake_from_sleep_if_needed(&self) {
        self.touch_user_activity();
        if self.pet_sleep_dnd.swap(false, Ordering::SeqCst) {
            self.module_ctx.set_dnd_sleep(false);
            self.module_ctx.trigger_transient_mood("waking");
        }
    }

    pub fn evaluate_rhythm(&self) {
        let night_enabled = self
            .config
            .lock()
            .map(|c| c.pet.night_sleep_enabled)
            .unwrap_or(true);
        let is_night = if night_enabled {
            hanbao_modules::is_local_night_hour()
        } else {
            false
        };
        self.module_ctx.set_night_sleep(is_night);

        let bored = self
            .last_user_activity_at
            .lock()
            .map(|ts| ts.elapsed() >= std::time::Duration::from_secs(20 * 60))
            .unwrap_or(false);
        self.module_ctx.set_idle_bored(bored);
    }

    /// Build or reuse `"onboarding"` window. Never calls `WebviewWindowBuilder::build()` synchronously
    /// from tray or sync command handlers: if missing outside setup, spawns asynchronously.
    pub fn open_onboarding_window(self: &Arc<Self>, app: &AppHandle, step: Option<u8>) {
        self.open_onboarding_window_at(app, step, None);
    }

    pub fn open_onboarding_window_at(
        self: &Arc<Self>,
        app: &AppHandle,
        step: Option<u8>,
        section: Option<String>,
    ) {
        self.collapse_island_to_capsule(app);
        if let Some(win) = app.get_webview_window("onboarding") {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
            if step.is_some() || section.is_some() {
                self.bus.broadcast(AppEvent::OnboardingStepRequested {
                    step: step.unwrap_or(2).clamp(1, 3),
                    section,
                });
            }
            return;
        }
        let app_clone = app.clone();
        let state_clone = self.clone();
        tauri::async_runtime::spawn(async move {
            state_clone.build_and_show_onboarding_sync_at(&app_clone, step, section, true);
        });
    }

    pub fn build_and_show_onboarding_sync(
        self: &Arc<Self>,
        app: &AppHandle,
        step: Option<u8>,
        show_now: bool,
    ) {
        self.build_and_show_onboarding_sync_at(app, step, None, show_now);
    }

    pub fn build_and_show_onboarding_sync_at(
        self: &Arc<Self>,
        app: &AppHandle,
        step: Option<u8>,
        section: Option<String>,
        show_now: bool,
    ) {
        if let Some(win) = app.get_webview_window("onboarding") {
            if show_now {
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_focus();
                if step.is_some() || section.is_some() {
                    self.bus.broadcast(AppEvent::OnboardingStepRequested {
                        step: step.unwrap_or(2).clamp(1, 3),
                        section,
                    });
                }
            }
            return;
        }
        let mut params = Vec::new();
        if let Some(s) = step {
            params.push(format!("step={}", s.clamp(1, 3)));
        }
        if let Some(ref sec) = section {
            params.push(format!("section={}", sec));
        }
        let url_str = if params.is_empty() {
            "src/onboarding/index.html".to_string()
        } else {
            format!("src/onboarding/index.html?{}", params.join("&"))
        };
        match WebviewWindowBuilder::new(app, "onboarding", WebviewUrl::App(url_str.into()))
            .title("汉堡桌宠 · 设置与模块中心")
            .inner_size(840.0, 610.0)
            .min_inner_size(700.0, 520.0)
            .center()
            .resizable(true)
            .visible(show_now)
            .build()
        {
            Ok(win) => {
                // Keep onboarding alive & hide on close so reopening from tray/island never deadlocks WebView2.
                let win_hide = win.clone();
                let state_close = self.clone();
                let app_close = app.clone();
                win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = win_hide.hide();
                        state_close.collapse_island_to_capsule(&app_close);
                    }
                });
                if show_now {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
            Err(err) => {
                warn!("failed to create onboarding window: {}", err);
            }
        }
    }

    /// Dock the floating pet onto the given screen edge (`Top`/`Bottom`/`Left`/`Right`)
    /// on the specified `MonitorWorkArea` (or current pet monitor via `dock_pet_to_edge`).
    pub fn dock_pet_to_edge(
        self: &Arc<Self>,
        app: &AppHandle,
        edge: DockEdge,
        ratio: f64,
        open_panel: bool,
    ) {
        let has_anchor = self
            .dock_monitor_anchor
            .lock()
            .map(|a| a.is_some())
            .unwrap_or(false);
        let work = if has_anchor {
            self.docked_work_area()
        } else {
            let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
            if pet_hwnd != 0 {
                get_monitor_work_area_at_window_center(pet_hwnd)
                    .unwrap_or_else(|_| self.docked_work_area())
            } else {
                self.docked_work_area()
            }
        };
        self.dock_pet_to_edge_on_monitor(app, work, edge, ratio, open_panel);
    }

    pub fn dock_pet_to_edge_on_monitor(
        self: &Arc<Self>,
        app: &AppHandle,
        work: MonitorWorkArea,
        edge: DockEdge,
        ratio: f64,
        open_panel: bool,
    ) {
        self.transition_seq.fetch_add(1, Ordering::SeqCst);
        self.island_anchored_to_pet.store(false, Ordering::SeqCst);
        self.close_pet_menu(app);
        let ratio = ratio.clamp(0.06, 0.94);
        self.set_dock_monitor(work);

        if let Ok(mut d) = self.docked.lock() {
            *d = true;
        }
        if let Ok(mut e) = self.dock_edge.lock() {
            *e = edge;
        }
        if let Ok(mut r) = self.dock_ratio.lock() {
            *r = ratio;
        }
        if let Ok(mut o) = self.island_open.lock() {
            *o = open_panel;
        }
        if let Ok(mut f) = self.form.lock() {
            *f = PetForm::Full;
        }

        if !self.is_coexistence_mode() {
            let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
            if pet_hwnd != 0 {
                let _ = hide_window_raw(pet_hwnd);
            }
            if let Some(pet) = app.get_webview_window("pet") {
                let _ = pet.hide();
            }
        }

        if app.get_webview_window("island").is_some() {
            self.position_island_for_state(open_panel);
            let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
            if island_hwnd != 0 {
                let _ = show_island_window_noactivate(island_hwnd);
                self.position_island_for_state(open_panel);
            } else if let Some(island) = app.get_webview_window("island") {
                let _ = island.show();
            }
        } else {
            let app_c = app.clone();
            let state_c = self.clone();
            tauri::async_runtime::spawn(async move {
                if let Some(island) = state_c.build_island_window_sync(&app_c) {
                    let state_ui = state_c.clone();
                    let island_ui = island.clone();
                    let _ = app_c.run_on_main_thread(move || {
                        state_ui.position_island_for_state(open_panel);
                        if let Some(hwnd) = hwnd_from_window(&island_ui) {
                            let _ = show_island_window_noactivate(hwnd);
                            state_ui.position_island_for_state(open_panel);
                        } else {
                            let _ = island_ui.show();
                        }
                    });
                }
            });
        }

        let (hw, vh) = self.capsule_vis_dims();
        let hh = self.capsule_horiz_h_val();
        let (cap_x, cap_y) =
            compute_capsule_in_open_offset_with_capsule_h(work, edge, ratio, hw, vh, hh);
        self.bus.broadcast(AppEvent::DockStateChanged {
            docked: true,
            edge,
            ratio,
            open: open_panel,
            capsule_x: Some(cap_x),
            capsule_y: Some(cap_y),
            pet_anchored: false,
            focus_module_id: None,
        });
        self.bus
            .broadcast(AppEvent::IslandVisibilityChanged { open: open_panel });
        self.persist_runtime();
        info!(
            "docked pet -> edge={:?}, ratio={:.2}, open={}, monitor=({},{}..{},{})",
            edge, ratio, open_panel, work.left, work.top, work.right, work.bottom
        );
    }

    /// Expand the docked Dynamic Island capsule into the full panel without stealing focus.
    /// Hover triggers only expand an already-docked capsule (never hijack a floating pet).
    pub fn expand_island(self: &Arc<Self>, app: &AppHandle) {
        if self.drag_active.load(Ordering::SeqCst)
            || self.fullscreen_hidden.load(Ordering::SeqCst)
        {
            return;
        }
        if self.island_anchored_to_pet.load(Ordering::SeqCst) {
            if self.island_open.lock().map(|b| *b).unwrap_or(false) {
                return;
            }
            self.transition_seq.fetch_add(1, Ordering::SeqCst);
            self.close_pet_menu(app);
            if let Ok(mut o) = self.island_open.lock() {
                *o = true;
            }
            let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
            let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
            let (anchor_edge, cap_lx, cap_ly) =
                if let Some((_, edge, _, (ox, oy, ow, oh), (lx, ly))) =
                    self.compute_pet_anchored_geometry()
                {
                    if island_hwnd != 0 {
                        let _ = set_window_physical_bounds_noactivate(island_hwnd, ox, oy, ow, oh);
                        let _ = show_island_window_noactivate(island_hwnd);
                    } else if let Some(win) = app.get_webview_window("island") {
                        let _ = win.show();
                    }
                    (edge, lx, ly)
                } else {
                    (DockEdge::Top, 18.0, 6.0)
                };
            self.bus.broadcast(AppEvent::DockStateChanged {
                docked: false,
                edge: anchor_edge,
                ratio,
                open: true,
                capsule_x: Some(cap_lx),
                capsule_y: Some(cap_ly),
                pet_anchored: true,
                focus_module_id: None,
            });
            self.bus
                .broadcast(AppEvent::IslandVisibilityChanged { open: true });
            return;
        }
        let was_docked = self.docked.lock().map(|b| *b).unwrap_or(false);
        if !was_docked {
            if !self.is_coexistence_mode() {
                return;
            }
            let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
            let edge = self
                .dock_edge
                .lock()
                .map(|e| *e)
                .unwrap_or(DockEdge::Top);
            self.dock_pet_to_edge(app, edge, ratio, true);
            return;
        }

        if self.island_open.lock().map(|b| *b).unwrap_or(false) {
            return;
        }
        self.transition_seq.fetch_add(1, Ordering::SeqCst);
        self.island_anchored_to_pet.store(false, Ordering::SeqCst);
        self.close_pet_menu(app);

        if let Ok(mut o) = self.island_open.lock() {
            *o = true;
        }
        let work = self.position_island_for_state(true);
        let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
        if island_hwnd != 0 {
            let _ = show_island_window_noactivate(island_hwnd);
        } else if let Some(island) = app.get_webview_window("island") {
            let _ = island.show();
        }

        let edge = self
            .dock_edge
            .lock()
            .map(|e| *e)
            .unwrap_or(DockEdge::Top);
        let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
        let (hw, vh) = self.capsule_vis_dims();
        let hh = self.capsule_horiz_h_val();
        let (cap_x, cap_y) =
            compute_capsule_in_open_offset_with_capsule_h(work, edge, ratio, hw, vh, hh);
        self.bus.broadcast(AppEvent::DockStateChanged {
            docked: true,
            edge,
            ratio,
            open: true,
            capsule_x: Some(cap_x),
            capsule_y: Some(cap_y),
            pet_anchored: false,
            focus_module_id: None,
        });
        self.bus
            .broadcast(AppEvent::IslandVisibilityChanged { open: true });
    }

    /// Collapse the expanded Dynamic Island panel back into its docked screen-edge capsule.
    pub fn collapse_island_to_capsule(self: &Arc<Self>, app: &AppHandle) {
        if self.island_anchored_to_pet.load(Ordering::SeqCst) {
            if self.is_orbit_mode() {
                self.collapse_pet_anchored_to_capsule(app);
            } else {
                self.hover_hide_pet_island(app, true);
            }
            return;
        }
        if !self.island_open.lock().map(|b| *b).unwrap_or(false) {
            return;
        }
        let seq = self.transition_seq.fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut o) = self.island_open.lock() {
            *o = false;
        }
        let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
        if island_hwnd != 0 {
            let _ = set_island_input_focus(island_hwnd, false);
        }

        let work = self.docked_work_area();
        let edge = self
            .dock_edge
            .lock()
            .map(|e| *e)
            .unwrap_or(DockEdge::Top);
        let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
        let (hw, vh) = self.capsule_vis_dims();
        let hh = self.capsule_horiz_h_val();
        let (cap_x, cap_y) =
            compute_capsule_in_open_offset_with_capsule_h(work, edge, ratio, hw, vh, hh);
        self.bus.broadcast(AppEvent::DockStateChanged {
            docked: true,
            edge,
            ratio,
            open: false,
            capsule_x: Some(cap_x),
            capsule_y: Some(cap_y),
            pet_anchored: false,
            focus_module_id: None,
        });
        self.bus
            .broadcast(AppEvent::IslandVisibilityChanged { open: false });

        // Safety fallback so window shrinks back to capsule even if WebView animation callback misses.
        let state = self.clone();
        let app_c = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(600)).await;
            if state.transition_seq.load(Ordering::SeqCst) == seq
                && state.docked.lock().map(|b| *b).unwrap_or(false)
                && !state.island_open.lock().map(|b| *b).unwrap_or(false)
            {
                state.finish_collapse_to_capsule(&app_c);
            }
        });
    }

    pub fn collapse_pet_anchored_to_capsule(self: &Arc<Self>, app: &AppHandle) {
        if !self.island_anchored_to_pet.load(Ordering::SeqCst)
            || !self.island_open.lock().map(|b| *b).unwrap_or(false)
        {
            return;
        }
        let seq = self.transition_seq.fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut o) = self.island_open.lock() {
            *o = false;
        }
        let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
        if island_hwnd != 0 {
            let _ = set_island_input_focus(island_hwnd, false);
        }

        let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
        let (anchor_edge, cap_lx, cap_ly) =
            if let Some((_, edge, _, _, (lx, ly))) = self.compute_pet_anchored_geometry() {
                (edge, lx, ly)
            } else {
                (DockEdge::Top, 18.0, 6.0)
            };

        self.bus.broadcast(AppEvent::DockStateChanged {
            docked: false,
            edge: anchor_edge,
            ratio,
            open: false,
            capsule_x: Some(cap_lx),
            capsule_y: Some(cap_ly),
            pet_anchored: true,
            focus_module_id: None,
        });
        self.bus
            .broadcast(AppEvent::IslandVisibilityChanged { open: false });

        let state = self.clone();
        let app_c = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(480)).await;
            if state.transition_seq.load(Ordering::SeqCst) == seq
                && state.island_anchored_to_pet.load(Ordering::SeqCst)
                && !state.island_open.lock().map(|b| *b).unwrap_or(false)
            {
                state.finish_collapse_to_capsule(&app_c);
            }
        });
    }

    pub fn finish_collapse_to_capsule(&self, app: &AppHandle) {
        if self.island_anchored_to_pet.load(Ordering::SeqCst) {
            if !self.island_open.lock().map(|b| *b).unwrap_or(false) {
                if self.is_orbit_mode() {
                    if !self.drag_active.load(Ordering::SeqCst) {
                        self.island_anchored_to_pet.store(false, Ordering::SeqCst);
                        let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
                        if island_hwnd != 0 {
                            let _ = set_island_input_focus(island_hwnd, false);
                            let _ = hide_window_raw(island_hwnd);
                        }
                        if let Some(win) = app.get_webview_window("island") {
                            let _ = win.hide();
                        }
                        let edge = self.dock_edge.lock().map(|e| *e).unwrap_or(DockEdge::Top);
                        let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
                        self.bus.broadcast(AppEvent::DockStateChanged {
                            docked: false,
                            edge,
                            ratio,
                            open: false,
                            capsule_x: None,
                            capsule_y: None,
                            pet_anchored: false,
                            focus_module_id: None,
                        });
                        self.bus
                            .broadcast(AppEvent::IslandVisibilityChanged { open: false });
                    }
                    return;
                }
                let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
                if island_hwnd != 0 {
                    if let Some((_, _, (cx, cy, cw, ch), _, _)) =
                        self.compute_pet_anchored_geometry()
                    {
                        let _ = set_window_physical_bounds_noactivate(island_hwnd, cx, cy, cw, ch);
                    }
                }
            }
            return;
        }
        if !self.docked.lock().map(|b| *b).unwrap_or(false)
            || self.island_open.lock().map(|b| *b).unwrap_or(false)
        {
            return;
        }
        let _ = self.position_island_for_state(false);
    }

    /// Undock the Dynamic Island back into the floating Hanbao Pet at optional `(logical_x, logical_y)`.
    pub fn undock_to_pet(self: &Arc<Self>, app: &AppHandle, target_pos: Option<(f64, f64)>) {
        let target_phys = target_pos.map(|(lx, ly)| {
            let work = self.docked_work_area();
            let scale = work.scale();
            (work, (lx * scale).round() as i32, (ly * scale).round() as i32)
        });
        self.undock_to_pet_physical(app, target_phys);
    }

    pub fn undock_to_pet_physical(
        self: &Arc<Self>,
        app: &AppHandle,
        target_phys: Option<(MonitorWorkArea, i32, i32)>,
    ) {
        if self.is_coexistence_mode() {
            self.collapse_island_to_capsule(app);
            return;
        }

        self.transition_seq.fetch_add(1, Ordering::SeqCst);
        self.island_anchored_to_pet.store(false, Ordering::SeqCst);
        self.close_pet_menu(app);
        let edge = self
            .dock_edge
            .lock()
            .map(|e| *e)
            .unwrap_or(DockEdge::Top);
        let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
        let work = target_phys
            .map(|(w, _, _)| w)
            .unwrap_or_else(|| self.docked_work_area());

        if let Ok(mut d) = self.docked.lock() {
            *d = false;
        }
        if let Ok(mut o) = self.island_open.lock() {
            *o = false;
        }
        if let Ok(mut f) = self.form.lock() {
            *f = PetForm::Full;
        }
        if let Ok(mut s) = self.in_snap_zone.lock() {
            *s = None;
        }

        let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
        if island_hwnd != 0 {
            let _ = set_island_input_focus(island_hwnd, false);
            let _ = hide_window_raw(island_hwnd);
        }
        if let Some(island) = app.get_webview_window("island") {
            let _ = island.hide();
        }

        let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
        let win_size = self.pet_window_logical_size();
        let burger_size = self.pet_logical_size();
        let (target_px, target_py) = match target_phys {
            Some((_, px, py)) => (px, py),
            None => {
                let (hw, vh) = self.capsule_vis_dims();
                let (cx, cy, cw, ch) = compute_docked_island_physical_rect_with_capsule(
                    work, edge, ratio, false, hw, vh,
                );
                let scale = work.scale();
                let phys_sz = ((win_size as f64) * scale).round() as i32;
                let inset = (72.0 * scale).round() as i32;
                match edge {
                    DockEdge::Top => (cx + cw / 2 - phys_sz / 2, work.top + inset),
                    DockEdge::Bottom => (cx + cw / 2 - phys_sz / 2, work.bottom - phys_sz - inset),
                    DockEdge::Left => (work.left + inset, cy + ch / 2 - phys_sz / 2),
                    DockEdge::Right => (work.right - phys_sz - inset, cy + ch / 2 - phys_sz / 2),
                }
            }
        };

        if pet_hwnd != 0 {
            self.apply_orbit_hit_test_config(pet_hwnd);
            if let Ok((nx_phys, ny_phys, actual_work)) = move_pet_window_physical_noactivate(
                pet_hwnd,
                target_px,
                target_py,
                win_size,
                burger_size,
            ) {
                let scale = actual_work.scale();
                let lx = (nx_phys as f64) / scale;
                let ly = (ny_phys as f64) / scale;
                if let Ok(mut cfg) = self.config.lock() {
                    cfg.pet.x = lx;
                    cfg.pet.y = ly;
                }
                if let Ok(mut rt) = self.runtime.lock() {
                    rt.last_x = lx;
                    rt.last_y = ly;
                }
            }
            if self.pet_visible.lock().map(|b| *b).unwrap_or(true) {
                self.pet_auto_hidden.store(false, Ordering::SeqCst);
                let _ = show_pet_window_noactivate(pet_hwnd);
                let _ = set_pet_topmost_noactivate(pet_hwnd);
            }
        }

        self.bus.broadcast(AppEvent::DockStateChanged {
            docked: false,
            edge,
            ratio,
            open: false,
            capsule_x: None,
            capsule_y: None,
            pet_anchored: false,
            focus_module_id: None,
        });
        self.bus
            .broadcast(AppEvent::IslandVisibilityChanged { open: false });
        self.bus.broadcast(AppEvent::PetFormRequested {
            form: PetForm::Full,
            anchor_x: None,
            anchor_y: None,
        });
        self.persist_config();
        self.persist_runtime();
        info!("undocked island -> pet(full)");
    }

    /// Track floating Hanbao Pet drag 1:1 with Win32 `GetCursorPos` until mouse release.
    pub fn begin_pet_drag(self: &Arc<Self>, app: &AppHandle) {
        self.touch_user_activity();
        self.close_pet_menu(app);
        self.hover_hide_pet_island(app, true);
        let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
        if pet_hwnd == 0 {
            return;
        }
        let _ = set_pet_click_through(pet_hwnd, false);
        let Some((start_cx, start_cy)) = cursor_screen_physical() else {
            return;
        };
        let seq = self.drag_seq.fetch_add(1, Ordering::SeqCst) + 1;
        self.drag_active.store(true, Ordering::SeqCst);

        let state = self.clone();
        let app_c = app.clone();
        tauri::async_runtime::spawn(async move {
            state
                .run_pet_cursor_drag_loop(&app_c, seq, start_cx, start_cy, false)
                .await;
        });
    }

    /// Track docked Dynamic Island drag along the screen edge; when `coexistence_mode` is false,
    /// pulling outward past 72px closes the island and transforms into the floating Hanbao Pet.
    /// When `coexistence_mode` is true, it stays docked to screen edges (Daozai-aligned) and never detaches.
    pub fn begin_island_drag(self: &Arc<Self>, app: &AppHandle) {
        if self.island_anchored_to_pet.load(Ordering::SeqCst) {
            return;
        }
        let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
        if island_hwnd == 0 {
            return;
        }
        // Collapse expanded panel into capsule during drag so edge sliding feels sleek like Daozai.
        if self.island_open.lock().map(|b| *b).unwrap_or(false) {
            if let Ok(mut o) = self.island_open.lock() {
                *o = false;
            }
            let work = self.position_island_for_state(false);
            let edge = self
                .dock_edge
                .lock()
                .map(|e| *e)
                .unwrap_or(DockEdge::Top);
            let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
            let (hw, vh) = self.capsule_vis_dims();
            let hh = self.capsule_horiz_h_val();
            let (cap_x, cap_y) =
                compute_capsule_in_open_offset_with_capsule_h(work, edge, ratio, hw, vh, hh);
            self.bus.broadcast(AppEvent::DockStateChanged {
                docked: true,
                edge,
                ratio,
                open: false,
                capsule_x: Some(cap_x),
                capsule_y: Some(cap_y),
                pet_anchored: false,
                focus_module_id: None,
            });
            self.bus
                .broadcast(AppEvent::IslandVisibilityChanged { open: false });
        }

        let seq = self.drag_seq.fetch_add(1, Ordering::SeqCst) + 1;
        self.drag_active.store(true, Ordering::SeqCst);

        let state = self.clone();
        let app_c = app.clone();
        tauri::async_runtime::spawn(async move {
            let coexist = state.is_coexistence_mode();
            let mut edge = state
                .dock_edge
                .lock()
                .map(|e| *e)
                .unwrap_or(DockEdge::Top);

            while state.drag_seq.load(Ordering::SeqCst) == seq
                && state.drag_active.load(Ordering::SeqCst)
                && is_primary_mouse_down()
            {
                if let Some((px, py)) = cursor_screen_physical() {
                    let work = get_monitor_work_area_at_point(px, py)
                        .unwrap_or_else(|_| state.docked_work_area());
                    state.set_dock_monitor(work);
                    let (dist, _, lx, ly) = evaluate_capsule_drag_point(work, edge, px, py);

                    if !coexist && dist > 72.0 {
                        // Pulled outward away from the screen edge -> close island & transform into Pet!
                        let phys_size =
                            ((state.pet_window_logical_size() as f64) * work.scale()).round() as i32;
                        let target_px = px - phys_size / 2;
                        let target_py = py - phys_size / 2;
                        state.undock_to_pet_physical(&app_c, Some((work, target_px, target_py)));
                        if let Ok(mut p) = state.onboarding_progress.lock() {
                            if !p.dragged {
                                p.dragged = true;
                                let prog = p.clone();
                                drop(p);
                                state.bus.broadcast(AppEvent::OnboardingInteraction {
                                    action: "drag".to_string(),
                                    progress: prog,
                                });
                            }
                        }
                        state
                            .run_pet_cursor_drag_loop(&app_c, seq, px, py, true)
                            .await;
                        return;
                    }

                    // In coexistence mode (like Daozai), allow switching between screen edges near corners
                    // while always remaining snapped to an edge (never floating off into the desktop).
                    if coexist {
                        let wl = work.logical_left();
                        let wt = work.logical_top();
                        let wr = work.logical_right();
                        let wb = work.logical_bottom();
                        let margin = 36.0;
                        let next_edge = if ly <= wt + margin {
                            Some(DockEdge::Top)
                        } else if lx <= wl + margin {
                            Some(DockEdge::Left)
                        } else if lx >= wr - margin {
                            Some(DockEdge::Right)
                        } else if ly >= wb - margin {
                            Some(DockEdge::Bottom)
                        } else {
                            None
                        };
                        if let Some(ne) = next_edge {
                            if ne != edge {
                                edge = ne;
                                if let Ok(mut eg) = state.dock_edge.lock() {
                                    *eg = edge;
                                }
                            }
                        }
                    }

                    let (_, snapped_ratio, _, _) =
                        evaluate_capsule_drag_point(work, edge, px, py);
                    if let Ok(mut r) = state.dock_ratio.lock() {
                        *r = snapped_ratio;
                    }
                    let (hw, vh) = state.capsule_vis_dims();
                    let (ipx, ipy, ipw, iph) = compute_docked_island_physical_rect_with_capsule(
                        work,
                        edge,
                        snapped_ratio,
                        false,
                        hw,
                        vh,
                    );
                    let _ =
                        set_window_physical_bounds_noactivate(island_hwnd, ipx, ipy, ipw, iph);
                    if coexist {
                        let hh = state.capsule_horiz_h_val();
                        let (cap_x, cap_y) = compute_capsule_in_open_offset_with_capsule_h(
                            work,
                            edge,
                            snapped_ratio,
                            hw,
                            vh,
                            hh,
                        );
                        state.bus.broadcast(AppEvent::DockStateChanged {
                            docked: true,
                            edge,
                            ratio: snapped_ratio,
                            open: false,
                            capsule_x: Some(cap_x),
                            capsule_y: Some(cap_y),
                            pet_anchored: false,
                            focus_module_id: None,
                        });
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis(14)).await;
            }

            if state.drag_seq.load(Ordering::SeqCst) == seq {
                state.drag_active.store(false, Ordering::SeqCst);
                state.persist_runtime();
            }
        });
    }

    async fn run_pet_cursor_drag_loop(
        self: &Arc<Self>,
        app: &AppHandle,
        seq: u64,
        start_cx: i32,
        start_cy: i32,
        require_clear_edge: bool,
    ) {
        let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
        if pet_hwnd == 0 {
            return;
        }
        let (start_win_px, start_win_py, _, _) = get_window_physical_rect(pet_hwnd)
            .unwrap_or_else(|_| {
                let w = self.current_work_area();
                let s = w.scale();
                let (lx, ly) = self
                    .config
                    .lock()
                    .map(|c| (c.pet.x, c.pet.y))
                    .unwrap_or((120.0, 120.0));
                ((lx * s).round() as i32, (ly * s).round() as i32, 220, 220)
            });

        let win_size = self.pet_window_logical_size();
        let burger_size = self.pet_logical_size();
        let coexist = self.is_coexistence_mode();
        let mut reported_drag = false;
        let mut snap_armed = !require_clear_edge;
        let mut prev_cx = start_cx;
        let mut prev_cy = start_cy;
        let mut prev_t = std::time::Instant::now();
        let mut smooth_vx = 0.0_f64;
        let mut smooth_vy = 0.0_f64;

        self.bus.send_to(
            "pet",
            AppEvent::PetDragMotion {
                active: true,
                vx: 0.0,
                vy: 0.0,
            },
        );

        while self.drag_seq.load(Ordering::SeqCst) == seq
            && self.drag_active.load(Ordering::SeqCst)
            && is_primary_mouse_down()
        {
            if let Some((cx, cy)) = cursor_screen_physical() {
                let cand_px = start_win_px + (cx - start_cx);
                let cand_py = start_win_py + (cy - start_cy);

                if let Ok((nx_phys, ny_phys, work)) = move_pet_window_physical_noactivate(
                    pet_hwnd,
                    cand_px,
                    cand_py,
                    win_size,
                    burger_size,
                ) {
                    let scale = work.scale();
                    let dx_total = ((cx - start_cx) as f64) / scale;
                    let dy_total = ((cy - start_cy) as f64) / scale;

                    let dt = prev_t.elapsed().as_secs_f64().clamp(0.004, 0.08);
                    let raw_vx = (((cx - prev_cx) as f64) / scale) / dt / 680.0;
                    let raw_vy = (((cy - prev_cy) as f64) / scale) / dt / 680.0;
                    smooth_vx = smooth_vx * 0.60 + raw_vx.clamp(-1.8, 1.8) * 0.40;
                    smooth_vy = smooth_vy * 0.60 + raw_vy.clamp(-1.8, 1.8) * 0.40;
                    prev_cx = cx;
                    prev_cy = cy;
                    prev_t = std::time::Instant::now();

                    self.bus.send_to(
                        "pet",
                        AppEvent::PetDragMotion {
                            active: true,
                            vx: smooth_vx,
                            vy: smooth_vy,
                        },
                    );

                    if !reported_drag && dx_total.hypot(dy_total) >= 12.0 {
                        reported_drag = true;
                        if let Ok(mut p) = self.onboarding_progress.lock() {
                            p.dragged = true;
                            let progress = p.clone();
                            drop(p);
                            self.bus.broadcast(AppEvent::OnboardingInteraction {
                                action: "drag".to_string(),
                                progress,
                            });
                        }
                    }

                    if !snap_armed && dx_total.hypot(dy_total) >= 24.0 {
                        let (check_snap, _) = evaluate_edge_snap_zone_physical(
                            work,
                            nx_phys,
                            ny_phys,
                            win_size,
                            burger_size,
                            None,
                        );
                        if check_snap.is_none() {
                            snap_armed = true;
                        }
                    }

                    self.record_pet_position_and_snap(
                        work,
                        nx_phys,
                        ny_phys,
                        win_size,
                        burger_size,
                        !coexist && snap_armed,
                    );
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(14)).await;
        }

        if self.drag_seq.load(Ordering::SeqCst) == seq {
            self.drag_active.store(false, Ordering::SeqCst);
            self.finish_pet_drag(app);
        }
    }

    fn record_pet_position_and_snap(
        &self,
        work: MonitorWorkArea,
        nx_phys: i32,
        ny_phys: i32,
        win_size: i32,
        burger_size: i32,
        allow_edge_dock: bool,
    ) {
        let scale = work.scale();
        let nx = (nx_phys as f64) / scale;
        let ny = (ny_phys as f64) / scale;
        if let Ok(mut cfg) = self.config.lock() {
            cfg.pet.x = nx;
            cfg.pet.y = ny;
        }
        if let Ok(mut rt) = self.runtime.lock() {
            rt.last_x = nx;
            rt.last_y = ny;
        }

        let prev_snap = self.in_snap_zone.lock().ok().and_then(|s| *s);
        let now_snap = if allow_edge_dock {
            evaluate_edge_snap_zone_physical(
                work,
                nx_phys,
                ny_phys,
                win_size,
                burger_size,
                prev_snap.map(|(e, _)| e),
            )
            .0
        } else {
            None
        };
        let prev_edge = prev_snap.map(|(e, _)| e);
        let now_edge = now_snap.map(|(e, _)| e);

        if let Ok(mut s) = self.in_snap_zone.lock() {
            *s = now_snap;
        }
        if now_edge != prev_edge {
            let target_form = if now_snap.is_some() {
                PetForm::Dot
            } else {
                PetForm::Full
            };
            if let Ok(mut f) = self.form.lock() {
                *f = target_form;
            }
            self.bus.broadcast(AppEvent::PetFormRequested {
                form: target_form,
                anchor_x: None,
                anchor_y: None,
            });
        }
    }

    fn apply_pet_drag_to(
        &self,
        pet_hwnd: isize,
        cand_x: f64,
        cand_y: f64,
        win_size: i32,
        burger_size: i32,
        allow_edge_dock: bool,
    ) {
        if let Ok((nx, ny)) = move_pet_window_noactivate(pet_hwnd, cand_x, cand_y, burger_size) {
            if let Ok(mut cfg) = self.config.lock() {
                cfg.pet.x = nx;
                cfg.pet.y = ny;
            }
            if let Ok(mut rt) = self.runtime.lock() {
                rt.last_x = nx;
                rt.last_y = ny;
            }

            let prev_snap = self.in_snap_zone.lock().ok().and_then(|s| *s);
            let now_snap = if allow_edge_dock {
                evaluate_edge_snap_zone(
                    pet_hwnd,
                    nx,
                    ny,
                    win_size,
                    burger_size,
                    prev_snap.map(|(e, _)| e),
                )
                .0
            } else {
                None
            };
            let prev_edge = prev_snap.map(|(e, _)| e);
            let now_edge = now_snap.map(|(e, _)| e);

            if let Ok(mut s) = self.in_snap_zone.lock() {
                *s = now_snap;
            }
            if now_edge != prev_edge {
                let target_form = if now_snap.is_some() {
                    PetForm::Dot
                } else {
                    PetForm::Full
                };
                if let Ok(mut f) = self.form.lock() {
                    *f = target_form;
                }
                self.bus.broadcast(AppEvent::PetFormRequested {
                    form: target_form,
                    anchor_x: None,
                    anchor_y: None,
                });
            }
        }
    }

    pub fn drag_pet_delta(&self, dx: f64, dy: f64) {
        let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
        if pet_hwnd == 0 {
            return;
        }
        let (cur_x, cur_y) = self
            .config
            .lock()
            .map(|c| (c.pet.x, c.pet.y))
            .unwrap_or((120.0, 120.0));
        let win_size = self.pet_window_logical_size();
        let burger_size = self.pet_logical_size();
        let coexist = self.is_coexistence_mode();
        self.apply_pet_drag_to(
            pet_hwnd,
            cur_x + dx,
            cur_y + dy,
            win_size,
            burger_size,
            !coexist,
        );
    }

    pub fn finish_pet_drag(self: &Arc<Self>, app: &AppHandle) {
        self.drag_active.store(false, Ordering::SeqCst);
        self.bus.send_to(
            "pet",
            AppEvent::PetDragMotion {
                active: false,
                vx: 0.0,
                vy: 0.0,
            },
        );
        let snap = self
            .in_snap_zone
            .lock()
            .ok()
            .and_then(|mut s| s.take());

        if let Some((edge, ratio)) = snap {
            // Save a clean non-edge return coordinate on the SAME monitor so "变回汉堡" lands safely inside it.
            let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
            let win_size = self.pet_window_logical_size();
            let burger_size = self.pet_logical_size();
            let work = if pet_hwnd != 0 {
                get_monitor_work_area_at_window_center(pet_hwnd)
                    .unwrap_or_else(|_| self.current_work_area())
            } else {
                self.current_work_area()
            };
            let (cur_px, cur_py, _, _) = get_window_physical_rect(pet_hwnd)
                .unwrap_or((work.left + 120, work.top + 120, win_size, win_size));
            let (_, (safe_px, safe_py)) = evaluate_edge_snap_zone_physical(
                work,
                cur_px,
                cur_py,
                win_size,
                burger_size,
                None,
            );
            let scale = work.scale();
            let safe_x = (safe_px as f64) / scale;
            let safe_y = (safe_py as f64) / scale;
            if let Ok(mut cfg) = self.config.lock() {
                cfg.pet.x = safe_x;
                cfg.pet.y = safe_y;
            }
            if let Ok(mut rt) = self.runtime.lock() {
                rt.last_x = safe_x;
                rt.last_y = safe_y;
            }
            self.persist_config();

            if let Ok(mut p) = self.onboarding_progress.lock() {
                p.morphed = true;
                let progress = p.clone();
                drop(p);
                self.bus.broadcast(AppEvent::OnboardingInteraction {
                    action: "morph".to_string(),
                    progress,
                });
            }

            // Dock onto the exact monitor where the pet snapped!
            self.dock_pet_to_edge_on_monitor(app, work, edge, ratio, false);
            return;
        }

        let current_form = self.form.lock().map(|f| *f).unwrap_or(PetForm::Full);
        if current_form != PetForm::Full && !self.docked.lock().map(|b| *b).unwrap_or(false) {
            if let Ok(mut f) = self.form.lock() {
                *f = PetForm::Full;
            }
            self.bus.broadcast(AppEvent::PetFormRequested {
                form: PetForm::Full,
                anchor_x: None,
                anchor_y: None,
            });
        }

        self.persist_config();
        self.persist_runtime();
    }

    pub fn toggle_island_or_dock(self: &Arc<Self>, app: &AppHandle) {
        let is_open = self.island_open.lock().map(|b| *b).unwrap_or(false);
        if is_open {
            self.collapse_island_to_capsule(app);
            return;
        }
        if self.fullscreen_hidden.load(Ordering::SeqCst) {
            return;
        }
        let docked = self.docked.lock().map(|b| *b).unwrap_or(false);
        if docked || self.is_coexistence_mode() {
            self.expand_island(app);
            return;
        }
        // Explicit Alt+Space / tray request while in floating pet mode -> dock to top edge of pet's monitor and open.
        let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
        let work = if pet_hwnd != 0 {
            get_monitor_work_area_at_window_center(pet_hwnd)
                .unwrap_or_else(|_| self.current_work_area())
        } else {
            self.current_work_area()
        };
        let ratio = if let Ok((px, _, pw, _)) = get_window_physical_rect(pet_hwnd) {
            let cx = (px + pw / 2 - work.left) as f64;
            (cx / (work.width() as f64)).clamp(0.08, 0.92)
        } else {
            0.5
        };
        self.dock_pet_to_edge_on_monitor(app, work, DockEdge::Top, ratio, true);
    }

    pub fn set_coexistence_mode(self: &Arc<Self>, app: &AppHandle, enabled: bool) {
        let snapshot_cfg = if let Ok(mut cfg) = self.config.lock() {
            cfg.general.coexistence_mode = enabled;
            Some(cfg.clone())
        } else {
            None
        };
        self.persist_config();
        if let Some(cfg) = snapshot_cfg {
            self.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
        }

        if enabled {
            // Show both floating pet and docked edge capsule independently.
            let pet_hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
            let win_size = self.pet_window_logical_size();
            let burger_size = self.pet_logical_size();
            let (px, py) = self
                .config
                .lock()
                .map(|c| (c.pet.x, c.pet.y))
                .unwrap_or((120.0, 120.0));
            let (_, (safe_x, safe_y)) =
                evaluate_edge_snap_zone(pet_hwnd, px, py, win_size, burger_size, None);
            if pet_hwnd != 0 {
                self.apply_orbit_hit_test_config(pet_hwnd);
                let _ = set_pet_logical_size_noactivate(pet_hwnd, win_size);
                let _ = move_pet_window_noactivate(pet_hwnd, safe_x, safe_y, burger_size);
                if self.pet_visible.lock().map(|b| *b).unwrap_or(true) {
                    self.pet_auto_hidden.store(false, Ordering::SeqCst);
                    let _ = show_pet_window_noactivate(pet_hwnd);
                    let _ = set_pet_topmost_noactivate(pet_hwnd);
                }
            }
            if let Ok(mut f) = self.form.lock() {
                *f = PetForm::Full;
            }
            self.bus.broadcast(AppEvent::PetFormRequested {
                form: PetForm::Full,
                anchor_x: None,
                anchor_y: None,
            });
            let edge = self
                .dock_edge
                .lock()
                .map(|e| *e)
                .unwrap_or(DockEdge::Top);
            let ratio = self.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
            let open_now = self.island_open.lock().map(|b| *b).unwrap_or(false);
            self.dock_pet_to_edge(app, edge, ratio, open_now);
        } else {
            // Single-form mode: return cleanly to floating pet and hide the docked island.
            self.undock_to_pet_physical(app, None);
        }
    }

    pub fn toggle_pet_visibility(self: &Arc<Self>, app: &AppHandle) {
        self.close_pet_menu(app);
        self.hover_hide_pet_island(app, true);
        let next = !self.pet_visible.lock().map(|b| *b).unwrap_or(true);
        if let Ok(mut v) = self.pet_visible.lock() {
            *v = next;
        }
        self.persist_runtime();

        let docked = self.docked.lock().map(|b| *b).unwrap_or(false);
        let coexist = self.is_coexistence_mode();

        if coexist || !docked {
            self.pet_auto_hidden.store(false, Ordering::SeqCst);
            if let Some(pet) = app.get_webview_window("pet") {
                let hwnd = self.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
                if next {
                    let _ = pet.show();
                    let _ = show_pet_window_noactivate(hwnd);
                    let _ = set_pet_topmost_noactivate(hwnd);
                } else {
                    if hwnd != 0 {
                        let _ = hide_window_raw(hwnd);
                    }
                    let _ = pet.hide();
                }
            }
        }
        if docked {
            if let Some(island) = app.get_webview_window("island") {
                let island_hwnd = self.island_hwnd.lock().map(|h| *h).unwrap_or(0);
                if next {
                    if island_hwnd != 0 {
                        let _ = show_island_window_noactivate(island_hwnd);
                    } else {
                        let _ = island.show();
                    }
                } else {
                    if island_hwnd != 0 {
                        let _ = hide_window_raw(island_hwnd);
                    }
                    let _ = island.hide();
                }
            }
        }
        self.bus
            .broadcast(AppEvent::PetVisibilityChanged { visible: next });
    }

    pub fn quit_app(self: &Arc<Self>, app: &AppHandle) {
        if self.quitting.swap(true, Ordering::SeqCst) {
            return;
        }
        self.close_pet_menu(app);
        self.hover_hide_pet_island(app, true);
        let tb_hwnd = self.taskbar_battery_hwnd.lock().map(|h| *h).unwrap_or(0);
        if tb_hwnd != 0 {
            let _ = hide_window_raw(tb_hwnd);
        }
        if let Some(win) = app.get_webview_window("onboarding") {
            let _ = win.hide();
        }
        if let Ok(mut reg) = self.registry.lock() {
            reg.shutdown_all();
        }
        self.persist_config();
        self.persist_runtime();

        let pet_shown = self.pet_visible.lock().map(|b| *b).unwrap_or(true)
            && (!self.docked.lock().map(|b| *b).unwrap_or(false) || self.is_coexistence_mode());

        if pet_shown {
            self.module_ctx.trigger_transient_mood("powering-down");
            let app_c = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                app_c.exit(0);
            });
        } else {
            app.exit(0);
        }
    }
}

#[allow(dead_code)]
fn _keep_open_dims_referenced() -> (f64, f64) {
    (ISLAND_OPEN_W, ISLAND_OPEN_H)
}

/// Computes the target OLED pixel-shift offset `(dx, dy)` in physical pixels along the free axis.
pub fn compute_oled_shift(enabled: bool, edge: DockEdge, elapsed_secs: u64) -> (i32, i32) {
    const MAX_SHIFT: i32 = 3;
    const STEP_SECS: u64 = 45;
    if !enabled {
        return (0, 0);
    }
    let period = (MAX_SHIFT as u64) * 4;
    let step = elapsed_secs / STEP_SECS;
    let phase = (step % period) as i32;
    let px = if phase <= MAX_SHIFT {
        phase
    } else if phase <= MAX_SHIFT * 3 {
        MAX_SHIFT * 2 - phase
    } else {
        phase - period as i32
    };
    match edge {
        DockEdge::Top | DockEdge::Bottom => (px, 0),
        DockEdge::Left | DockEdge::Right => (0, px),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oled_shift_walks_free_axis_smoothly_and_cycles() {
        assert_eq!(compute_oled_shift(false, DockEdge::Top, 90), (0, 0));
        let mut prev = compute_oled_shift(true, DockEdge::Top, 0).0;
        assert_eq!(prev, 0);
        let mut min_x = prev;
        let mut max_x = prev;
        for step in 1..=12 {
            let (dx, dy) = compute_oled_shift(true, DockEdge::Top, step * 45);
            assert_eq!(dy, 0);
            assert_eq!((dx - prev).abs(), 1);
            min_x = min_x.min(dx);
            max_x = max_x.max(dx);
            prev = dx;
        }
        assert_eq!((min_x, max_x), (-3, 3));
        assert_eq!(prev, 0);
        assert_eq!(compute_oled_shift(true, DockEdge::Left, 3 * 45), (0, 3));
        assert_eq!(compute_oled_shift(true, DockEdge::Right, 9 * 45), (0, -3));
    }
}

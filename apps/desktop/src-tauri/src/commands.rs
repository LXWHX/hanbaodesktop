use crate::state::AppState;
use hanbao_core::{
    normalize_hex_color, AiQuotaAccountDto, AiQuotaDiscoveredDto, AppEvent, AppEventEnvelope,
    AppSnapshot, AvoidAppEntry, BatteryResidentLocation, BatteryResidentStyle,
    ClipboardShelfLayout, DockEdge, IslandLayoutMode, IslandPanelStyle, MascotCapsulePosition,
    ModuleConfig, ALLOWED_PALETTES,
};
use hanbao_platform::{
    is_taskbar_light_theme, set_island_input_focus, shell_open_path,
    shell_reveal_path,
};
use serde::Serialize;
use std::sync::Arc;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, WebviewWindow};

#[derive(Debug, Clone, Copy, Serialize)]
pub struct AppCapabilities {
    pub has_pet_window: bool,
    pub has_pro_pet: bool,
    pub has_pet_game: bool,
    pub has_wardrobe: bool,
    pub has_social: bool,
    pub distribution: &'static str,
}

#[tauri::command]
pub fn get_app_capabilities(caps: State<'_, crate::extension::ProCapabilities>) -> AppCapabilities {
    AppCapabilities {
        has_pet_window: cfg!(feature = "pet-window"),
        has_pro_pet: caps.has_pro_pet,
        has_pet_game: caps.has_pet_game,
        has_wardrobe: caps.has_wardrobe,
        has_social: caps.has_social,
        distribution: caps.distribution,
    }
}

#[tauri::command]
pub fn subscribe_events(
    window: WebviewWindow,
    on_event: Channel<AppEventEnvelope>,
    state: State<'_, Arc<AppState>>,
) -> Result<AppSnapshot, String> {
    let label = window.label().to_string();
    state.bus.register_channel(label.clone(), on_event);
    if label == "taskbar-battery" {
        let is_light = is_taskbar_light_theme();
        state
            .taskbar_is_light
            .store(is_light, std::sync::atomic::Ordering::Relaxed);
        state.bus.send_to(
            "taskbar-battery",
            AppEvent::TaskbarThemeChanged { dark: !is_light },
        );
    }
    Ok(state.snapshot())
}

#[tauri::command]
pub fn get_snapshot(state: State<'_, Arc<AppState>>) -> Result<AppSnapshot, String> {
    Ok(state.snapshot())
}

#[tauri::command]
pub fn begin_island_drag(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.begin_island_drag(&app);
    Ok(())
}

#[tauri::command]
pub fn expand_island(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.expand_island(&app);
    Ok(())
}

#[tauri::command]
pub fn collapse_island(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.collapse_island_to_capsule(&app);
    Ok(())
}

#[tauri::command]
pub fn island_collapsed(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.finish_collapse_to_capsule(&app);
    Ok(())
}

#[tauri::command]
pub fn set_island_input_active(active: bool, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let hwnd = state.island_hwnd.lock().map(|h| *h).unwrap_or(0);
    if hwnd != 0 {
        let _ = set_island_input_focus(hwnd, active);
    }
    Ok(())
}

#[tauri::command]
pub fn toggle_island(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.toggle_island_or_dock(&app);
    Ok(())
}

#[tauri::command]
pub async fn set_module_enabled(
    module_id: String,
    enabled: bool,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    {
        let mut reg = state
            .registry
            .lock()
            .map_err(|_| "registry lock poisoned".to_string())?;
        reg.set_enabled(&module_id, enabled)
            .map_err(|e| e.to_string())?;
        let exported = reg.export_configs();
        if let Ok(mut cfg) = state.config.lock() {
            cfg.modules = exported;
        }
    }
    state.persist_config();
    if module_id == "wireless-battery" {
        state.sync_taskbar_battery_window();
    } else if module_id == "media-smtc" {
        if !enabled {
            state
                .lyrics_overlay_has_content
                .store(false, std::sync::atomic::Ordering::SeqCst);
        }
        state.sync_lyrics_overlay_window(&app);
        state.sync_tray_checks();
    }
    Ok(())
}

#[tauri::command]
pub fn set_palette(palette: String, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    if !ALLOWED_PALETTES.contains(&palette.as_str()) {
        return Err(format!("unsupported palette: {}", palette));
    }
    if let Ok(mut cfg) = state.config.lock() {
        cfg.pet.palette = palette.clone();
    }
    state.persist_config();
    state
        .bus
        .broadcast(AppEvent::PetPaletteChanged { palette });
    Ok(())
}

#[tauri::command]
pub fn set_island_layout(
    layout: IslandLayoutMode,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let snapshot_cfg = if let Ok(mut cfg) = state.config.lock() {
        cfg.general.island_layout = layout;
        Some(cfg.clone())
    } else {
        None
    };
    state.persist_config();
    state.sync_tray_checks();
    if let Some(cfg) = snapshot_cfg {
        state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
    }
    Ok(())
}

#[tauri::command]
pub fn set_autostart(
    enabled: bool,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.sync_autostart(enabled)?;

    let snapshot_cfg = if let Ok(mut cfg) = state.config.lock() {
        cfg.general.autostart = enabled;
        Some(cfg.clone())
    } else {
        None
    };
    state.persist_config();
    state.sync_tray_checks();
    if let Some(cfg) = snapshot_cfg {
        state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
    }
    Ok(())
}

#[tauri::command]
pub fn complete_onboarding(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let updated = if let Ok(mut cfg) = state.config.lock() {
        cfg.onboarding_completed = true;
        Some(cfg.clone())
    } else {
        None
    };
    state.persist_config();
    if let Some(cfg) = updated {
        state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
    }
    if let Some(win) = app.get_webview_window("onboarding") {
        let _ = win.hide();
    }
    state.collapse_island_to_capsule(&app);
    Ok(())
}

#[tauri::command]
pub fn hide_onboarding(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("onboarding") {
        let _ = win.hide();
    }
    state.collapse_island_to_capsule(&app);
    Ok(())
}

#[tauri::command]
pub fn open_onboarding(
    step: Option<u8>,
    section: Option<String>,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.open_onboarding_window_at(&app, step, section);
    Ok(())
}

#[tauri::command]
pub fn weather_set_city(city: String, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let trimmed = city.trim().to_string();
    let settings = serde_json::json!({ "city": trimmed });
    if let Ok(mut reg) = state.registry.lock() {
        let _ = reg.update_settings("weather", settings.clone());
        let exported = reg.export_configs();
        if let Ok(mut cfg) = state.config.lock() {
            cfg.modules = exported;
        }
    } else if let Ok(mut cfg) = state.config.lock() {
        let entry = cfg
            .modules
            .entry("weather".to_string())
            .or_insert_with(ModuleConfig::default);
        entry.settings = settings;
    }
    state.persist_config();
    state.weather_mod.set_city(trimmed);
    Ok(())
}

#[tauri::command]
pub fn weather_refresh(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.weather_mod.trigger_refresh();
    Ok(())
}

#[tauri::command]
pub fn clipboard_search(query: String, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state
        .clipboard_mod
        .set_search_query(&state.module_ctx, query);
    Ok(())
}

#[tauri::command]
pub fn clipboard_copy_item(id: i64, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.clipboard_mod.copy_clip_item(&state.module_ctx, id)
}

#[tauri::command]
pub fn clipboard_toggle_pin(id: i64, state: State<'_, Arc<AppState>>) -> Result<bool, String> {
    state.clipboard_mod.toggle_pin(&state.module_ctx, id)
}

#[tauri::command]
pub fn clipboard_delete_item(id: i64, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.clipboard_mod.delete_clip(&state.module_ctx, id)
}

#[tauri::command]
pub fn clipboard_clear_recent(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.clipboard_mod.clear_recent(&state.module_ctx)
}

#[tauri::command]
pub fn shelf_add_paths(paths: Vec<String>, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.clipboard_mod.add_shelf_paths(&state.module_ctx, paths)
}

#[tauri::command]
pub fn shelf_remove_item(id: i64, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state
        .clipboard_mod
        .remove_shelf_item(&state.module_ctx, id)
}

#[tauri::command]
pub fn shelf_reorder(ids: Vec<i64>, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state
        .clipboard_mod
        .reorder_shelf(&state.module_ctx, ids)
}

#[tauri::command]
pub async fn shelf_start_drag(paths: Vec<String>) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || hanbao_platform::start_files_drag_copy(&paths))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn shelf_open_item(path: String) -> Result<(), String> {
    shell_open_path(&path)
}

#[tauri::command]
pub fn shelf_reveal_item(path: String) -> Result<(), String> {
    shell_reveal_path(&path)
}

#[tauri::command]
pub fn shelf_clear_all(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.clipboard_mod.clear_shelf(&state.module_ctx)
}

#[tauri::command]
pub async fn clipboard_ocr_item(
    id: i64,
    state: State<'_, Arc<AppState>>,
) -> Result<hanbao_modules::shelf_tools::ShelfSmartResult, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || state.clipboard_mod.ocr_clip_item(&state.module_ctx, id))
        .await
        .map_err(|e| format!("OCR 任务异常: {e}"))?
}

#[tauri::command]
pub async fn shelf_smart_read(
    path: String,
    copy_to_clipboard: Option<bool>,
) -> Result<hanbao_modules::shelf_tools::ShelfSmartResult, String> {
    tokio::task::spawn_blocking(move || {
        let res = hanbao_modules::shelf_tools::smart_read_file(std::path::Path::new(&path))?;
        if copy_to_clipboard.unwrap_or(false) {
            let _ = hanbao_modules::clipboard_shelf_mod::write_text_to_clipboard(&res.text);
        }
        Ok(res)
    })
    .await
    .map_err(|e| format!("智能识别任务异常: {e}"))?
}

#[tauri::command]
pub async fn shelf_batch_tool(
    op: hanbao_modules::shelf_tools::ShelfToolOp,
    paths: Vec<String>,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<String>, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let path_bufs: Vec<std::path::PathBuf> =
            paths.into_iter().map(std::path::PathBuf::from).collect();
        let exported = hanbao_modules::shelf_tools::run_shelf_tool(op, &path_bufs)?;
        let out_strs: Vec<String> = exported
            .iter()
            .filter_map(|p| p.to_str().map(str::to_string))
            .collect();
        if !out_strs.is_empty() {
            let _ = state
                .clipboard_mod
                .add_shelf_paths(&state.module_ctx, out_strs.clone());
        }
        Ok(out_strs)
    })
    .await
    .map_err(|e| format!("批处理任务异常: {e}"))?
}

#[tauri::command]
pub fn pomodoro_action(
    action: String,
    focus_mins: Option<u32>,
    break_mins: Option<u32>,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state
        .pomodoro_mod
        .apply_action(&state.module_ctx, &action, focus_mins, break_mins)?;
    if action == "set_durations" {
        let settings = serde_json::json!({
            "focus_minutes": focus_mins.unwrap_or(25),
            "break_minutes": break_mins.unwrap_or(5),
        });
        if let Ok(mut reg) = state.registry.lock() {
            let _ = reg.update_settings("pomodoro-focus", settings);
            let exported = reg.export_configs();
            if let Ok(mut cfg) = state.config.lock() {
                cfg.modules = exported;
            }
        }
        state.persist_config();
    }
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn health_action(
    action: String,
    water_mins: Option<u32>,
    sedentary_mins: Option<u32>,
    water_goal_ml: Option<u32>,
    water_serving_ml: Option<u32>,
    water_remind_enabled: Option<bool>,
    sedentary_remind_enabled: Option<bool>,
    remind_start_hour: Option<u32>,
    remind_end_hour: Option<u32>,
    lunch_rest_enabled: Option<bool>,
    lunch_start_min: Option<u32>,
    lunch_end_min: Option<u32>,
    remind_sound_enabled: Option<bool>,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.health_mod.apply_action(
        &state.module_ctx,
        &action,
        water_mins,
        sedentary_mins,
        water_goal_ml,
        water_serving_ml,
        water_remind_enabled,
        sedentary_remind_enabled,
        remind_start_hour,
        remind_end_hour,
        lunch_rest_enabled,
        lunch_start_min,
        lunch_end_min,
    )?;
    if let Some(snd) = remind_sound_enabled {
        state
            .health_mod
            .set_remind_sound_enabled(&state.module_ctx, snd)?;
    }
    if action == "set_settings" || action == "set_durations" || remind_sound_enabled.is_some() {
        let settings = state.health_mod.export_settings_json();
        let snapshot_cfg = if let Ok(mut reg) = state.registry.lock() {
            let _ = reg.update_settings("health-reminder", settings);
            let exported = reg.export_configs();
            if let Ok(mut cfg) = state.config.lock() {
                cfg.modules = exported;
                Some(cfg.clone())
            } else {
                None
            }
        } else {
            None
        };
        state.persist_config();
        if let Some(cfg) = snapshot_cfg {
            state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
        }
    }
    Ok(())
}

#[tauri::command]
pub fn update_general_settings(
    patch: serde_json::Value,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let mut capture_changed = false;
    let mut avoid_changed = false;
    let mut oled_disabled = false;
    let mut passthrough_changed = false;
    let mut mcp_changed = false;

    let snapshot_cfg = if let Ok(mut cfg) = state.config.lock() {
        let g = &mut cfg.general;
        if let Some(v) = patch.get("clock_12h").and_then(|x| x.as_bool()) {
            g.clock_12h = v;
        }
        if let Some(v) = patch.get("clock_seconds").and_then(|x| x.as_bool()) {
            g.clock_seconds = v;
        }
        if let Some(v) = patch.get("show_date_in_capsule").and_then(|x| x.as_bool()) {
            g.show_date_in_capsule = v;
        }
        if let Some(v) = patch.get("show_mascot_in_capsule").and_then(|x| x.as_bool()) {
            g.show_mascot_in_capsule = v;
        }
        if let Some(val) = patch.get("mascot_capsule_position") {
            if let Ok(parsed) = serde_json::from_value::<MascotCapsulePosition>(val.clone()) {
                g.mascot_capsule_position = parsed;
            }
        }
        if let Some(val) = patch.get("clipboard_shelf_layout") {
            if let Ok(parsed) = serde_json::from_value::<ClipboardShelfLayout>(val.clone()) {
                g.clipboard_shelf_layout = parsed;
            }
        }
        if let Some(v) = patch.get("minimal_capsule").and_then(|x| x.as_bool()) {
            g.minimal_capsule = v;
        }
        if let Some(v) = patch.get("show_page_shortcuts").and_then(|x| x.as_bool()) {
            g.show_page_shortcuts = v;
        }
        if let Some(v) = patch.get("hide_page_arrows").and_then(|x| x.as_bool()) {
            g.hide_page_arrows = v;
        }
        if let Some(arr) = patch.get("capsule_hidden_modules").and_then(|x| x.as_array()) {
            g.capsule_hidden_modules = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
        }
        if let Some(arr) = patch.get("page_order").and_then(|x| x.as_array()) {
            let next: Vec<String> = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
            if !next.is_empty() {
                g.page_order = next;
            }
        }
        if let Some(v) = patch.get("hide_from_capture").and_then(|x| x.as_bool()) {
            g.hide_from_capture = v;
            capture_changed = true;
        }
        if let Some(v) = patch.get("auto_avoid").and_then(|x| x.as_bool()) {
            g.auto_avoid = v;
            avoid_changed = true;
        }
        if let Some(v) = patch.get("avoid_browsers").and_then(|x| x.as_bool()) {
            g.avoid_browsers = v;
            avoid_changed = true;
        }
        if let Some(v) = patch.get("avoid_fullscreen").and_then(|x| x.as_bool()) {
            g.avoid_fullscreen = v;
            avoid_changed = true;
        }
        if let Some(arr) = patch.get("avoid_apps") {
            if let Ok(parsed) = serde_json::from_value::<Vec<AvoidAppEntry>>(arr.clone()) {
                g.avoid_apps = parsed;
                avoid_changed = true;
            }
        }
        if let Some(v) = patch.get("oled_pixel_shift").and_then(|x| x.as_bool()) {
            g.oled_pixel_shift = v;
            if !v {
                oled_disabled = true;
            }
        }
        if let Some(arr) = patch.get("hidden_sidebar_modules").and_then(|x| x.as_array()) {
            g.hidden_sidebar_modules = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
        }
        if let Some(style_val) = patch.get("perf_bar_style") {
            if let Ok(parsed) = serde_json::from_value::<hanbao_core::PerfBarStyle>(style_val.clone()) {
                g.perf_bar_style = parsed;
            }
        }
        if let Some(arr) = patch.get("perf_custom_metrics").and_then(|x| x.as_array()) {
            g.perf_custom_metrics = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
        }
        if let Some(arr) = patch.get("perf_metric_order").and_then(|x| x.as_array()) {
            g.perf_metric_order = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
        }
        if let Some(v) = patch
            .get("mouse_passthrough_enabled")
            .and_then(|x| x.as_bool())
        {
            g.mouse_passthrough_enabled = v;
            passthrough_changed = true;
        }
        if let Some(v) = patch.get("mouse_passthrough_key").and_then(|x| x.as_str()) {
            g.mouse_passthrough_key = hanbao_core::normalize_passthrough_key(v);
            passthrough_changed = true;
        }
        if let Some(v) = patch
            .get("fullscreen_game_guard")
            .and_then(|x| x.as_bool())
        {
            g.fullscreen_game_guard = v;
            avoid_changed = true;
        }
        if let Some(v) = patch.get("hover_open_module").and_then(|x| x.as_bool()) {
            g.hover_open_module = v;
        }
        if let Some(v) = patch.get("hover_page_nav").and_then(|x| x.as_bool()) {
            g.hover_page_nav = v;
        }
        if let Some(v) = patch.get("caps_lock_hud").and_then(|x| x.as_bool()) {
            g.caps_lock_hud = v;
        }
        if let Some(v) = patch.get("input_language_hud").and_then(|x| x.as_bool()) {
            g.input_language_hud = v;
        }
        if let Some(v) = patch.get("mcp_enabled").and_then(|x| x.as_bool()) {
            if g.mcp_enabled != v {
                g.mcp_enabled = v;
                mcp_changed = true;
            }
        }
        if let Some(v) = patch.get("update_feed_url").and_then(|x| x.as_str()) {
            g.update_feed_url = v.trim().to_string();
        }
        if let Some(v) = patch.get("click_to_expand").and_then(|x| x.as_bool()) {
            g.click_to_expand = v;
        }
        if let Some(v) = patch.get("minimal_hover_wide").and_then(|x| x.as_bool()) {
            g.minimal_hover_wide = v;
            passthrough_changed = true;
        }
        if let Some(v) = patch.get("follow_mouse_display").and_then(|x| x.as_bool()) {
            g.follow_mouse_display = v;
        }
        if let Some(v) = patch.get("clock_timezone").and_then(|x| x.as_str()) {
            g.clock_timezone = v.trim().to_string();
        }
        if let Some(arr) = patch.get("perf_ring_metrics").and_then(|x| x.as_array()) {
            g.perf_ring_metrics = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
        }
        if let Some(v) = patch.get("edge_glow_enabled").and_then(|x| x.as_bool()) {
            g.edge_glow_enabled = v;
        }
        if let Some(v) = patch
            .get("notification_duration_secs")
            .and_then(|x| x.as_u64())
        {
            g.notification_duration_secs = (v as u8).clamp(4, 12);
        }
        if let Some(layout_val) = patch.get("island_layout") {
            if let Ok(parsed) = serde_json::from_value::<IslandLayoutMode>(layout_val.clone()) {
                g.island_layout = parsed;
            }
        }
        if let Some(style_val) = patch.get("island_panel_style") {
            if let Ok(parsed) = serde_json::from_value::<IslandPanelStyle>(style_val.clone()) {
                g.island_panel_style = parsed;
            }
        }
        cfg.sanitize();
        Some(cfg.clone())
    } else {
        None
    };
    state.persist_config();
    state.sync_tray_checks();
    if capture_changed {
        state.apply_capture_exclusion();
    }
    if avoid_changed {
        state.evaluate_auto_avoid();
    }
    if oled_disabled {
        state.tick_oled_shift(0);
    }
    if passthrough_changed {
        state.sync_mouse_passthrough();
    }
    if mcp_changed {
        state.sync_mcp_bridge();
    }
    if let Some(cfg) = snapshot_cfg {
        state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
    }
    Ok(())
}

#[tauri::command]
pub fn mcp_get_client_config(format: String) -> String {
    crate::mcp::client_config_snippet(format.eq_ignore_ascii_case("toml") || format.eq_ignore_ascii_case("codex"))
}

#[tauri::command]
pub fn list_running_apps() -> Result<Vec<AvoidAppEntry>, String> {
    Ok(hanbao_platform::list_running_window_apps_with_pfn()
        .into_iter()
        .map(|(process_name, display_name, package_family_name)| AvoidAppEntry {
            process_name,
            display_name,
            package_family_name,
        })
        .collect())
}

#[tauri::command]
pub fn set_dock_position(
    edge: DockEdge,
    ratio: f64,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let clamped_ratio = ratio.clamp(0.05, 0.95);
    let is_docked = state.docked.lock().map(|b| *b).unwrap_or(false);
    let coexist = state.is_coexistence_mode();
    if is_docked || coexist {
        let was_open = state.island_open.lock().map(|b| *b).unwrap_or(false);
        state.dock_pet_to_edge(&app, edge, clamped_ratio, was_open);
    } else {
        if let Ok(mut e) = state.dock_edge.lock() {
            *e = edge;
        }
        if let Ok(mut r) = state.dock_ratio.lock() {
            *r = clamped_ratio;
        }
        state.persist_runtime();
        state.bus.broadcast(AppEvent::DockStateChanged {
            docked: false,
            edge,
            ratio: clamped_ratio,
            open: false,
            capsule_x: None,
            capsule_y: None,
            pet_anchored: false,
            focus_module_id: None,
        });
    }
    Ok(())
}

#[tauri::command]
pub async fn set_module_settings(
    module_id: String,
    settings: serde_json::Value,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let snapshot_cfg = {
        let mut reg = state
            .registry
            .lock()
            .map_err(|_| "registry lock poisoned".to_string())?;
        let was_running = reg.is_running(&module_id);
        reg.update_settings(&module_id, settings.clone())
            .map_err(|e| e.to_string())?;
        if module_id == "media-smtc" {
            state.media_smtc_mod.apply_settings(&settings);
        } else if was_running {
            let _ = reg.disable(&module_id);
            let _ = reg.enable(&module_id);
        }
        let exported = reg.export_configs();
        if let Ok(mut cfg) = state.config.lock() {
            cfg.modules = exported;
            Some(cfg.clone())
        } else {
            None
        }
    };
    state.persist_config();
    if module_id == "media-smtc" {
        state.sync_lyrics_overlay_window(&app);
    }
    state.sync_tray_checks();
    if let Some(cfg) = snapshot_cfg {
        state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
    }
    Ok(())
}

#[tauri::command]
pub fn open_data_dir(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let dir = state.storage.dir().to_string_lossy().to_string();
    shell_open_path(&dir)
}

#[tauri::command]
pub fn update_battery_widget_config(
    patch: serde_json::Value,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let snapshot_cfg = if let Ok(mut cfg) = state.config.lock() {
        let bw = &mut cfg.battery_widget;
        if let Some(loc_val) = patch.get("location") {
            if let Ok(loc) = serde_json::from_value::<BatteryResidentLocation>(loc_val.clone()) {
                bw.location = loc;
            }
        }
        if let Some(style_val) = patch.get("style") {
            if let Ok(st) = serde_json::from_value::<BatteryResidentStyle>(style_val.clone()) {
                bw.style = st;
            }
        }
        if let Some(arr) = patch.get("pinned_device_ids").and_then(|x| x.as_array()) {
            bw.pinned_device_ids = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
        }
        if let Some(thr) = patch.get("low_battery_threshold").and_then(|x| x.as_u64()) {
            bw.low_battery_threshold = thr.clamp(5, 50) as u8;
        }
        if let Some(show_pct) = patch.get("taskbar_show_percent").and_then(|x| x.as_bool()) {
            bw.taskbar_show_percent = show_pct;
        }
        if let Some(colors_obj) = patch.get("device_colors").and_then(|x| x.as_object()) {
            for (dev_id, val) in colors_obj {
                if val.is_null() {
                    bw.device_colors.remove(dev_id);
                } else if let Some(s) = val.as_str() {
                    if s.trim().is_empty() {
                        bw.device_colors.remove(dev_id);
                    } else if let Some(norm) = normalize_hex_color(s) {
                        bw.device_colors.insert(dev_id.clone(), norm);
                    }
                }
            }
        }
        cfg.sanitize();
        state
            .battery_mod
            .set_low_threshold(cfg.battery_widget.low_battery_threshold);
        Some(cfg.clone())
    } else {
        None
    };
    state.persist_config();
    state.sync_taskbar_battery_window();
    if let Some(cfg) = snapshot_cfg {
        state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
    }
    Ok(())
}

#[tauri::command]
pub fn wireless_battery_refresh(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.battery_mod.trigger_refresh();
    Ok(())
}

#[tauri::command]
pub fn resize_taskbar_battery(
    width: f64,
    height: f64,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let w = width.clamp(32.0, 640.0);
    let h = height.clamp(24.0, 44.0);
    if let Ok(mut slot) = state.taskbar_battery_size.lock() {
        *slot = (w, h);
    }
    state.sync_taskbar_battery_window();
    Ok(())
}

#[tauri::command]
pub fn open_battery_island(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let docked = state.docked.lock().map(|b| *b).unwrap_or(false);
    let coexist = state.is_coexistence_mode();
    if docked || coexist {
        state.expand_island(&app);
    } else {
        state.open_onboarding_window_at(&app, None, Some("wireless-battery".to_string()));
    }
    Ok(())
}

#[tauri::command]
pub fn resize_island_capsule(
    horiz_vis_w: f64,
    vert_vis_h: f64,
    horiz_vis_h: Option<f64>,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.set_capsule_vis_dims(horiz_vis_w, vert_vis_h, horiz_vis_h);
    Ok(())
}

#[tauri::command]
pub fn set_last_island_page(
    module_id: String,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let trimmed = module_id.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let changed = if let Ok(mut slot) = state.last_island_page.lock() {
        if slot.as_deref() == Some(trimmed) {
            false
        } else {
            *slot = Some(trimmed.to_string());
            true
        }
    } else {
        false
    };
    if changed {
        state.persist_runtime();
    }
    Ok(())
}

#[tauri::command]
pub fn ai_quota_refresh(
    account_id: Option<String>,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.ai_quota_mod.trigger_refresh(&state.module_ctx, account_id);
    Ok(())
}

#[tauri::command]
pub async fn ai_quota_discover(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<AiQuotaDiscoveredDto>, String> {
    let mod_ref = state.ai_quota_mod.clone();
    tokio::task::spawn_blocking(move || mod_ref.discover_local())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn ai_quota_add_account(
    input: serde_json::Value,
    state: State<'_, Arc<AppState>>,
) -> Result<AiQuotaAccountDto, String> {
    let mod_ref = state.ai_quota_mod.clone();
    let ctx = state.module_ctx.clone();
    tokio::task::spawn_blocking(move || mod_ref.add_account(&ctx, input))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn ai_quota_start_oauth(
    provider: String,
    alias: Option<String>,
    state: State<'_, Arc<AppState>>,
) -> Result<String, String> {
    let mod_ref = state.ai_quota_mod.clone();
    let ctx = state.module_ctx.clone();
    let dto = tokio::task::spawn_blocking(move || mod_ref.start_oauth_blocking(&ctx, &provider, alias))
        .await
        .map_err(|e| e.to_string())??;
    Ok(dto.id)
}

#[tauri::command]
pub fn ai_quota_install_claude_hook(
    config_dir: Option<String>,
    state: State<'_, Arc<AppState>>,
) -> Result<String, String> {
    state.ai_quota_mod.install_claude_hook(config_dir.as_deref())
}

#[tauri::command]
pub fn ai_quota_update_account(
    id: String,
    patch: serde_json::Value,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state
        .ai_quota_mod
        .update_account(&state.module_ctx, &id, patch)
}

#[tauri::command]
pub fn ai_quota_remove_account(
    id: String,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.ai_quota_mod.remove_account(&state.module_ctx, &id)
}

#[tauri::command]
pub fn ai_quota_reorder_accounts(
    ids: Vec<String>,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state
        .ai_quota_mod
        .reorder_accounts(&state.module_ctx, &ids)
}

#[tauri::command]
pub fn ai_quota_set_balance_decimals(
    decimals: Option<u8>,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state
        .ai_quota_mod
        .set_balance_decimals(&state.module_ctx, decimals)
}

#[tauri::command]
pub fn ai_quota_select_account(
    id: String,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.ai_quota_mod.select_account(&state.module_ctx, &id)
}

#[tauri::command]
pub fn ai_agent_hud_action(
    action: String,
    payload: Option<serde_json::Value>,
    state: State<'_, Arc<AppState>>,
) -> Result<serde_json::Value, String> {
    state.ai_agent_hud_mod.apply_action(
        &state.module_ctx,
        &action,
        payload.unwrap_or_else(|| serde_json::json!({})),
    )
}

#[tauri::command]
pub fn live_pay_action(
    patch: serde_json::Value,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let settings = state.live_pay_mod.apply_settings(&state.module_ctx, patch)?;
    let snapshot_cfg = if let Ok(mut reg) = state.registry.lock() {
        let _ = reg.update_settings("live-pay", settings);
        let exported = reg.export_configs();
        if let Ok(mut cfg) = state.config.lock() {
            cfg.modules = exported;
            Some(cfg.clone())
        } else {
            None
        }
    } else {
        None
    };
    state.persist_config();
    if let Some(cfg) = snapshot_cfg {
        state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
    }
    Ok(())
}

#[tauri::command]
pub fn input_status_action(
    patch: serde_json::Value,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let settings = state
        .input_status_mod
        .apply_settings(&state.module_ctx, patch)?;
    let snapshot_cfg = if let Ok(mut reg) = state.registry.lock() {
        let _ = reg.update_settings("input-status", settings);
        let exported = reg.export_configs();
        if let Ok(mut cfg) = state.config.lock() {
            cfg.modules = exported;
            Some(cfg.clone())
        } else {
            None
        }
    } else {
        None
    };
    state.persist_config();
    if let Some(cfg) = snapshot_cfg {
        state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
    }
    Ok(())
}

#[tauri::command]
pub fn word_cards_action(
    action: String,
    payload: Option<serde_json::Value>,
    state: State<'_, Arc<AppState>>,
) -> Result<serde_json::Value, String> {
    let (settings_changed, out) = state.word_cards_mod.apply_action(
        &state.module_ctx,
        &action,
        payload.unwrap_or_else(|| serde_json::json!({})),
    )?;
    if settings_changed {
        let settings = state.word_cards_mod.export_settings_json();
        let snapshot_cfg = if let Ok(mut reg) = state.registry.lock() {
            let _ = reg.update_settings("word-cards", settings);
            let exported = reg.export_configs();
            if let Ok(mut cfg) = state.config.lock() {
                cfg.modules = exported;
                Some(cfg.clone())
            } else {
                None
            }
        } else {
            None
        };
        state.persist_config();
        if let Some(cfg) = snapshot_cfg {
            state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
        }
    }
    Ok(out)
}

#[tauri::command]
pub async fn word_cards_lookup_example(
    word: String,
    lang: String,
    state: State<'_, Arc<AppState>>,
) -> Result<serde_json::Value, String> {
    let wc_mod = state.word_cards_mod.clone();
    let res = tokio::task::spawn_blocking(move || wc_mod.lookup_example_blocking(&word, &lang))
        .await
        .map_err(|e| format!("lookup task failed: {e}"))?;
    match res {
        Ok((example, example_cn)) => Ok(serde_json::json!({
            "example": example,
            "example_cn": example_cn,
        })),
        Err(_) => Ok(serde_json::json!({
            "example": "",
            "example_cn": "",
        })),
    }
}

fn tts_audio_cache(
) -> &'static std::sync::Mutex<(Vec<String>, std::collections::HashMap<String, String>)> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<(Vec<String>, std::collections::HashMap<String, String>)>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        std::sync::Mutex::new((Vec::new(), std::collections::HashMap::new()))
    })
}

#[tauri::command]
pub async fn word_cards_tts_audio(
    text: String,
    lang: String,
    accent: String,
) -> Result<String, String> {
    let clean = text.trim().to_string();
    if clean.is_empty() {
        return Err("empty text".to_string());
    }
    let lang_norm = if lang == "ja" { "ja" } else { "en" }.to_string();
    let accent_norm = if accent == "uk" { "uk" } else { "us" }.to_string();
    let cache_key = format!("{}:{}:{}", lang_norm, accent_norm, clean);

    if let Ok(guard) = tts_audio_cache().lock() {
        if let Some(cached) = guard.1.get(&cache_key) {
            return Ok(cached.clone());
        }
    }

    let data_url = tokio::task::spawn_blocking(move || -> Result<String, String> {
        use base64::Engine as _;
        let enc = hanbao_modules::winhttp::url_encode_component(&clean);
        let urls: Vec<String> = if lang_norm == "ja" {
            vec![
                format!("https://dict.youdao.com/dictvoice?audio={}&le=jap", enc),
                format!(
                    "https://fanyi.baidu.com/gettts?lan=jp&text={}&spd=3&source=web",
                    enc
                ),
            ]
        } else {
            let youdao_type = if accent_norm == "uk" { 1 } else { 2 };
            let baidu_lan = if accent_norm == "uk" { "uk" } else { "en" };
            vec![
                format!(
                    "https://dict.youdao.com/dictvoice?audio={}&type={}",
                    enc, youdao_type
                ),
                format!(
                    "https://fanyi.baidu.com/gettts?lan={}&text={}&spd=3&source=web",
                    baidu_lan, enc
                ),
            ]
        };

        let opts = hanbao_modules::winhttp::HttpRequestOptions {
            timeout_ms: 6000,
            max_bytes: 2 * 1024 * 1024,
            follow_redirects: true,
            bypass_proxy: false,
        };
        let headers = [("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")];

        for url in &urls {
            if let Ok(resp) =
                hanbao_modules::winhttp::request_bytes("GET", url, &headers, None, &opts)
            {
                if resp.status == 200 && resp.body.len() > 256 && !resp.body.starts_with(b"<") {
                    let b64 = base64::engine::general_purpose::STANDARD.encode(&resp.body);
                    return Ok(format!("data:audio/mpeg;base64,{}", b64));
                }
            }
        }
        Err("online tts unavailable".to_string())
    })
    .await
    .map_err(|e| format!("tts task failed: {e}"))??;

    if let Ok(mut guard) = tts_audio_cache().lock() {
        if !guard.1.contains_key(&cache_key) {
            if guard.0.len() >= 128 {
                let drop_count = guard.0.len() / 2;
                let drained: Vec<String> = guard.0.drain(..drop_count).collect();
                for old_key in drained {
                    guard.1.remove(&old_key);
                }
            }
            guard.0.push(cache_key.clone());
        }
        guard.1.insert(cache_key, data_url.clone());
    }

    Ok(data_url)
}

#[tauri::command]
pub fn check_for_updates(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        crate::updater::check_for_updates(st, false).await;
    });
    Ok(())
}

#[tauri::command]
pub fn download_and_install_update(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        crate::updater::download_and_install_update(app, st).await;
    });
    Ok(())
}

#[tauri::command]
pub fn media_control(
    action: String,
    value: Option<f64>,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.media_smtc_mod.control(action, value);
    Ok(())
}

#[tauri::command]
pub async fn media_activate_player(source_app: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || hanbao_platform::activate_player_window(&source_app))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn media_lyrics_set_offset(
    track_key: String,
    offset_ms: i32,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.media_smtc_mod.set_offset(track_key, offset_ms);
    Ok(())
}

#[tauri::command]
pub async fn media_lyrics_search(
    query: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<hanbao_core::LyricCandidateDto>, String> {
    Ok(state.media_smtc_mod.search_lyrics(query).await)
}

#[tauri::command]
pub fn media_lyrics_select_candidate(
    track_key: String,
    provider: String,
    provider_track_id: String,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state
        .media_smtc_mod
        .select_candidate(track_key, provider, provider_track_id);
    Ok(())
}

#[tauri::command]
pub fn media_lyrics_refresh(
    force: Option<bool>,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.media_smtc_mod.refresh(force.unwrap_or(false));
    Ok(())
}

#[tauri::command]
pub fn media_lyrics_translate_current(
    track_key: String,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.media_smtc_mod.translate_current(track_key);
    Ok(())
}

#[tauri::command]
pub fn media_clear_lyrics_cache(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.media_smtc_mod.clear_cache();
    Ok(())
}

#[tauri::command]
pub fn lyrics_overlay_set_visible(
    visible: bool,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.set_media_smtc_settings_patch(&app, serde_json::json!({ "overlay_enabled": visible }));
    Ok(())
}

#[tauri::command]
pub fn lyrics_overlay_set_locked(
    locked: bool,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.set_media_smtc_settings_patch(&app, serde_json::json!({ "overlay_locked": locked }));
    Ok(())
}

#[tauri::command]
pub fn lyrics_overlay_begin_drag(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.inner().clone().begin_lyrics_overlay_drag();
    Ok(())
}

#[tauri::command]
pub fn lyrics_overlay_reset_position(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.reset_lyrics_overlay_position();
    Ok(())
}

#[tauri::command]
pub fn quit_app(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.quit_app(&app);
    Ok(())
}

use crate::state::AppState;
use hanbao_core::{
    normalize_hex_color, AppEvent, AppEventEnvelope, AppSnapshot, AvoidAppEntry,
    BatteryResidentLocation, BatteryResidentStyle, DockEdge, IslandLayoutMode, ModuleConfig,
    ALLOWED_PALETTES,
};
use hanbao_modules::{control_smtc_session, seek_smtc_session};
use hanbao_platform::{
    clear_pet_region, configure_pet_window, is_taskbar_light_theme, move_pet_window_noactivate,
    set_island_input_focus, set_pet_logical_size_noactivate, set_pet_topmost_noactivate,
    shell_open_path, shell_reveal_path, show_pet_window_noactivate,
};
use std::sync::Arc;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_autostart::ManagerExt;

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
pub fn pet_ready(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let visible = state.pet_visible.lock().map(|b| *b).unwrap_or(true);
    let docked = state.docked.lock().map(|b| *b).unwrap_or(false);
    let coexist = state.is_coexistence_mode();
    let hwnd = state.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
    let (x, y) = state
        .config
        .lock()
        .map(|c| (c.pet.x, c.pet.y))
        .unwrap_or((120.0, 120.0));

    if hwnd != 0 {
        let _ = configure_pet_window(hwnd);
        let _ = clear_pet_region(hwnd);
        state.sync_pet_window_geometry();
        let _ = move_pet_window_noactivate(hwnd, x, y);
    }

    if coexist || docked {
        if visible {
            let edge = state
                .dock_edge
                .lock()
                .map(|e| *e)
                .unwrap_or_default();
            let ratio = state.dock_ratio.lock().map(|r| *r).unwrap_or(0.5);
            state.dock_pet_to_edge(&app, edge, ratio, false);
        }
    }

    if !coexist && docked {
        let _ = window.hide();
        return Ok(());
    }

    if visible {
        let _ = window.show();
        if hwnd != 0 {
            let _ = show_pet_window_noactivate(hwnd);
            let _ = set_pet_topmost_noactivate(hwnd);
        }
    }
    Ok(())
}

#[tauri::command]
pub fn begin_pet_drag(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.begin_pet_drag(&app);
    Ok(())
}

#[tauri::command]
pub fn drag_pet_delta(dx: f64, dy: f64, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.drag_pet_delta(dx, dy);
    Ok(())
}

#[tauri::command]
pub fn drag_pet_end(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.finish_pet_drag(&app);
    Ok(())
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
pub fn undock_to_pet(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.undock_to_pet(&app, None);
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
pub fn set_pet_size(size_px: u32, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let clamped = size_px.clamp(140, 320);
    let snapshot_cfg = if let Ok(mut cfg) = state.config.lock() {
        cfg.pet.size_px = clamped;
        Some(cfg.clone())
    } else {
        None
    };
    let hwnd = state.pet_hwnd.lock().map(|h| *h).unwrap_or(0);
    if hwnd != 0 {
        let _ = set_pet_logical_size_noactivate(hwnd, clamped as i32);
    }
    state.persist_config();
    if let Some(cfg) = snapshot_cfg {
        state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
    }
    Ok(())
}

#[tauri::command]
pub fn set_idle_fps(fps: u32, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let valid = match fps {
        10 | 20 | 30 | 60 => fps,
        _ => 30,
    };
    let snapshot_cfg = if let Ok(mut cfg) = state.config.lock() {
        cfg.pet.idle_fps = valid;
        Some(cfg.clone())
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
pub fn reset_pet_position(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let work = state.docked_work_area();
    let scale = work.scale();
    let phys_sz = ((state.pet_logical_size() as f64) * scale).round() as i32;
    let target_px = work.left + (work.width() - phys_sz) / 2;
    let target_py = work.top + ((work.height() - phys_sz) as f64 * 0.45).round() as i32;
    if let Ok(mut v) = state.pet_visible.lock() {
        *v = true;
    }
    state.undock_to_pet_physical(&app, Some((work, target_px, target_py)));
    Ok(())
}

#[tauri::command]
pub fn set_coexistence_mode(
    enabled: bool,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.set_coexistence_mode(&app, enabled);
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
    if let Some(cfg) = snapshot_cfg {
        state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
    }
    Ok(())
}

#[tauri::command]
pub fn set_autostart(
    enabled: bool,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let res = if enabled {
        app.autolaunch().enable()
    } else {
        app.autolaunch().disable()
    };
    res.map_err(|e| e.to_string())?;

    let snapshot_cfg = if let Ok(mut cfg) = state.config.lock() {
        cfg.general.autostart = enabled;
        Some(cfg.clone())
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
pub fn report_pet_interaction(
    action: String,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.wake_from_sleep_if_needed();
    let progress = {
        let mut p = state
            .onboarding_progress
            .lock()
            .map_err(|_| "progress lock poisoned".to_string())?;
        match action.as_str() {
            "drag" => p.dragged = true,
            "poke" => p.poked = true,
            "morph" => p.morphed = true,
            _ => {}
        }
        p.clone()
    };
    state
        .bus
        .broadcast(AppEvent::OnboardingInteraction { action, progress });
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
pub async fn media_control(action: String, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let wake = state.media_mod.wake_handle();
    tokio::task::spawn_blocking(move || control_smtc_session(&action))
        .await
        .map_err(|e| e.to_string())??;
    wake.notify_one();
    Ok(())
}

#[tauri::command]
pub async fn media_seek(
    position_secs: f64,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let wake = state.media_mod.wake_handle();
    tokio::task::spawn_blocking(move || seek_smtc_session(position_secs))
        .await
        .map_err(|e| e.to_string())??;
    wake.notify_one();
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
    if action == "set_settings" || action == "set_durations" {
        let settings = serde_json::json!({
            "water_interval_minutes": water_mins.unwrap_or(45),
            "sedentary_interval_minutes": sedentary_mins.unwrap_or(60),
            "water_goal_ml": water_goal_ml.unwrap_or(2000),
            "water_serving_ml": water_serving_ml.unwrap_or(250),
            "water_remind_enabled": water_remind_enabled.unwrap_or(true),
            "sedentary_remind_enabled": sedentary_remind_enabled.unwrap_or(true),
            "remind_start_hour": remind_start_hour.unwrap_or(9),
            "remind_end_hour": remind_end_hour.unwrap_or(22),
            "lunch_rest_enabled": lunch_rest_enabled.unwrap_or(false),
            "lunch_start_min": lunch_start_min.unwrap_or(12 * 60),
            "lunch_end_min": lunch_end_min.unwrap_or(14 * 60),
        });
        if let Ok(mut reg) = state.registry.lock() {
            let _ = reg.update_settings("health-reminder", settings);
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
pub fn update_general_settings(
    patch: serde_json::Value,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let mut capture_changed = false;
    let mut avoid_changed = false;
    let mut oled_disabled = false;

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
        cfg.sanitize();
        Some(cfg.clone())
    } else {
        None
    };
    state.persist_config();
    if capture_changed {
        state.apply_capture_exclusion();
    }
    if avoid_changed {
        state.evaluate_auto_avoid();
    }
    if oled_disabled {
        state.tick_oled_shift(0);
    }
    if let Some(cfg) = snapshot_cfg {
        state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
    }
    Ok(())
}

#[tauri::command]
pub fn list_running_apps() -> Result<Vec<AvoidAppEntry>, String> {
    Ok(hanbao_platform::list_running_window_apps()
        .into_iter()
        .map(|(process_name, display_name)| AvoidAppEntry {
            process_name,
            display_name,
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
        });
    }
    Ok(())
}

#[tauri::command]
pub async fn set_module_settings(
    module_id: String,
    settings: serde_json::Value,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let snapshot_cfg = {
        let mut reg = state
            .registry
            .lock()
            .map_err(|_| "registry lock poisoned".to_string())?;
        let was_running = reg.is_running(&module_id);
        reg.update_settings(&module_id, settings)
            .map_err(|e| e.to_string())?;
        if was_running {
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
pub fn open_pet_menu(
    mode: String,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.open_pet_menu(&app, &mode);
    Ok(())
}

#[tauri::command]
pub fn close_pet_menu(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.close_pet_menu(&app);
    Ok(())
}

#[tauri::command]
pub fn hover_show_pet_island(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.hover_show_pet_island(&app);
    Ok(())
}

#[tauri::command]
pub fn hover_hide_pet_island(
    force: Option<bool>,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.hover_hide_pet_island(&app, force.unwrap_or(false));
    Ok(())
}

#[tauri::command]
pub fn trigger_pet_toy(
    toy: String,
    mood: Option<String>,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.wake_from_sleep_if_needed();
    match toy.as_str() {
        "munch" => {
            state.module_ctx.trigger_transient_mood("happy");
            state.module_ctx.trigger_pet_action("munch", None, None);
        }
        "spin" => {
            state.module_ctx.trigger_pet_action("spin", None, None);
        }
        "hop" => {
            state.module_ctx.trigger_pet_action("hop", None, Some(0.8));
        }
        "wiggle" => {
            state.module_ctx.trigger_pet_action("wiggle", None, None);
        }
        "random_mood" => {
            const TOY_MOODS: [&str; 6] =
                ["happy", "playful", "curious", "excited", "proud", "laughing"];
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos() as usize)
                .unwrap_or(0);
            let picked = TOY_MOODS[nanos % TOY_MOODS.len()];
            state.module_ctx.trigger_transient_mood(picked);
        }
        "poke_mood" => {
            if let Some(m) = mood.as_deref() {
                state.module_ctx.trigger_transient_mood(m);
            }
        }
        other => return Err(format!("unknown pet toy: {}", other)),
    }
    Ok(())
}

#[tauri::command]
pub fn toggle_pet_sleep(state: State<'_, Arc<AppState>>) -> Result<bool, String> {
    Ok(state.toggle_pet_sleep())
}

#[tauri::command]
pub fn toggle_pet_visibility(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.toggle_pet_visibility(&app);
    Ok(())
}

#[tauri::command]
pub fn update_pet_settings(
    patch: serde_json::Value,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let snapshot_cfg = if let Ok(mut cfg) = state.config.lock() {
        if let Some(v) = patch.get("hover_island_enabled").and_then(|x| x.as_bool()) {
            cfg.pet.hover_island_enabled = v;
        }
        if let Some(v) = patch.get("ambient_bubble_enabled").and_then(|x| x.as_bool()) {
            cfg.pet.ambient_bubble_enabled = v;
        }
        if let Some(v) = patch.get("night_sleep_enabled").and_then(|x| x.as_bool()) {
            cfg.pet.night_sleep_enabled = v;
        }
        cfg.sanitize();
        Some(cfg.clone())
    } else {
        None
    };
    state.persist_config();
    state.evaluate_rhythm();
    if let Some(cfg) = snapshot_cfg {
        state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
    }
    Ok(())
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
    let w = width.clamp(32.0, 420.0);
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
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.set_capsule_vis_dims(horiz_vis_w, vert_vis_h);
    Ok(())
}

#[tauri::command]
pub fn quit_app(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.quit_app(&app);
    Ok(())
}

use crate::state::AppState;
use hanbao_core::{AppEvent, PetIslandMode};
use hanbao_platform::{
    clear_pet_region, configure_pet_window, move_pet_window_noactivate,
    set_pet_topmost_noactivate, show_pet_window_noactivate,
};
use std::sync::Arc;
#[cfg(feature = "pet-game")]
use tauri::Emitter;
use tauri::{AppHandle, State, WebviewWindow};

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
        let _ = move_pet_window_noactivate(hwnd, x, y, state.pet_logical_size());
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
pub fn undock_to_pet(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.undock_to_pet(&app, None);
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
    state.sync_pet_window_geometry_preserve_center();
    state.persist_config();
    state.sync_tray_checks();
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
    state.sync_tray_checks();
    if let Some(cfg) = snapshot_cfg {
        state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
    }
    Ok(())
}

#[tauri::command]
pub fn reset_pet_position(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let work = state.docked_work_area();
    let scale = work.scale();
    let phys_sz = ((state.pet_window_logical_size() as f64) * scale).round() as i32;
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
            // Replay tutorial from settings: clear practice checklist so it can be re-verified.
            "reset" => *p = Default::default(),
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
pub fn open_orbit_island(
    module_id: Option<String>,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    state.open_orbit_island(&app, module_id);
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
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let mut mode_changed = false;
    let mut new_mode = state.pet_island_mode();

    let snapshot_cfg = if let Ok(mut cfg) = state.config.lock() {
        let prev_mode = cfg.pet.pet_island_mode;
        if let Some(mode_val) = patch.get("pet_island_mode") {
            if let Ok(parsed) = serde_json::from_value::<PetIslandMode>(mode_val.clone()) {
                cfg.pet.pet_island_mode = parsed;
            }
        } else if let Some(v) = patch.get("hover_island_enabled").and_then(|x| x.as_bool()) {
            cfg.pet.pet_island_mode = if v {
                PetIslandMode::Hover
            } else {
                PetIslandMode::Off
            };
        }
        if let Some(arr) = patch.get("orbit_tunnel_modules").and_then(|x| x.as_array()) {
            cfg.pet.orbit_tunnel_modules = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
        }
        if let Some(arr) = patch.get("orbit_tunnel_order").and_then(|x| x.as_array()) {
            cfg.pet.orbit_tunnel_order = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
        }
        if let Some(arr) = patch.get("orbit_ring_modules").and_then(|x| x.as_array()) {
            cfg.pet.orbit_ring_modules = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
        }
        if let Some(arr) = patch.get("orbit_ring_order").and_then(|x| x.as_array()) {
            cfg.pet.orbit_ring_order = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
        }
        if let Some(v) = patch.get("orbit_auto_rotate").and_then(|x| x.as_bool()) {
            cfg.pet.orbit_auto_rotate = v;
        }
        if let Some(v) = patch.get("ambient_bubble_enabled").and_then(|x| x.as_bool()) {
            cfg.pet.ambient_bubble_enabled = v;
        }
        if let Some(v) = patch.get("night_sleep_enabled").and_then(|x| x.as_bool()) {
            cfg.pet.night_sleep_enabled = v;
        }
        cfg.sanitize();
        new_mode = cfg.pet.pet_island_mode;
        mode_changed = new_mode != prev_mode;
        Some(cfg.clone())
    } else {
        None
    };

    if mode_changed {
        if new_mode != PetIslandMode::Hover
            && state
                .island_anchored_to_pet
                .load(std::sync::atomic::Ordering::SeqCst)
        {
            state.hover_hide_pet_island(&app, true);
        }
        state.sync_pet_window_geometry_preserve_center();
    }

    state.persist_config();
    state.evaluate_rhythm();
    if let Some(cfg) = snapshot_cfg {
        state.bus.broadcast(AppEvent::ConfigUpdated { config: cfg });
    }
    Ok(())
}

#[cfg(feature = "pet-game")]
fn emit_game_updates(
    app: &AppHandle,
    snapshot: &hanbao_pet_game::PetGameSnapshot,
    toasts: Vec<hanbao_pet_game::PetGameToast>,
) {
    let _ = app.emit("pet-game:state-changed", snapshot);
    for toast in toasts {
        let _ = app.emit("pet-game:toast", toast);
    }
}

#[cfg(feature = "pet-game")]
#[tauri::command]
pub fn pet_game_get_state(
    runtime: State<'_, Arc<hanbao_pet_game::PetGameRuntime>>,
) -> Result<hanbao_pet_game::PetGameSnapshot, String> {
    Ok(runtime.snapshot())
}

#[cfg(feature = "pet-game")]
#[tauri::command]
pub fn pet_game_claim_offline(
    app: AppHandle,
    runtime: State<'_, Arc<hanbao_pet_game::PetGameRuntime>>,
) -> Result<hanbao_pet_game::PetGameSnapshot, String> {
    let (snapshot, toasts) = runtime.claim_offline()?;
    emit_game_updates(&app, &snapshot, toasts);
    Ok(snapshot)
}

#[cfg(feature = "pet-game")]
#[tauri::command]
pub fn pet_game_open_chest(
    app: AppHandle,
    runtime: State<'_, Arc<hanbao_pet_game::PetGameRuntime>>,
) -> Result<hanbao_pet_game::ChestOpenResult, String> {
    let (result, toasts) = runtime.open_chest()?;
    emit_game_updates(&app, &result.snapshot, toasts);
    Ok(result)
}

#[cfg(feature = "pet-game")]
#[tauri::command]
pub fn pet_game_equip_item(
    slot: String,
    item_id: String,
    app: AppHandle,
    runtime: State<'_, Arc<hanbao_pet_game::PetGameRuntime>>,
) -> Result<hanbao_pet_game::PetGameSnapshot, String> {
    let (snapshot, toasts) = runtime.equip_item(&slot, &item_id)?;
    emit_game_updates(&app, &snapshot, toasts);
    Ok(snapshot)
}

#[cfg(feature = "pet-game")]
#[tauri::command]
pub fn pet_game_unlock_item(
    slot: String,
    item_id: String,
    app: AppHandle,
    runtime: State<'_, Arc<hanbao_pet_game::PetGameRuntime>>,
) -> Result<hanbao_pet_game::PetGameSnapshot, String> {
    let (snapshot, toasts) = runtime.unlock_item(&slot, &item_id)?;
    emit_game_updates(&app, &snapshot, toasts);
    Ok(snapshot)
}

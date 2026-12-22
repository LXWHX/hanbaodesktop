use crate::state::{hwnd_from_window, AppState, ChannelBus};
use hanbao_core::{ActivityEvent, AppEvent};
use hanbao_platform::{clear_pet_region, configure_pet_window, get_window_physical_rect};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, DragDropEvent, Manager, WindowEvent};

/// Ensures only one Raw Input sink exists per process (Win32 `RegisterRawInputDevices`
/// replaces the previous target window within the same process).
static BEHAVIOR_SENSOR_STARTED: AtomicBool = AtomicBool::new(false);

/// Initializes the floating `pet` window and pre-creates the hidden `pet-menu` window.
pub fn init_pet_windows(app: &AppHandle, app_state: &Arc<AppState>) {
    if let Some(pet) = app.get_webview_window("pet") {
        if let Some(hwnd) = hwnd_from_window(&pet) {
            if let Ok(mut slot) = app_state.pet_hwnd.lock() {
                *slot = hwnd;
            }
            let _ = configure_pet_window(hwnd);
            let _ = clear_pet_region(hwnd);
            app_state.sync_pet_window_geometry();
            app_state.apply_capture_exclusion();
        }
        let state_pet = app_state.clone();
        pet.on_window_event(move |event| match event {
            WindowEvent::DragDrop(DragDropEvent::Enter { .. })
            | WindowEvent::DragDrop(DragDropEvent::Over { .. }) => {
                state_pet
                    .bus
                    .send_to("pet", AppEvent::PetDragDropHover { hovering: true });
                state_pet.module_ctx.trigger_transient_mood_with_cd(
                    "pet_dnd_hover",
                    "curious",
                    3,
                );
            }
            WindowEvent::DragDrop(DragDropEvent::Leave) => {
                state_pet
                    .bus
                    .send_to("pet", AppEvent::PetDragDropHover { hovering: false });
            }
            WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                state_pet
                    .bus
                    .send_to("pet", AppEvent::PetDragDropHover { hovering: false });
                let strs: Vec<String> = paths
                    .iter()
                    .filter_map(|p| p.to_str().map(|s| s.to_string()))
                    .collect();
                if !strs.is_empty() {
                    let _ = state_pet
                        .clipboard_mod
                        .add_shelf_paths(&state_pet.module_ctx, strs);
                }
            }
            _ => {}
        });
    }

    let _ = app_state.build_pet_menu_window_sync(app);
}

pub fn on_foreground_change(app: &AppHandle, state: &Arc<AppState>) {
    state.close_pet_menu(app);
    state.hover_hide_pet_island(app, true);
}

pub fn compute_pet_gaze(
    state: &Arc<AppState>,
    px: i32,
    py: i32,
    prev: (f32, f32),
) -> (f32, f32) {
    let docked = state.docked.lock().map(|b| *b).unwrap_or(false);
    let coexist = state.is_coexistence_mode();
    let pet_visible = state.pet_visible.lock().map(|b| *b).unwrap_or(true);
    let pet_hwnd = state.pet_hwnd.lock().map(|h| *h).unwrap_or(0);

    let (mut pet_gx, mut pet_gy) = prev;
    if pet_visible
        && (!docked || coexist)
        && pet_hwnd != 0
        && !state.pet_auto_hidden.load(Ordering::SeqCst)
    {
        if state.is_orbit_mode() && !state.drag_active.load(Ordering::SeqCst) {
            hanbao_platform::update_pet_orbit_click_through(pet_hwnd, px, py);
        }
        if let Ok((l, t, w, h)) = get_window_physical_rect(pet_hwnd) {
            let cx = l as f64 + w as f64 * 0.5;
            let cy = t as f64 + h as f64 * 0.5;
            pet_gx = (((px as f64 - cx) / 420.0).clamp(-1.0, 1.0)) as f32;
            pet_gy = (((py as f64 - cy) / 320.0).clamp(-1.0, 1.0)) as f32;
        }
    }
    (pet_gx, pet_gy)
}

/// Unified single-process sensor driving both live pet action/particle feedback (250ms)
/// and factual downstream activity summaries (`InputActivitySummary` every 2s,
/// `BehaviorWindowSummary` every 15s).
pub fn start_pet_behavior_sensor_task(
    state: Arc<AppState>,
    cancel: tokio_util::sync::CancellationToken,
) {
    if BEHAVIOR_SENSOR_STARTED.swap(true, Ordering::AcqRel) {
        return;
    }

    let mut input_counter = match hanbao_platform::InputCounterHandle::start() {
        Ok(handle) => Some(handle),
        Err(err) => {
            tracing::warn!("failed to start Raw Input counter: {err}");
            None
        }
    };
    let mut audio_meter = match hanbao_platform::AudioActivityHandle::start() {
        Ok(handle) => Some(handle),
        Err(err) => {
            tracing::warn!("failed to start WASAPI audio meter: {err}");
            None
        }
    };

    if input_counter.is_none() && audio_meter.is_none() {
        BEHAVIOR_SENSOR_STARTED.store(false, Ordering::Release);
        return;
    }

    tauri::async_runtime::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_millis(250));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut tick_idx: u64 = 0;
        let mut keys_2s: u32 = 0;
        let mut clicks_2s: u32 = 0;
        let mut keys_15s: u32 = 0;
        let mut clicks_15s: u32 = 0;
        let mut audio_active_ticks_15s: u32 = 0;
        let mut silent_ticks_15s: u32 = 0;
        let mut prev_audio_active = false;

        loop {
            tokio::select! {
                _ = cancel.cancelled() => {
                    if let Some(mut c) = input_counter.take() {
                        c.stop();
                    }
                    if let Some(mut a) = audio_meter.take() {
                        a.stop();
                    }
                    break;
                }
                _ = ticker.tick() => {
                    let (keys, clicks) = input_counter
                        .as_ref()
                        .map(|c| c.take_counts())
                        .unwrap_or((0, 0));
                    let audio_level = audio_meter
                        .as_ref()
                        .map(|a| a.read_peak())
                        .unwrap_or(0.0);
                    let audio_active = audio_level > 0.015;

                    keys_2s = keys_2s.saturating_add(keys);
                    clicks_2s = clicks_2s.saturating_add(clicks);
                    keys_15s = keys_15s.saturating_add(keys);
                    clicks_15s = clicks_15s.saturating_add(clicks);
                    if audio_active {
                        audio_active_ticks_15s = audio_active_ticks_15s.saturating_add(1);
                    } else {
                        silent_ticks_15s = silent_ticks_15s.saturating_add(1);
                    }

                    tick_idx = tick_idx.wrapping_add(1);

                    // Emit InputActivitySummary every 2s (8 × 250ms) when active.
                    if tick_idx % 8 == 0 {
                        if keys_2s + clicks_2s > 0 {
                            state.bus.emit_activity(ActivityEvent::InputActivitySummary {
                                key_count: keys_2s,
                                click_count: clicks_2s,
                                window_secs: 2,
                            });
                        }
                        keys_2s = 0;
                        clicks_2s = 0;
                    }

                    // Emit BehaviorWindowSummary every 15s (60 × 250ms).
                    if tick_idx % 60 == 0 {
                        let audio_active_secs = (audio_active_ticks_15s + 2) / 4;
                        let silent_secs = (silent_ticks_15s + 2) / 4;
                        state.bus.emit_activity(ActivityEvent::BehaviorWindowSummary {
                            keys: keys_15s,
                            clicks: clicks_15s,
                            audio_active_secs,
                            silent_secs,
                        });
                        keys_15s = 0;
                        clicks_15s = 0;
                        audio_active_ticks_15s = 0;
                        silent_ticks_15s = 0;
                    }

                    // Gate live visual events to avoid unnecessary IPC when pet is hidden/quiet.
                    if keys > 0 || clicks > 0 || audio_active || prev_audio_active {
                        let pet_visible = state.pet_visible.lock().map(|b| *b).unwrap_or(true);
                        let docked = state.docked.lock().map(|b| *b).unwrap_or(false);
                        let coexist = state.is_coexistence_mode();
                        let eligible = pet_visible
                            && (!docked || coexist)
                            && !state.pet_auto_hidden.load(Ordering::SeqCst)
                            && !state.pet_sleep_dnd.load(Ordering::SeqCst);
                        if eligible {
                            state.bus.send_to(
                                "pet",
                                AppEvent::PetLiveBehavior {
                                    keys,
                                    clicks,
                                    audio_active,
                                    audio_level,
                                },
                            );
                        }
                    }
                    prev_audio_active = audio_active;
                }
            }
        }
    });
}

pub fn start_input_counter_task(
    bus: Arc<ChannelBus>,
    cancel: tokio_util::sync::CancellationToken,
) {
    if BEHAVIOR_SENSOR_STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut counter = match hanbao_platform::InputCounterHandle::start() {
        Ok(handle) => handle,
        Err(err) => {
            BEHAVIOR_SENSOR_STARTED.store(false, Ordering::Release);
            tracing::warn!("failed to start Raw Input counter: {err}");
            return;
        }
    };

    tauri::async_runtime::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(2));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = cancel.cancelled() => {
                    counter.stop();
                    break;
                }
                _ = ticker.tick() => {
                    let (key_count, click_count) = counter.take_counts();
                    if key_count + click_count > 0 {
                        bus.emit_activity(ActivityEvent::InputActivitySummary {
                            key_count,
                            click_count,
                            window_secs: 2,
                        });
                    }
                }
            }
        }
    });
}

pub fn start_activity_classifier_task(
    bus: Arc<ChannelBus>,
    cancel: tokio_util::sync::CancellationToken,
) {
    tauri::async_runtime::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(5));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = cancel.cancelled() => {
                    break;
                }
                _ = ticker.tick() => {
                    let (category, is_quiet_mode) = hanbao_platform::sample_foreground_activity();
                    bus.emit_activity(ActivityEvent::AppCategoryPulse {
                        category,
                        is_quiet_mode,
                        elapsed_secs: 5,
                    });
                }
            }
        }
    });
}

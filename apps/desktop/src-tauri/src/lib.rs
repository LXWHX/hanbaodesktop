mod commands;
pub mod mcp;
mod state;
mod tray;
mod updater;

use hanbao_core::AppEvent;
use hanbao_modules::{
    placeholder_manifests, AiAgentHudModule, AiQuotaModule, ClipboardShelfModule,
    HealthReminderModule, InputStatusModule, LivePayModule, ModuleRegistry, PomodoroFocusModule,
    SysinfoModule, WeatherModule, WirelessBatteryModule, WordCardsModule,
};
use hanbao_platform::{
    clear_pet_region, configure_pet_window, cursor_screen_physical, get_window_physical_rect,
    install_foreground_hook, install_toggle_island_hotkey, uninstall_foreground_hook,
};
use hanbao_storage::Storage;
use state::{hwnd_from_window, AppState, ChannelBus, Phase1Handles};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{DragDropEvent, Manager, WindowEvent};
use tracing::info;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "hanbao_desktop=info,hanbao_modules=info,hanbao_platform=info".into()),
        )
        .init();

    let storage = Storage::default_appdata().expect("resolve %APPDATA%\\hanbao storage");
    let config = storage.load_config();
    let runtime_state = storage.load_state();

    let bus = Arc::new(ChannelBus::new());
    let mut registry = ModuleRegistry::with_storage(bus.clone(), Some(storage.clone()));
    let weather_mod = Arc::new(WeatherModule::new());
    let clipboard_mod = Arc::new(ClipboardShelfModule::new());
    let pomodoro_mod = Arc::new(PomodoroFocusModule::new());
    let health_mod = Arc::new(HealthReminderModule::new());
    let battery_mod = Arc::new(WirelessBatteryModule::new());
    battery_mod.set_low_threshold(config.battery_widget.low_battery_threshold);
    let ai_quota_mod = Arc::new(AiQuotaModule::new(Some(storage.dir().to_path_buf())));
    let ai_agent_hud_mod = Arc::new(AiAgentHudModule::new(Some(storage.dir().to_path_buf())));
    let live_pay_mod = Arc::new(LivePayModule::new());
    let input_status_mod = Arc::new(InputStatusModule::new());
    let word_cards_mod = Arc::new(WordCardsModule::new(Some(storage.dir().to_path_buf())));

    registry.register(Arc::new(SysinfoModule::new()));
    registry.register(battery_mod.clone());
    registry.register(weather_mod.clone());
    registry.register(clipboard_mod.clone());
    registry.register(pomodoro_mod.clone());
    registry.register(health_mod.clone());
    registry.register(ai_quota_mod.clone());
    registry.register(ai_agent_hud_mod.clone());
    registry.register(live_pay_mod.clone());
    registry.register(input_status_mod.clone());
    registry.register(word_cards_mod.clone());
    for manifest in placeholder_manifests() {
        registry.register_placeholder(manifest);
    }

    let handles = Phase1Handles {
        weather_mod,
        clipboard_mod,
        pomodoro_mod,
        health_mod,
        battery_mod,
        ai_quota_mod,
        ai_agent_hud_mod,
        live_pay_mod,
        input_status_mod,
        word_cards_mod,
    };
    let app_state = AppState::new(storage, bus, registry, handles, config.clone(), runtime_state);

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(pet) = app.get_webview_window("pet") {
                let _ = pet.show();
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![]),
        ))
        .manage(app_state.clone())
        .invoke_handler(tauri::generate_handler![
            commands::subscribe_events,
            commands::get_snapshot,
            commands::pet_ready,
            commands::begin_pet_drag,
            commands::drag_pet_delta,
            commands::drag_pet_end,
            commands::begin_island_drag,
            commands::expand_island,
            commands::collapse_island,
            commands::island_collapsed,
            commands::set_island_input_active,
            commands::undock_to_pet,
            commands::toggle_island,
            commands::set_module_enabled,
            commands::set_palette,
            commands::set_pet_size,
            commands::set_idle_fps,
            commands::reset_pet_position,
            commands::set_coexistence_mode,
            commands::set_island_layout,
            commands::set_autostart,
            commands::report_pet_interaction,
            commands::complete_onboarding,
            commands::hide_onboarding,
            commands::open_onboarding,
            commands::weather_set_city,
            commands::weather_refresh,
            commands::clipboard_search,
            commands::clipboard_copy_item,
            commands::clipboard_toggle_pin,
            commands::clipboard_delete_item,
            commands::clipboard_clear_recent,
            commands::shelf_add_paths,
            commands::shelf_remove_item,
            commands::shelf_open_item,
            commands::shelf_reveal_item,
            commands::shelf_clear_all,
            commands::clipboard_ocr_item,
            commands::shelf_smart_read,
            commands::shelf_batch_tool,
            commands::pomodoro_action,
            commands::health_action,
            commands::update_general_settings,
            commands::list_running_apps,
            commands::set_dock_position,
            commands::set_module_settings,
            commands::open_data_dir,
            commands::open_pet_menu,
            commands::close_pet_menu,
            commands::hover_show_pet_island,
            commands::hover_hide_pet_island,
            commands::open_orbit_island,
            commands::trigger_pet_toy,
            commands::toggle_pet_sleep,
            commands::toggle_pet_visibility,
            commands::update_pet_settings,
            commands::update_battery_widget_config,
            commands::wireless_battery_refresh,
            commands::resize_taskbar_battery,
            commands::open_battery_island,
            commands::resize_island_capsule,
            commands::set_last_island_page,
            commands::ai_quota_refresh,
            commands::ai_quota_discover,
            commands::ai_quota_add_account,
            commands::ai_quota_start_oauth,
            commands::ai_quota_install_claude_hook,
            commands::ai_quota_update_account,
            commands::ai_quota_remove_account,
            commands::ai_quota_reorder_accounts,
            commands::ai_quota_select_account,
            commands::ai_agent_hud_action,
            commands::mcp_get_client_config,
            commands::live_pay_action,
            commands::input_status_action,
            commands::word_cards_action,
            commands::check_for_updates,
            commands::download_and_install_update,
            commands::quit_app,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();

            // Configure pet Win32 window (unclipped transparent silhouette, TOOLWINDOW | NOACTIVATE | TOPMOST)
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
                        state_pet.bus.send_to(
                            "pet",
                            AppEvent::PetDragDropHover { hovering: true },
                        );
                        state_pet.module_ctx.trigger_transient_mood_with_cd(
                            "pet_dnd_hover",
                            "curious",
                            3,
                        );
                    }
                    WindowEvent::DragDrop(DragDropEvent::Leave) => {
                        state_pet.bus.send_to(
                            "pet",
                            AppEvent::PetDragDropHover { hovering: false },
                        );
                    }
                    WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                        state_pet.bus.send_to(
                            "pet",
                            AppEvent::PetDragDropHover { hovering: false },
                        );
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

            // Pre-create hidden island, pet-menu & taskbar-battery windows so interactions are instant without deadlocking tray/IPC.
            let _ = app_state.build_island_window_sync(&handle);
            let _ = app_state.build_pet_menu_window_sync(&handle);
            let _ = app_state.build_taskbar_battery_window_sync(&handle);

            if let Ok(res_dir) = app.path().resource_dir() {
                app_state.word_cards_mod.set_resource_dir(res_dir);
            }

            // Start enabled modules inside Tauri's Tokio runtime
            {
                let modules_cfg = app_state
                    .config
                    .lock()
                    .map(|c| c.modules.clone())
                    .unwrap_or_default();
                let state_for_modules = app_state.clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok(mut reg) = state_for_modules.registry.lock() {
                        reg.apply_configs(&modules_cfg);
                    }
                });
            }

            // Start local MCP bridge if enabled in config
            app_state.sync_mcp_bridge();

            // Setup system tray
            tray::setup_tray(&handle, app_state.clone())?;

            // Clicking another app collapses the open island back into its docked screen-edge capsule
            let state_fg = app_state.clone();
            let handle_fg = handle.clone();
            let hook = install_foreground_hook(move || {
                let is_open = state_fg.island_open.lock().map(|b| *b).unwrap_or(false);
                if is_open {
                    state_fg.collapse_island_to_capsule(&handle_fg);
                }
                state_fg.close_pet_menu(&handle_fg);
                state_fg.hover_hide_pet_island(&handle_fg, true);
                state_fg.evaluate_auto_avoid();
                state_fg.sync_taskbar_battery_window();
            });
            if let Ok(mut slot) = app_state.fg_hook.lock() {
                *slot = hook;
            }

            // Register global hotkey Alt+Space to expand / collapse the Dynamic Island
            let state_hk = app_state.clone();
            let handle_hk = handle.clone();
            let hk = install_toggle_island_hotkey(move || {
                state_hk.toggle_island_or_dock(&handle_hk);
            });
            if let Ok(mut slot) = app_state.hotkey_handle.lock() {
                *slot = Some(hk);
            }

            // Pre-create onboarding/settings window cleanly inside setup (visible only if first run)
            let onboarding_done = app_state
                .config
                .lock()
                .map(|c| c.onboarding_completed)
                .unwrap_or(false);
            if !onboarding_done {
                info!("onboarding not completed yet, opening onboarding window");
                app_state.build_and_show_onboarding_sync(&handle, Some(1), true);
            } else {
                app_state.build_and_show_onboarding_sync(&handle, None, false);
            }

            // Global desktop cursor gaze tracking (50ms poll; zero IPC when cursor is idle)
            let state_gaze = app_state.clone();
            tauri::async_runtime::spawn(async move {
                let mut ticker = tokio::time::interval(std::time::Duration::from_millis(50));
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                let mut last_cursor = (i32::MIN, i32::MIN);
                let mut last_sent = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
                loop {
                    ticker.tick().await;
                    let Some((px, py)) = cursor_screen_physical() else {
                        state_gaze.sync_mouse_passthrough();
                        continue;
                    };
                    state_gaze.sync_mouse_passthrough();
                    if (px, py) == last_cursor {
                        continue;
                    }
                    last_cursor = (px, py);

                    let docked = state_gaze.docked.lock().map(|b| *b).unwrap_or(false);
                    let coexist = state_gaze.is_coexistence_mode();
                    let pet_visible = state_gaze.pet_visible.lock().map(|b| *b).unwrap_or(true);
                    let island_hwnd = state_gaze.island_hwnd.lock().map(|h| *h).unwrap_or(0);
                    let pet_hwnd = state_gaze.pet_hwnd.lock().map(|h| *h).unwrap_or(0);

                    let mut gx = last_sent.0;
                    let mut gy = last_sent.1;
                    if (docked || coexist) && island_hwnd != 0 {
                        if let Ok((l, t, w, h)) = get_window_physical_rect(island_hwnd) {
                            let cx = l as f64 + w as f64 * 0.5;
                            let cy = t as f64 + h as f64 * 0.5;
                            gx = (((px as f64 - cx) / 360.0).clamp(-1.0, 1.0)) as f32;
                            gy = (((py as f64 - cy) / 240.0).clamp(-1.0, 1.0)) as f32;
                        }
                    }

                    let mut pet_gx = last_sent.2;
                    let mut pet_gy = last_sent.3;
                    if pet_visible
                        && (!docked || coexist)
                        && pet_hwnd != 0
                        && !state_gaze.pet_auto_hidden.load(Ordering::SeqCst)
                    {
                        if state_gaze.is_orbit_mode() && !state_gaze.drag_active.load(Ordering::SeqCst)
                        {
                            hanbao_platform::update_pet_orbit_click_through(pet_hwnd, px, py);
                        }
                        if let Ok((l, t, w, h)) = get_window_physical_rect(pet_hwnd) {
                            let cx = l as f64 + w as f64 * 0.5;
                            let cy = t as f64 + h as f64 * 0.5;
                            pet_gx = (((px as f64 - cx) / 420.0).clamp(-1.0, 1.0)) as f32;
                            pet_gy = (((py as f64 - cy) / 320.0).clamp(-1.0, 1.0)) as f32;
                        }
                    }

                    if (gx - last_sent.0).abs() > 0.02
                        || (gy - last_sent.1).abs() > 0.02
                        || (pet_gx - last_sent.2).abs() > 0.02
                        || (pet_gy - last_sent.3).abs() > 0.02
                    {
                        last_sent = (gx, gy, pet_gx, pet_gy);
                        state_gaze.bus.broadcast(AppEvent::CursorGaze {
                            gx,
                            gy,
                            pet_gx,
                            pet_gy,
                        });
                    }
                }
            });

            // Auto-avoid polling (500ms, fast no-op when disabled) + OLED pixel shift (15s check)
            let state_bg = app_state.clone();
            tauri::async_runtime::spawn(async move {
                let start = std::time::Instant::now();
                let mut ticker = tokio::time::interval(std::time::Duration::from_millis(500));
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                let mut tick_count: u64 = 0;
                loop {
                    ticker.tick().await;
                    let (avoid_on, game_guard_on) = state_bg
                        .config
                        .lock()
                        .map(|c| (c.general.auto_avoid, c.general.fullscreen_game_guard))
                        .unwrap_or((false, true));
                    if avoid_on
                        || game_guard_on
                        || state_bg.auto_avoiding.load(Ordering::SeqCst)
                        || state_bg.fullscreen_hidden.load(Ordering::SeqCst)
                        || state_bg.pet_auto_hidden.load(Ordering::SeqCst)
                    {
                        state_bg.evaluate_auto_avoid();
                    }
                    if tick_count % 30 == 0 {
                        state_bg.tick_oled_shift(start.elapsed().as_secs());
                    }
                    if tick_count % 120 == 0 {
                        state_bg.evaluate_rhythm();
                    }
                    state_bg.sync_taskbar_battery_window();
                    tick_count = tick_count.wrapping_add(1);
                }
            });

            // Background update checker (initial check after 8s, then every 6 hours)
            let state_upd = app_state.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(8)).await;
                loop {
                    updater::check_for_updates(state_upd.clone(), true).await;
                    tokio::time::sleep(std::time::Duration::from_secs(6 * 3600)).await;
                }
            });

            Ok(())
        });

    let app = builder
        .build(tauri::generate_context!())
        .expect("error while building Hanbao Desktop");

    let state_cleanup = app.state::<Arc<AppState>>().inner().clone();
    app.run(move |_app, event| {
        if let tauri::RunEvent::Exit = event {
            if let Ok(mut reg) = state_cleanup.registry.lock() {
                reg.shutdown_all();
            }
            if let Ok(mut slot) = state_cleanup.fg_hook.lock() {
                if let Some(hook) = slot.take() {
                    uninstall_foreground_hook(hook);
                }
            }
            if let Ok(mut slot) = state_cleanup.hotkey_handle.lock() {
                if let Some(hk) = slot.take() {
                    hk.unregister();
                }
            }
            if let Ok(mut slot) = state_cleanup.mcp_bridge.lock() {
                *slot = None;
            }
            state_cleanup.persist_config();
            state_cleanup.persist_runtime();
        }
    });
}

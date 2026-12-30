mod commands;
mod extension;
pub mod mcp;
#[cfg(feature = "pet-window")]
mod pet_commands;
#[cfg(feature = "pet-window")]
mod pet_host;
mod state;
mod tray;
mod updater;

pub use extension::{DistributionMeta, NoopExtension, ProCapabilities, ProExtension};
pub use hanbao_platform::autostart::{AUTOSTART_APP_NAME, AUTOSTART_PRO_APP_NAME};
#[cfg(feature = "pet-window")]
pub use pet_host::{start_activity_classifier_task, start_input_counter_task};
pub use state::{AppState, ChannelBus};

use hanbao_core::AppEvent;
use hanbao_modules::{
    placeholder_manifests, AiAgentHudModule, AiQuotaModule, ClipboardShelfModule,
    HealthReminderModule, InputStatusModule, LivePayModule, MediaSmtcModule, ModuleRegistry,
    PomodoroFocusModule, SysinfoModule, WeatherModule, WirelessBatteryModule, WordCardsModule,
};
use hanbao_platform::{
    get_window_physical_rect, install_foreground_hook, install_toggle_island_hotkey,
    uninstall_foreground_hook,
};
#[cfg(feature = "pet-window")]
use hanbao_platform::cursor_screen_physical;
#[cfg(not(feature = "pet-window"))]
use hanbao_platform::{cursor_screen_physical, show_island_window_noactivate};
use hanbao_storage::Storage;
use state::Phase1Handles;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::Manager;
use tracing::{info, warn};

macro_rules! invoke_with_base {
    ($($extra:path),* $(,)?) => {
        tauri::generate_handler![
            commands::subscribe_events,
            commands::get_snapshot,
            commands::get_app_capabilities,
            commands::begin_island_drag,
            commands::expand_island,
            commands::collapse_island,
            commands::island_collapsed,
            commands::set_island_input_active,
            commands::toggle_island,
            commands::set_module_enabled,
            commands::set_palette,
            commands::set_island_layout,
            commands::set_autostart,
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
            commands::shelf_reorder,
            commands::shelf_start_drag,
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
            commands::ai_quota_set_balance_decimals,
            commands::ai_quota_select_account,
            commands::ai_agent_hud_action,
            commands::mcp_get_client_config,
            commands::live_pay_action,
            commands::input_status_action,
            commands::word_cards_action,
            commands::word_cards_lookup_example,
            commands::word_cards_tts_audio,
            commands::media_control,
            commands::media_activate_player,
            commands::media_lyrics_set_offset,
            commands::media_lyrics_search,
            commands::media_lyrics_select_candidate,
            commands::media_lyrics_refresh,
            commands::media_lyrics_translate_current,
            commands::media_clear_lyrics_cache,
            commands::lyrics_overlay_set_visible,
            commands::lyrics_overlay_set_locked,
            commands::lyrics_overlay_begin_drag,
            commands::lyrics_overlay_reset_position,
            commands::check_for_updates,
            commands::download_and_install_update,
            commands::quit_app,
            $($extra),*
        ]
    };
}

#[cfg(feature = "pet-window")]
fn build_invoke_handler() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    invoke_with_base![
        pet_commands::pet_ready,
        pet_commands::begin_pet_drag,
        pet_commands::drag_pet_delta,
        pet_commands::drag_pet_end,
        pet_commands::undock_to_pet,
        pet_commands::set_pet_size,
        pet_commands::set_idle_fps,
        pet_commands::reset_pet_position,
        pet_commands::set_coexistence_mode,
        pet_commands::report_pet_interaction,
        pet_commands::open_pet_menu,
        pet_commands::close_pet_menu,
        pet_commands::resize_pet_menu,
        pet_commands::set_pet_menu_input_active,
        pet_commands::hover_show_pet_island,
        pet_commands::hover_hide_pet_island,
        pet_commands::open_orbit_island,
        pet_commands::trigger_pet_toy,
        pet_commands::toggle_pet_sleep,
        pet_commands::toggle_pet_visibility,
        pet_commands::update_pet_settings,
    ]
}

#[cfg(not(feature = "pet-window"))]
fn build_invoke_handler() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    invoke_with_base![]
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    run_with_extension(NoopExtension);
}

pub fn run_with_extension<E: ProExtension>(ext: E) {
    run_with_extension_and_context(ext, tauri::generate_context!());
}

pub fn run_with_extension_and_context<E: ProExtension>(
    ext: E,
    context: tauri::Context<tauri::Wry>,
) {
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
    let media_smtc_mod = Arc::new(MediaSmtcModule::new());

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
    registry.register(media_smtc_mod.clone());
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
        media_smtc_mod,
    };
    let app_state = AppState::new(
        storage,
        bus,
        registry,
        handles,
        config.clone(),
        runtime_state,
        ext.distribution_meta(),
    );
    let ext = Arc::new(ext);
    let ext_setup = ext.clone();
    let ext_exit = ext.clone();
    let must_force_update = if app_state.distribution_meta.force_update_on_startup {
        updater::check_for_updates_on_startup(&app_state)
    } else {
        false
    };
    #[cfg(feature = "pet-window")]
    let pet_behavior_cancel = tokio_util::sync::CancellationToken::new();
    #[cfg(feature = "pet-window")]
    let pet_behavior_cancel_setup = pet_behavior_cancel.clone();

    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(upd) = app.get_webview_window("force-update") {
                let _ = upd.show();
                let _ = upd.set_focus();
                return;
            }
            #[cfg(feature = "pet-window")]
            if let Some(pet) = app.get_webview_window("pet") {
                let _ = pet.show();
            }
            #[cfg(not(feature = "pet-window"))]
            if let Some(island) = app.get_webview_window("island") {
                let _ = island.show();
            }
        }))
        .manage(app_state.clone())
        .manage(ext.capabilities());
    builder = ext.configure_builder(builder);
    let builder = builder
        .invoke_handler(build_invoke_handler())
        .setup(move |app| {
            let handle = app.handle().clone();
            app_state.set_app_handle(handle.clone());

            // Cross-edition single-instance guard (Community & Pro share this mutex)
            match hanbao_platform::acquire_family_single_instance() {
                Ok(Some(guard)) => {
                    if let Ok(mut slot) = app_state.family_instance_guard.lock() {
                        *slot = Some(guard);
                    }
                }
                Ok(None) => {
                    info!(
                        "another Hanbao Desktop edition is already running; exiting duplicate instance"
                    );
                    std::process::exit(0);
                }
                Err(err) => {
                    warn!("failed to acquire family single-instance mutex: {err}");
                }
            }

            if must_force_update {
                if let Some(pet) = app.get_webview_window("pet") {
                    let _ = pet.hide();
                }
                let win = tauri::WebviewWindowBuilder::new(
                    &handle,
                    "force-update",
                    tauri::WebviewUrl::App("src/updater/index.html".into()),
                )
                .title("汉堡桌宠 · 发现新版本")
                .inner_size(460.0, 340.0)
                .center()
                .resizable(false)
                .visible(true)
                .build()?;
                let app_close = handle.clone();
                win.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { .. } = event {
                        app_close.exit(0);
                    }
                });
                let handle_dl = handle.clone();
                let state_dl = app_state.clone();
                tauri::async_runtime::spawn(async move {
                    updater::download_and_install_update(handle_dl, state_dl).await;
                });
                return Ok(());
            }

            #[cfg(feature = "pet-window")]
            pet_host::start_pet_behavior_sensor_task(
                app_state.clone(),
                pet_behavior_cancel_setup,
            );

            ext_setup.on_setup(&handle, &app_state);

            #[cfg(feature = "pet-window")]
            pet_host::init_pet_windows(&handle, &app_state);

            // Pre-create hidden island & taskbar-battery windows so interactions are instant without deadlocking tray/IPC.
            let island_win = app_state.build_island_window_sync(&handle);
            #[cfg(not(feature = "pet-window"))]
            if let Some(win) = island_win {
                let _ = app_state.position_island_for_state(false);
                let _ = win.show();
                let hwnd = app_state.island_hwnd.lock().map(|h| *h).unwrap_or(0);
                if hwnd != 0 {
                    let _ = show_island_window_noactivate(hwnd);
                }
            }
            #[cfg(feature = "pet-window")]
            let _ = island_win;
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
                let app_for_overlay = handle.clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok(mut reg) = state_for_modules.registry.lock() {
                        reg.apply_configs(&modules_cfg);
                    }
                    state_for_modules.sync_lyrics_overlay_window(&app_for_overlay);
                });
            }

            // Start local MCP bridge if enabled in config
            app_state.sync_mcp_bridge();

            // Reconcile Windows HKCU autostart registry with persisted config before tray setup
            let want_autostart = app_state
                .config
                .lock()
                .map(|c| c.general.autostart)
                .unwrap_or(false);
            if want_autostart {
                if let Err(err) = app_state.enable_autostart() {
                    warn!("autostart startup sync failed: {err}");
                    if let Ok(mut cfg) = app_state.config.lock() {
                        cfg.general.autostart = false;
                    }
                    app_state.persist_config();
                }
            } else if app_state.is_autostart_enabled() {
                if let Err(err) = app_state.disable_autostart() {
                    warn!("autostart startup disable failed: {err}");
                }
            }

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
                #[cfg(feature = "pet-window")]
                pet_host::on_foreground_change(&handle_fg, &state_fg);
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
                    state_gaze.sync_follow_mouse_display(px, py);
                    if (px, py) == last_cursor {
                        continue;
                    }
                    last_cursor = (px, py);

                    let docked = state_gaze.docked.lock().map(|b| *b).unwrap_or(false);
                    let coexist = state_gaze.is_coexistence_mode();
                    let island_hwnd = state_gaze.island_hwnd.lock().map(|h| *h).unwrap_or(0);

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

                    #[cfg(feature = "pet-window")]
                    let (pet_gx, pet_gy) = pet_host::compute_pet_gaze(
                        &state_gaze,
                        px,
                        py,
                        (last_sent.2, last_sent.3),
                    );
                    #[cfg(not(feature = "pet-window"))]
                    let (pet_gx, pet_gy) = (0.0_f32, 0.0_f32);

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

            // Background update checker (initial check after 8s, then every 30m for auto-update editions / 6h otherwise)
            let state_upd = app_state.clone();
            let handle_upd = handle.clone();
            let upd_interval = if app_state.distribution_meta.force_update_on_startup {
                std::time::Duration::from_secs(30 * 60)
            } else {
                std::time::Duration::from_secs(6 * 3600)
            };
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(8)).await;
                loop {
                    updater::check_and_auto_update_in_background(
                        handle_upd.clone(),
                        state_upd.clone(),
                    )
                    .await;
                    tokio::time::sleep(upd_interval).await;
                }
            });

            Ok(())
        });

    let app = builder
        .build(context)
        .expect("error while building Hanbao Desktop");

    let state_cleanup = app.state::<Arc<AppState>>().inner().clone();
    app.run(move |_app, event| {
        if let tauri::RunEvent::Exit = event {
            #[cfg(feature = "pet-window")]
            pet_behavior_cancel.cancel();
            ext_exit.on_exit();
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

use crate::state::{AppState, TrayCheckItems};
use hanbao_core::AppEvent;
use std::sync::Arc;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;
use tracing::warn;

pub fn setup_tray(app: &AppHandle, state: Arc<AppState>) -> tauri::Result<()> {
    let (init_autostart, init_minimal, init_hover_open, init_auto_avoid) = state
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

    let tray_autostart = CheckMenuItem::with_id(
        app,
        "tray_autostart",
        "开机自启动",
        true,
        init_autostart,
        None::<&str>,
    )?;
    let tray_minimal_capsule = CheckMenuItem::with_id(
        app,
        "tray_minimal_capsule",
        "极简刘海",
        true,
        init_minimal,
        None::<&str>,
    )?;
    let tray_hover_open_module = CheckMenuItem::with_id(
        app,
        "tray_hover_open_module",
        "滑入打开对应模组",
        true,
        init_hover_open,
        None::<&str>,
    )?;
    let tray_auto_avoid = CheckMenuItem::with_id(
        app,
        "tray_auto_avoid",
        "自动避让",
        true,
        init_auto_avoid,
        None::<&str>,
    )?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let open_settings = MenuItem::with_id(app, "open_settings", "设置", true, None::<&str>)?;
    let open_about = MenuItem::with_id(app, "open_about", "关于", true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;

    if let Ok(mut guard) = state.tray_items.lock() {
        *guard = Some(TrayCheckItems {
            autostart: tray_autostart.clone(),
            minimal_capsule: tray_minimal_capsule.clone(),
            hover_open_module: tray_hover_open_module.clone(),
            auto_avoid: tray_auto_avoid.clone(),
        });
    }

    let menu = Menu::with_items(
        app,
        &[
            &tray_autostart,
            &tray_minimal_capsule,
            &tray_hover_open_module,
            &tray_auto_avoid,
            &sep1,
            &open_settings,
            &open_about,
            &sep2,
            &quit,
        ],
    )?;

    let icon = app
        .default_window_icon()
        .cloned()
        .expect("default window icon must exist");

    let state_menu = state.clone();
    let state_click = state.clone();

    TrayIconBuilder::with_id("hanbao-tray")
        .icon(icon)
        .tooltip("汉堡桌宠 (Hanbao Desktop)")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "tray_autostart" => {
                let enabled = !state_menu
                    .config
                    .lock()
                    .map(|c| c.general.autostart)
                    .unwrap_or(false);
                let res = if enabled {
                    app.autolaunch().enable()
                } else {
                    app.autolaunch().disable()
                };
                if let Err(err) = res {
                    warn!("autostart toggle failed: {}", err);
                    state_menu.sync_tray_checks();
                } else {
                    let snap_cfg = if let Ok(mut cfg) = state_menu.config.lock() {
                        cfg.general.autostart = enabled;
                        Some(cfg.clone())
                    } else {
                        None
                    };
                    state_menu.persist_config();
                    state_menu.sync_tray_checks();
                    if let Some(cfg) = snap_cfg {
                        state_menu
                            .bus
                            .broadcast(AppEvent::ConfigUpdated { config: cfg });
                    }
                }
            }
            "tray_minimal_capsule" => {
                let snap_cfg = if let Ok(mut cfg) = state_menu.config.lock() {
                    cfg.general.minimal_capsule = !cfg.general.minimal_capsule;
                    Some(cfg.clone())
                } else {
                    None
                };
                state_menu.persist_config();
                state_menu.sync_tray_checks();
                if let Some(cfg) = snap_cfg {
                    state_menu
                        .bus
                        .broadcast(AppEvent::ConfigUpdated { config: cfg });
                }
            }
            "tray_hover_open_module" => {
                let snap_cfg = if let Ok(mut cfg) = state_menu.config.lock() {
                    cfg.general.hover_open_module = !cfg.general.hover_open_module;
                    Some(cfg.clone())
                } else {
                    None
                };
                state_menu.persist_config();
                state_menu.sync_tray_checks();
                if let Some(cfg) = snap_cfg {
                    state_menu
                        .bus
                        .broadcast(AppEvent::ConfigUpdated { config: cfg });
                }
            }
            "tray_auto_avoid" => {
                let snap_cfg = if let Ok(mut cfg) = state_menu.config.lock() {
                    cfg.general.auto_avoid = !cfg.general.auto_avoid;
                    Some(cfg.clone())
                } else {
                    None
                };
                state_menu.persist_config();
                state_menu.evaluate_auto_avoid();
                state_menu.sync_tray_checks();
                if let Some(cfg) = snap_cfg {
                    state_menu
                        .bus
                        .broadcast(AppEvent::ConfigUpdated { config: cfg });
                }
            }
            "open_settings" => {
                state_menu.open_onboarding_window_at(app, None, Some("general".to_string()));
            }
            "open_about" => {
                state_menu.open_onboarding_window_at(app, None, Some("about".to_string()));
            }
            "quit" => {
                state_menu.quit_app(app);
            }
            _ => {}
        })
        .on_tray_icon_event(move |tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                state_click.toggle_island_or_dock(app);
            }
        })
        .build(app)?;

    Ok(())
}

use crate::state::AppState;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;
use tracing::warn;

pub fn setup_tray(app: &AppHandle, state: Arc<AppState>) -> tauri::Result<()> {
    let toggle_pet = MenuItem::with_id(app, "toggle_pet", "显示 / 隐藏汉堡", true, None::<&str>)?;
    let toggle_island = MenuItem::with_id(app, "toggle_island", "展开 / 收起灵动岛", true, None::<&str>)?;
    let undock_pet = MenuItem::with_id(app, "undock_pet", "切回桌面悬浮汉堡", true, None::<&str>)?;
    let open_guide = MenuItem::with_id(app, "open_guide", "打开设置与模块中心", true, None::<&str>)?;
    let toggle_autostart = MenuItem::with_id(app, "toggle_autostart", "切换开机自启动", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "退出汉堡桌宠", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &toggle_pet,
            &toggle_island,
            &undock_pet,
            &open_guide,
            &toggle_autostart,
            &sep,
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
            "toggle_pet" => {
                state_menu.toggle_pet_visibility(app);
            }
            "toggle_island" => {
                state_menu.toggle_island_or_dock(app);
            }
            "undock_pet" => {
                state_menu.undock_to_pet(app, None);
            }
            "open_guide" => {
                state_menu.open_onboarding_window(app, None);
            }
            "toggle_autostart" => {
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
                } else {
                    if let Ok(mut cfg) = state_menu.config.lock() {
                        cfg.general.autostart = enabled;
                    }
                    state_menu.persist_config();
                    let snap_cfg = state_menu.config.lock().map(|c| c.clone()).ok();
                    if let Some(cfg) = snap_cfg {
                        state_menu
                            .bus
                            .broadcast(hanbao_core::AppEvent::ConfigUpdated { config: cfg });
                    }
                }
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

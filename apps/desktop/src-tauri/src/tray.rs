use crate::state::{AppState, TrayCheckItems};
use hanbao_core::AppEvent;
use std::io::Cursor;
use std::sync::Arc;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::AppHandle;
use tracing::warn;

const TRAY_ICON_PNG: &[u8] = include_bytes!("../icons/tray.png");

fn decode_tray_icon_rgba() -> Result<(Vec<u8>, u32, u32), String> {
    let mut decoder = png::Decoder::new(Cursor::new(TRAY_ICON_PNG));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("decode tray png header failed: {e}"))?;
    let buf_len = reader
        .output_buffer_size()
        .ok_or_else(|| "tray png output buffer size unknown".to_string())?;
    let mut buf = vec![0u8; buf_len];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("decode tray png frame failed: {e}"))?;
    buf.truncate(info.buffer_size());

    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(buf.len() / 3 * 4);
            for chunk in buf.chunks_exact(3) {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        other => {
            return Err(format!("unexpected tray png color type: {other:?}"));
        }
    };

    Ok((rgba, info.width, info.height))
}

fn load_tray_icon(app: &AppHandle) -> tauri::image::Image<'_> {
    match decode_tray_icon_rgba() {
        Ok((rgba, width, height)) => tauri::image::Image::new_owned(rgba, width, height),
        Err(err) => {
            warn!("{err}; falling back to default window icon");
            app.default_window_icon()
                .cloned()
                .expect("default window icon must exist")
        }
    }
}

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
    let (init_ov_enabled, init_ov_locked) = state.lyrics_overlay_flags();
    let tray_lyrics_overlay = CheckMenuItem::with_id(
        app,
        "tray_lyrics_overlay",
        "桌面歌词浮窗",
        true,
        init_ov_enabled,
        None::<&str>,
    )?;
    let tray_lyrics_unlock = MenuItem::with_id(
        app,
        "tray_lyrics_unlock",
        "解锁桌面歌词穿透",
        init_ov_enabled && init_ov_locked,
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
            lyrics_overlay: tray_lyrics_overlay.clone(),
            lyrics_unlock: tray_lyrics_unlock.clone(),
        });
    }

    let menu = Menu::with_items(
        app,
        &[
            &tray_autostart,
            &tray_minimal_capsule,
            &tray_hover_open_module,
            &tray_auto_avoid,
            &tray_lyrics_overlay,
            &tray_lyrics_unlock,
            &sep1,
            &open_settings,
            &open_about,
            &sep2,
            &quit,
        ],
    )?;

    let icon = load_tray_icon(app);

    let state_menu = state.clone();
    let state_click = state.clone();

    let tooltip = "汉堡桌宠 (Hanbao Desktop)";

    TrayIconBuilder::with_id("hanbao-tray")
        .icon(icon)
        .tooltip(tooltip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "tray_autostart" => {
                let enabled = !state_menu
                    .config
                    .lock()
                    .map(|c| c.general.autostart)
                    .unwrap_or(false);
                let res = state_menu.sync_autostart(enabled);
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
            "tray_lyrics_overlay" => {
                let (cur_enabled, _) = state_menu.lyrics_overlay_flags();
                state_menu.set_media_smtc_settings_patch(
                    app,
                    serde_json::json!({ "overlay_enabled": !cur_enabled }),
                );
            }
            "tray_lyrics_unlock" => {
                state_menu.set_media_smtc_settings_patch(
                    app,
                    serde_json::json!({ "overlay_locked": false }),
                );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icon_png_decodes_to_64x64_rgba() {
        let (rgba, width, height) = decode_tray_icon_rgba().expect("decode tray.png");
        assert_eq!(width, 64);
        assert_eq!(height, 64);
        assert_eq!(rgba.len(), 64 * 64 * 4);
        // Center pixel and corner pixel should both be opaque (full-bleed 64x64 tray icon).
        let center_idx = (32 * 64 + 32) * 4;
        assert_eq!(rgba[center_idx + 3], 255);
        assert_eq!(rgba[3], 255);
    }
}

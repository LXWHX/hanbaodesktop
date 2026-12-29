use crate::state::AppState;
use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, Builder, Wry};

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ProCapabilities {
    pub has_pro_pet: bool,
    pub has_pet_game: bool,
    pub has_wardrobe: bool,
    pub has_social: bool,
    pub distribution: &'static str,
}

impl Default for ProCapabilities {
    fn default() -> Self {
        Self {
            has_pro_pet: false,
            has_pet_game: false,
            has_wardrobe: false,
            has_social: false,
            distribution: "community",
        }
    }
}

/// Distribution-level metadata allowing Community and Pro builds to isolate
/// autostart registry keys and auto-update channels cleanly.
#[derive(Debug, Clone, Copy)]
pub struct DistributionMeta {
    pub autostart_app_name: &'static str,
    pub legacy_autostart_names: &'static [&'static str],
    pub default_update_feed_url: Option<&'static str>,
    pub app_version: &'static str,
    pub force_update_on_startup: bool,
}

impl Default for DistributionMeta {
    fn default() -> Self {
        Self {
            autostart_app_name: hanbao_platform::autostart::AUTOSTART_APP_NAME,
            legacy_autostart_names: &[hanbao_platform::autostart::AUTOSTART_PRO_APP_NAME],
            default_update_feed_url: Some(crate::updater::DEFAULT_GITHUB_RELEASES_URL),
            app_version: env!("CARGO_PKG_VERSION"),
            force_update_on_startup: false,
        }
    }
}

/// Extension hook trait allowing private overlays (e.g. `hanbao-pro`) to
/// inject proprietary plugins, runtime tasks, and capabilities without
/// introducing upstream dependencies into the open-core crate.
pub trait ProExtension: Send + Sync + 'static {
    fn capabilities(&self) -> ProCapabilities {
        ProCapabilities::default()
    }

    fn autostart_app_name(&self) -> &'static str {
        hanbao_platform::autostart::AUTOSTART_APP_NAME
    }

    fn legacy_autostart_names(&self) -> &'static [&'static str] {
        &[hanbao_platform::autostart::AUTOSTART_PRO_APP_NAME]
    }

    fn default_update_feed_url(&self) -> Option<&'static str> {
        Some(crate::updater::DEFAULT_GITHUB_RELEASES_URL)
    }

    fn app_version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }

    fn force_update_on_startup(&self) -> bool {
        false
    }

    fn distribution_meta(&self) -> DistributionMeta {
        DistributionMeta {
            autostart_app_name: self.autostart_app_name(),
            legacy_autostart_names: self.legacy_autostart_names(),
            default_update_feed_url: self.default_update_feed_url(),
            app_version: self.app_version(),
            force_update_on_startup: self.force_update_on_startup(),
        }
    }

    fn configure_builder(&self, builder: Builder<Wry>) -> Builder<Wry> {
        builder
    }

    fn on_setup(&self, _app: &AppHandle, _state: &Arc<AppState>) {}

    fn on_exit(&self) {}
}

pub struct NoopExtension;

impl ProExtension for NoopExtension {}

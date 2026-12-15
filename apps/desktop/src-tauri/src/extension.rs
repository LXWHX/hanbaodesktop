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
            distribution: if cfg!(feature = "lite") {
                "lite"
            } else {
                "community"
            },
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

    fn configure_builder(&self, builder: Builder<Wry>) -> Builder<Wry> {
        builder
    }

    fn on_setup(&self, _app: &AppHandle, _state: &Arc<AppState>) {}

    fn on_exit(&self) {}
}

pub struct NoopExtension;

impl ProExtension for NoopExtension {}

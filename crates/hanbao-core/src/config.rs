use crate::events::DockEdge;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const CONFIG_SCHEMA_VERSION: u32 = 1;
pub const STATE_SCHEMA_VERSION: u32 = 1;

pub const ALLOWED_PALETTES: [&str; 8] = [
    "teal", "butter", "pink", "dusk", "lilac", "slate", "black", "blue",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppConfig {
    pub schema_version: u32,
    pub onboarding_completed: bool,
    pub pet: PetConfig,
    pub modules: HashMap<String, ModuleConfig>,
    pub general: GeneralConfig,
    #[serde(default)]
    pub battery_widget: BatteryWidgetConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut modules = HashMap::new();
        modules.insert(
            "sysinfo".to_string(),
            ModuleConfig {
                enabled: true,
                settings: serde_json::json!({ "interval_ms": 2000 }),
            },
        );
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            onboarding_completed: false,
            pet: PetConfig::default(),
            modules,
            general: GeneralConfig::default(),
            battery_widget: BatteryWidgetConfig::default(),
        }
    }
}

impl AppConfig {
    pub fn sanitize(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = CONFIG_SCHEMA_VERSION;
        }
        if !ALLOWED_PALETTES.contains(&self.pet.palette.as_str()) {
            self.pet.palette = "teal".to_string();
        }
        self.pet.idle_fps = match self.pet.idle_fps {
            10 | 20 | 30 | 60 => self.pet.idle_fps,
            _ => 30,
        };
        self.pet.size_px = self.pet.size_px.clamp(120, 360);
        self.battery_widget.low_battery_threshold =
            self.battery_widget.low_battery_threshold.clamp(5, 50);
        let mut clean_colors = HashMap::new();
        for (id, color) in &self.battery_widget.device_colors {
            if let Some(norm) = normalize_hex_color(color) {
                clean_colors.insert(id.clone(), norm);
            }
        }
        self.battery_widget.device_colors = clean_colors;
        let defaults = default_page_order();
        if self.general.page_order.is_empty() {
            self.general.page_order = defaults;
        } else {
            for id in defaults {
                if !self.general.page_order.contains(&id) {
                    self.general.page_order.push(id);
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PetConfig {
    pub palette: String,
    pub x: f64,
    pub y: f64,
    pub display_id: Option<String>,
    pub idle_fps: u32,
    pub size_px: u32,
    #[serde(default = "default_true")]
    pub hover_island_enabled: bool,
    #[serde(default = "default_true")]
    pub ambient_bubble_enabled: bool,
    #[serde(default = "default_true")]
    pub night_sleep_enabled: bool,
}

impl Default for PetConfig {
    fn default() -> Self {
        Self {
            palette: "teal".to_string(),
            x: 120.0,
            y: 120.0,
            display_id: None,
            idle_fps: 30,
            size_px: 220,
            hover_island_enabled: true,
            ambient_bubble_enabled: true,
            night_sleep_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ModuleConfig {
    pub enabled: bool,
    pub settings: serde_json::Value,
}

impl Default for ModuleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            settings: serde_json::Value::Object(Default::default()),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum IslandLayoutMode {
    #[default]
    Single,
    Grid,
}

fn default_true() -> bool {
    true
}

fn default_page_order() -> Vec<String> {
    vec![
        "sysinfo".to_string(),
        "wireless-battery".to_string(),
        "media-smtc".to_string(),
        "weather".to_string(),
        "pomodoro-focus".to_string(),
        "health-reminder".to_string(),
        "clipboard-shelf".to_string(),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AvoidAppEntry {
    pub process_name: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GeneralConfig {
    pub autostart: bool,
    pub toggle_island_shortcut: String,
    pub coexistence_mode: bool,
    pub island_layout: IslandLayoutMode,
    #[serde(default)]
    pub clock_12h: bool,
    #[serde(default)]
    pub clock_seconds: bool,
    #[serde(default)]
    pub show_date_in_capsule: bool,
    #[serde(default = "default_true")]
    pub show_mascot_in_capsule: bool,
    #[serde(default)]
    pub minimal_capsule: bool,
    #[serde(default = "default_true")]
    pub show_page_shortcuts: bool,
    #[serde(default)]
    pub hide_page_arrows: bool,
    #[serde(default)]
    pub capsule_hidden_modules: Vec<String>,
    #[serde(default = "default_page_order")]
    pub page_order: Vec<String>,
    #[serde(default)]
    pub hide_from_capture: bool,
    #[serde(default)]
    pub auto_avoid: bool,
    #[serde(default = "default_true")]
    pub avoid_browsers: bool,
    #[serde(default = "default_true")]
    pub avoid_fullscreen: bool,
    #[serde(default)]
    pub avoid_apps: Vec<AvoidAppEntry>,
    #[serde(default)]
    pub oled_pixel_shift: bool,
    #[serde(default)]
    pub hidden_sidebar_modules: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BatteryResidentLocation {
    Island,
    Taskbar,
    #[default]
    Both,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BatteryResidentStyle {
    #[default]
    Ring,
    Pill,
    Bar,
    Minimal,
    Vertical,
}

pub fn normalize_hex_color(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() == 7
        && trimmed.starts_with('#')
        && trimmed[1..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        Some(trimmed.to_ascii_uppercase())
    } else {
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct BatteryWidgetConfig {
    pub location: BatteryResidentLocation,
    pub style: BatteryResidentStyle,
    pub pinned_device_ids: Vec<String>,
    pub low_battery_threshold: u8,
    pub taskbar_show_percent: bool,
    #[serde(default)]
    pub device_colors: HashMap<String, String>,
}

impl Default for BatteryWidgetConfig {
    fn default() -> Self {
        Self {
            location: BatteryResidentLocation::Both,
            style: BatteryResidentStyle::Ring,
            pinned_device_ids: Vec::new(),
            low_battery_threshold: 20,
            taskbar_show_percent: true,
            device_colors: HashMap::new(),
        }
    }
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            autostart: false,
            toggle_island_shortcut: "Alt+Space".to_string(),
            coexistence_mode: false,
            island_layout: IslandLayoutMode::Single,
            clock_12h: false,
            clock_seconds: false,
            show_date_in_capsule: false,
            show_mascot_in_capsule: true,
            minimal_capsule: false,
            show_page_shortcuts: true,
            hide_page_arrows: false,
            capsule_hidden_modules: Vec::new(),
            page_order: default_page_order(),
            hide_from_capture: false,
            auto_avoid: false,
            avoid_browsers: true,
            avoid_fullscreen: true,
            avoid_apps: Vec::new(),
            oled_pixel_shift: false,
            hidden_sidebar_modules: Vec::new(),
        }
    }
}

/// Persisted lightweight runtime state (`state.json`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppRuntimeState {
    pub schema_version: u32,
    pub pet_visible: bool,
    pub last_form: String,
    pub last_x: f64,
    pub last_y: f64,
    pub docked: bool,
    pub dock_edge: DockEdge,
    pub dock_ratio: f64,
}

impl Default for AppRuntimeState {
    fn default() -> Self {
        Self {
            schema_version: STATE_SCHEMA_VERSION,
            pet_visible: true,
            last_form: "full".to_string(),
            last_x: 120.0,
            last_y: 120.0,
            docked: false,
            dock_edge: DockEdge::Top,
            dock_ratio: 0.5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_device_colors_roundtrip_and_sanitize() {
        let mut cfg = AppConfig::default();
        cfg.battery_widget
            .device_colors
            .insert("mouse-1".to_string(), " #00b8fc ".to_string());
        cfg.battery_widget
            .device_colors
            .insert("bad-1".to_string(), "not-a-color".to_string());
        cfg.battery_widget
            .device_colors
            .insert("bad-2".to_string(), "#12345G".to_string());
        cfg.sanitize();

        assert_eq!(
            cfg.battery_widget.device_colors.get("mouse-1").map(String::as_str),
            Some("#00B8FC")
        );
        assert!(!cfg.battery_widget.device_colors.contains_key("bad-1"));
        assert!(!cfg.battery_widget.device_colors.contains_key("bad-2"));

        let json = serde_json::to_string(&cfg).unwrap();
        let back: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.battery_widget.device_colors, cfg.battery_widget.device_colors);
    }

    #[test]
    fn battery_resident_style_vertical_roundtrip() {
        let mut cfg = AppConfig::default();
        cfg.battery_widget.style = BatteryResidentStyle::Vertical;
        cfg.sanitize();
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains(r#""style":"vertical""#));
        let back: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.battery_widget.style, BatteryResidentStyle::Vertical);
    }
}

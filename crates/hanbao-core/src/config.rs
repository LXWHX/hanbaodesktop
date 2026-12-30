use crate::events::DockEdge;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const CONFIG_SCHEMA_VERSION: u32 = 1;
pub const STATE_SCHEMA_VERSION: u32 = 1;

pub const ALLOWED_PALETTES: [&str; 8] = [
    "teal", "butter", "pink", "dusk", "lilac", "slate", "black", "blue",
];

pub const ALLOWED_PASSTHROUGH_KEYS: [&str; 15] = [
    "Alt", "Ctrl", "Shift", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11",
    "F12",
];

pub fn normalize_passthrough_key(raw: &str) -> String {
    let trimmed = raw.trim();
    ALLOWED_PASSTHROUGH_KEYS
        .iter()
        .find(|k| k.eq_ignore_ascii_case(trimmed))
        .copied()
        .unwrap_or("Alt")
        .to_string()
}

pub const ALLOWED_ORBIT_TUNNEL_MODULES: [&str; 10] = [
    "clock",
    "pomodoro-focus",
    "sysinfo",
    "weather",
    "wireless-battery",
    "health-water",
    "health-sedentary",
    "clipboard-shelf",
    "ai-quota",
    "media-smtc",
];

pub const ALLOWED_ORBIT_RING_MODULES: [&str; 9] = [
    "sysinfo",
    "wireless-battery",
    "weather",
    "health-water",
    "health-sedentary",
    "pomodoro-focus",
    "clipboard-shelf",
    "ai-quota",
    "media-smtc",
];

pub const ALLOWED_PERF_METRICS: [&str; 9] = [
    "cpu",
    "gpu",
    "ram",
    "vram",
    "gpu_temp",
    "upload",
    "download",
    "read",
    "write",
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PerfBarStyle {
    #[default]
    Gauges,
    Custom,
    Cores,
    Pulse,
    Network,
    Dashboard,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PetIslandMode {
    Off,
    Hover,
    #[default]
    Orbit,
}

pub fn default_orbit_tunnel_modules() -> Vec<String> {
    vec![
        "clock".to_string(),
        "pomodoro-focus".to_string(),
    ]
}

pub fn default_orbit_tunnel_order() -> Vec<String> {
    ALLOWED_ORBIT_TUNNEL_MODULES
        .iter()
        .map(|s| s.to_string())
        .collect()
}

pub fn default_orbit_ring_modules() -> Vec<String> {
    ALLOWED_ORBIT_RING_MODULES
        .iter()
        .map(|s| s.to_string())
        .collect()
}

pub fn default_orbit_ring_order() -> Vec<String> {
    ALLOWED_ORBIT_RING_MODULES
        .iter()
        .map(|s| s.to_string())
        .collect()
}

pub fn default_perf_custom_metrics() -> Vec<String> {
    vec!["cpu".to_string(), "gpu".to_string(), "ram".to_string()]
}

pub fn default_perf_metric_order() -> Vec<String> {
    ALLOWED_PERF_METRICS
        .iter()
        .map(|s| s.to_string())
        .collect()
}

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
                enabled: false,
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
        self.pet.hover_island_enabled = self.pet.pet_island_mode != PetIslandMode::Off;
        let expand_orbit_list = |src: &[String], allowed: &[&str], split_legacy: bool| {
            let mut out = Vec::new();
            let mut push_if_valid = |candidate: &str| {
                if allowed.contains(&candidate) && !out.iter().any(|x: &String| x == candidate) {
                    out.push(candidate.to_string());
                }
            };
            for id in src {
                if id == "health-reminder" {
                    push_if_valid("health-water");
                    if split_legacy {
                        push_if_valid("health-sedentary");
                    }
                } else {
                    push_if_valid(id);
                }
            }
            out
        };

        let mut clean_tunnel = expand_orbit_list(
            &self.pet.orbit_tunnel_modules,
            &ALLOWED_ORBIT_TUNNEL_MODULES,
            false,
        );
        clean_tunnel.truncate(3);
        self.pet.orbit_tunnel_modules = clean_tunnel;

        let mut clean_tunnel_order = expand_orbit_list(
            &self.pet.orbit_tunnel_order,
            &ALLOWED_ORBIT_TUNNEL_MODULES,
            true,
        );
        for id in ALLOWED_ORBIT_TUNNEL_MODULES {
            let s = id.to_string();
            if !clean_tunnel_order.contains(&s) {
                clean_tunnel_order.push(s);
            }
        }
        self.pet.orbit_tunnel_order = clean_tunnel_order;

        self.pet.orbit_ring_modules = expand_orbit_list(
            &self.pet.orbit_ring_modules,
            &ALLOWED_ORBIT_RING_MODULES,
            true,
        );

        let mut clean_ring_order = expand_orbit_list(
            &self.pet.orbit_ring_order,
            &ALLOWED_ORBIT_RING_MODULES,
            true,
        );
        for id in ALLOWED_ORBIT_RING_MODULES {
            let s = id.to_string();
            if !clean_ring_order.contains(&s) {
                clean_ring_order.push(s);
            }
        }
        self.pet.orbit_ring_order = clean_ring_order;

        let mut clean_perf_metrics = Vec::new();
        for id in &self.general.perf_custom_metrics {
            if ALLOWED_PERF_METRICS.contains(&id.as_str()) && !clean_perf_metrics.contains(id) {
                clean_perf_metrics.push(id.clone());
            }
        }
        self.general.perf_custom_metrics = clean_perf_metrics;

        let mut clean_perf_order = Vec::new();
        for id in &self.general.perf_metric_order {
            if ALLOWED_PERF_METRICS.contains(&id.as_str()) && !clean_perf_order.contains(id) {
                clean_perf_order.push(id.clone());
            }
        }
        for id in ALLOWED_PERF_METRICS {
            let s = id.to_string();
            if !clean_perf_order.contains(&s) {
                clean_perf_order.push(s);
            }
        }
        self.general.perf_metric_order = clean_perf_order;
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
        self.general.mouse_passthrough_key =
            normalize_passthrough_key(&self.general.mouse_passthrough_key);
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct PetConfigWire {
    pub palette: String,
    pub x: f64,
    pub y: f64,
    pub display_id: Option<String>,
    pub idle_fps: u32,
    pub size_px: u32,
    pub hover_island_enabled: Option<bool>,
    pub pet_island_mode: Option<PetIslandMode>,
    #[serde(default = "default_orbit_tunnel_modules")]
    pub orbit_tunnel_modules: Vec<String>,
    #[serde(default = "default_orbit_tunnel_order")]
    pub orbit_tunnel_order: Vec<String>,
    #[serde(default = "default_orbit_ring_modules")]
    pub orbit_ring_modules: Vec<String>,
    #[serde(default = "default_orbit_ring_order")]
    pub orbit_ring_order: Vec<String>,
    #[serde(default = "default_true")]
    pub orbit_auto_rotate: bool,
    #[serde(default = "default_true")]
    pub ambient_bubble_enabled: bool,
    #[serde(default = "default_true")]
    pub night_sleep_enabled: bool,
}

impl Default for PetConfigWire {
    fn default() -> Self {
        Self {
            palette: "teal".to_string(),
            x: 120.0,
            y: 120.0,
            display_id: None,
            idle_fps: 30,
            size_px: 220,
            hover_island_enabled: None,
            pet_island_mode: None,
            orbit_tunnel_modules: default_orbit_tunnel_modules(),
            orbit_tunnel_order: default_orbit_tunnel_order(),
            orbit_ring_modules: default_orbit_ring_modules(),
            orbit_ring_order: default_orbit_ring_order(),
            orbit_auto_rotate: true,
            ambient_bubble_enabled: true,
            night_sleep_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(from = "PetConfigWire")]
pub struct PetConfig {
    pub palette: String,
    pub x: f64,
    pub y: f64,
    pub display_id: Option<String>,
    pub idle_fps: u32,
    pub size_px: u32,
    pub hover_island_enabled: bool,
    pub pet_island_mode: PetIslandMode,
    pub orbit_tunnel_modules: Vec<String>,
    pub orbit_tunnel_order: Vec<String>,
    pub orbit_ring_modules: Vec<String>,
    pub orbit_ring_order: Vec<String>,
    pub orbit_auto_rotate: bool,
    pub ambient_bubble_enabled: bool,
    pub night_sleep_enabled: bool,
}

impl From<PetConfigWire> for PetConfig {
    fn from(wire: PetConfigWire) -> Self {
        let mode = match wire.pet_island_mode {
            Some(m) => m,
            None => match wire.hover_island_enabled {
                Some(false) => PetIslandMode::Off,
                Some(true) => PetIslandMode::Hover,
                None => PetIslandMode::Orbit,
            },
        };
        Self {
            palette: wire.palette,
            x: wire.x,
            y: wire.y,
            display_id: wire.display_id,
            idle_fps: wire.idle_fps,
            size_px: wire.size_px,
            hover_island_enabled: mode != PetIslandMode::Off,
            pet_island_mode: mode,
            orbit_tunnel_modules: wire.orbit_tunnel_modules,
            orbit_tunnel_order: wire.orbit_tunnel_order,
            orbit_ring_modules: wire.orbit_ring_modules,
            orbit_ring_order: wire.orbit_ring_order,
            orbit_auto_rotate: wire.orbit_auto_rotate,
            ambient_bubble_enabled: wire.ambient_bubble_enabled,
            night_sleep_enabled: wire.night_sleep_enabled,
        }
    }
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
            pet_island_mode: PetIslandMode::Orbit,
            orbit_tunnel_modules: default_orbit_tunnel_modules(),
            orbit_tunnel_order: default_orbit_tunnel_order(),
            orbit_ring_modules: default_orbit_ring_modules(),
            orbit_ring_order: default_orbit_ring_order(),
            orbit_auto_rotate: true,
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
    Bento,
    Sidebar,
    Stack,
    Tabs,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum IslandPanelStyle {
    #[default]
    Instrument,
    Glass,
    Minimal,
    Hud,
    Card,
}

fn default_true() -> bool {
    true
}

fn default_passthrough_key() -> String {
    "Alt".to_string()
}

fn default_notification_duration_secs() -> u8 {
    8
}

fn default_page_order() -> Vec<String> {
    vec![
        "sysinfo".to_string(),
        "wireless-battery".to_string(),
        "weather".to_string(),
        "pomodoro-focus".to_string(),
        "health-reminder".to_string(),
        "clipboard-shelf".to_string(),
        "ai-quota".to_string(),
        "live-pay".to_string(),
        "word-cards".to_string(),
        "media-smtc".to_string(),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AvoidAppEntry {
    pub process_name: String,
    pub display_name: String,
    #[serde(default)]
    pub package_family_name: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MascotCapsulePosition {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardShelfLayout {
    #[default]
    Vertical,
    Horizontal,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GeneralConfig {
    pub autostart: bool,
    pub toggle_island_shortcut: String,
    pub coexistence_mode: bool,
    pub island_layout: IslandLayoutMode,
    #[serde(default)]
    pub island_panel_style: IslandPanelStyle,
    #[serde(default)]
    pub clock_12h: bool,
    #[serde(default)]
    pub clock_seconds: bool,
    #[serde(default)]
    pub show_date_in_capsule: bool,
    #[serde(default = "default_true")]
    pub show_mascot_in_capsule: bool,
    #[serde(default)]
    pub mascot_capsule_position: MascotCapsulePosition,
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
    #[serde(default)]
    pub perf_bar_style: PerfBarStyle,
    #[serde(default = "default_perf_custom_metrics")]
    pub perf_custom_metrics: Vec<String>,
    #[serde(default = "default_perf_metric_order")]
    pub perf_metric_order: Vec<String>,
    #[serde(default)]
    pub mouse_passthrough_enabled: bool,
    #[serde(default = "default_passthrough_key")]
    pub mouse_passthrough_key: String,
    #[serde(default = "default_true")]
    pub fullscreen_game_guard: bool,
    #[serde(default)]
    pub hover_open_module: bool,
    #[serde(default)]
    pub hover_page_nav: bool,
    #[serde(default)]
    pub clipboard_shelf_layout: ClipboardShelfLayout,
    #[serde(default = "default_true")]
    pub caps_lock_hud: bool,
    #[serde(default = "default_true")]
    pub input_language_hud: bool,
    #[serde(default)]
    pub mcp_enabled: bool,
    #[serde(default)]
    pub update_feed_url: String,
    #[serde(default)]
    pub click_to_expand: bool,
    #[serde(default)]
    pub minimal_hover_wide: bool,
    #[serde(default)]
    pub follow_mouse_display: bool,
    #[serde(default)]
    pub clock_timezone: String,
    #[serde(default)]
    pub perf_ring_metrics: Vec<String>,
    #[serde(default = "default_true")]
    pub edge_glow_enabled: bool,
    #[serde(default = "default_notification_duration_secs")]
    pub notification_duration_secs: u8,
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
            island_panel_style: IslandPanelStyle::Instrument,
            clock_12h: false,
            clock_seconds: false,
            show_date_in_capsule: false,
            show_mascot_in_capsule: true,
            mascot_capsule_position: MascotCapsulePosition::Left,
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
            perf_bar_style: PerfBarStyle::Gauges,
            perf_custom_metrics: default_perf_custom_metrics(),
            perf_metric_order: default_perf_metric_order(),
            mouse_passthrough_enabled: false,
            mouse_passthrough_key: default_passthrough_key(),
            fullscreen_game_guard: true,
            hover_open_module: false,
            hover_page_nav: false,
            clipboard_shelf_layout: ClipboardShelfLayout::Vertical,
            caps_lock_hud: true,
            input_language_hud: true,
            mcp_enabled: false,
            update_feed_url: String::new(),
            click_to_expand: false,
            minimal_hover_wide: false,
            follow_mouse_display: false,
            clock_timezone: String::new(),
            perf_ring_metrics: Vec::new(),
            edge_glow_enabled: true,
            notification_duration_secs: default_notification_duration_secs(),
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
    #[serde(default)]
    pub dock_monitor_anchor: Option<(i32, i32)>,
    #[serde(default)]
    pub last_island_page: Option<String>,
    #[serde(default)]
    pub lyrics_overlay_anchor: Option<(i32, i32)>,
    #[serde(default = "default_lyrics_ratio_x")]
    pub lyrics_overlay_ratio_x: f64,
    #[serde(default = "default_lyrics_ratio_y")]
    pub lyrics_overlay_ratio_y: f64,
}

fn default_lyrics_ratio_x() -> f64 {
    0.5
}

fn default_lyrics_ratio_y() -> f64 {
    0.88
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
            dock_monitor_anchor: None,
            last_island_page: None,
            lyrics_overlay_anchor: None,
            lyrics_overlay_ratio_x: default_lyrics_ratio_x(),
            lyrics_overlay_ratio_y: default_lyrics_ratio_y(),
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

    #[test]
    fn pet_island_mode_legacy_migration_and_sanitize() {
        let legacy_off: PetConfig =
            serde_json::from_str(r#"{"hover_island_enabled":false}"#).unwrap();
        assert_eq!(legacy_off.pet_island_mode, PetIslandMode::Off);
        assert!(!legacy_off.hover_island_enabled);

        let legacy_on: PetConfig =
            serde_json::from_str(r#"{"hover_island_enabled":true}"#).unwrap();
        assert_eq!(legacy_on.pet_island_mode, PetIslandMode::Hover);
        assert!(legacy_on.hover_island_enabled);

        let def = PetConfig::default();
        assert_eq!(def.pet_island_mode, PetIslandMode::Orbit);
        assert!(def.orbit_auto_rotate);

        let empty_wire: PetConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(empty_wire.pet_island_mode, PetIslandMode::Orbit);
        assert!(empty_wire.orbit_auto_rotate);

        let mut cfg = AppConfig::default();
        cfg.pet.pet_island_mode = PetIslandMode::Orbit;
        cfg.pet.hover_island_enabled = false;
        cfg.pet.orbit_tunnel_modules = vec![
            "clock".to_string(),
            "invalid-mod".to_string(),
            "clock".to_string(),
            "weather".to_string(),
        ];
        cfg.sanitize();
        assert!(cfg.pet.hover_island_enabled);
        assert_eq!(
            cfg.pet.orbit_tunnel_modules,
            vec!["clock".to_string(), "weather".to_string()]
        );

        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains(r#""pet_island_mode":"orbit""#));
        let back: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.pet.pet_island_mode, PetIslandMode::Orbit);
        assert_eq!(
            back.pet.orbit_tunnel_modules,
            vec!["clock".to_string(), "weather".to_string()]
        );
    }

    #[test]
    fn perf_bar_style_and_tunnel_order_roundtrip_and_sanitize() {
        let mut cfg = AppConfig::default();
        cfg.general.perf_bar_style = PerfBarStyle::Dashboard;
        cfg.general.perf_custom_metrics = vec![
            "cpu".to_string(),
            "bogus".to_string(),
            "cpu".to_string(),
            "vram".to_string(),
        ];
        cfg.general.perf_metric_order = vec!["write".to_string(), "invalid".to_string()];
        cfg.pet.orbit_tunnel_modules = vec![
            "clock".to_string(),
            "weather".to_string(),
            "sysinfo".to_string(),
            "wireless-battery".to_string(),
        ];
        cfg.pet.orbit_tunnel_order = vec!["sysinfo".to_string(), "invalid".to_string()];
        cfg.pet.orbit_ring_modules = vec![
            "weather".to_string(),
            "clock".to_string(),
            "weather".to_string(),
            "sysinfo".to_string(),
        ];
        cfg.pet.orbit_ring_order = vec!["clipboard-shelf".to_string(), "bogus".to_string()];
        cfg.pet.orbit_auto_rotate = false;
        cfg.sanitize();

        assert_eq!(
            cfg.general.perf_custom_metrics,
            vec!["cpu".to_string(), "vram".to_string()]
        );
        assert_eq!(cfg.general.perf_metric_order.len(), ALLOWED_PERF_METRICS.len());
        assert_eq!(cfg.general.perf_metric_order[0], "write");
        assert_eq!(
            cfg.pet.orbit_tunnel_modules,
            vec![
                "clock".to_string(),
                "weather".to_string(),
                "sysinfo".to_string()
            ]
        );
        assert_eq!(
            cfg.pet.orbit_tunnel_order.len(),
            ALLOWED_ORBIT_TUNNEL_MODULES.len()
        );
        assert_eq!(cfg.pet.orbit_tunnel_order[0], "sysinfo");
        assert_eq!(
            cfg.pet.orbit_ring_modules,
            vec!["weather".to_string(), "sysinfo".to_string()]
        );
        assert_eq!(
            cfg.pet.orbit_ring_order.len(),
            ALLOWED_ORBIT_RING_MODULES.len()
        );
        assert_eq!(cfg.pet.orbit_ring_order[0], "clipboard-shelf");
        assert!(!cfg.pet.orbit_auto_rotate);

        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains(r#""perf_bar_style":"dashboard""#));
        let back: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.general.perf_bar_style, PerfBarStyle::Dashboard);
        assert_eq!(back.general.perf_custom_metrics, cfg.general.perf_custom_metrics);
        assert_eq!(back.pet.orbit_tunnel_order, cfg.pet.orbit_tunnel_order);
        assert_eq!(back.pet.orbit_ring_modules, cfg.pet.orbit_ring_modules);
        assert_eq!(back.pet.orbit_ring_order, cfg.pet.orbit_ring_order);
        assert!(!back.pet.orbit_auto_rotate);
    }

    #[test]
    fn legacy_health_reminder_orbit_splits_cleanly() {
        let mut cfg = AppConfig::default();
        cfg.pet.orbit_tunnel_modules = vec!["clock".to_string(), "health-reminder".to_string()];
        cfg.pet.orbit_tunnel_order = vec!["clock".to_string(), "health-reminder".to_string()];
        cfg.pet.orbit_ring_modules = vec!["sysinfo".to_string(), "health-reminder".to_string()];
        cfg.pet.orbit_ring_order = vec!["sysinfo".to_string(), "health-reminder".to_string()];
        cfg.sanitize();

        assert_eq!(
            cfg.pet.orbit_tunnel_modules,
            vec!["clock".to_string(), "health-water".to_string()]
        );
        assert_eq!(
            &cfg.pet.orbit_tunnel_order[..3],
            &["clock".to_string(), "health-water".to_string(), "health-sedentary".to_string()]
        );
        assert_eq!(
            cfg.pet.orbit_ring_modules,
            vec![
                "sysinfo".to_string(),
                "health-water".to_string(),
                "health-sedentary".to_string(),
            ]
        );
        assert_eq!(
            &cfg.pet.orbit_ring_order[..3],
            &["sysinfo".to_string(), "health-water".to_string(), "health-sedentary".to_string()]
        );
    }

    #[test]
    fn v0675_synced_general_config_defaults_and_sanitize() {
        let legacy: GeneralConfig = serde_json::from_str("{}").unwrap();
        assert!(!legacy.mouse_passthrough_enabled);
        assert_eq!(legacy.mouse_passthrough_key, "Alt");
        assert!(legacy.fullscreen_game_guard);

        assert_eq!(normalize_passthrough_key(" alt "), "Alt");
        assert_eq!(normalize_passthrough_key("f9"), "F9");
        assert_eq!(normalize_passthrough_key("Ctrl"), "Ctrl");
        assert_eq!(normalize_passthrough_key("Space"), "Alt");

        let mut cfg = AppConfig::default();
        cfg.general.mouse_passthrough_enabled = true;
        cfg.general.mouse_passthrough_key = "f12".to_string();
        cfg.general.fullscreen_game_guard = false;
        cfg.sanitize();
        assert_eq!(cfg.general.mouse_passthrough_key, "F12");

        cfg.general.mouse_passthrough_key = "InvalidKey".to_string();
        cfg.sanitize();
        assert_eq!(cfg.general.mouse_passthrough_key, "Alt");
    }

    #[test]
    fn island_layout_and_panel_style_roundtrip_and_ai_quota_orbit() {
        let layouts = [
            (IslandLayoutMode::Single, "single"),
            (IslandLayoutMode::Grid, "grid"),
            (IslandLayoutMode::Bento, "bento"),
            (IslandLayoutMode::Sidebar, "sidebar"),
            (IslandLayoutMode::Stack, "stack"),
            (IslandLayoutMode::Tabs, "tabs"),
        ];
        for (layout, wire) in layouts {
            let mut cfg = AppConfig::default();
            cfg.general.island_layout = layout;
            cfg.sanitize();
            let json = serde_json::to_string(&cfg).unwrap();
            assert!(json.contains(&format!(r#""island_layout":"{}""#, wire)));
            let back: AppConfig = serde_json::from_str(&json).unwrap();
            assert_eq!(back.general.island_layout, layout);
        }

        let styles = [
            (IslandPanelStyle::Instrument, "instrument"),
            (IslandPanelStyle::Glass, "glass"),
            (IslandPanelStyle::Minimal, "minimal"),
            (IslandPanelStyle::Hud, "hud"),
            (IslandPanelStyle::Card, "card"),
        ];
        for (style, wire) in styles {
            let mut cfg = AppConfig::default();
            cfg.general.island_panel_style = style;
            cfg.sanitize();
            let json = serde_json::to_string(&cfg).unwrap();
            assert!(json.contains(&format!(r#""island_panel_style":"{}""#, wire)));
            let back: AppConfig = serde_json::from_str(&json).unwrap();
            assert_eq!(back.general.island_panel_style, style);
        }

        let mut cfg = AppConfig::default();
        cfg.pet.orbit_tunnel_modules = vec!["ai-quota".to_string(), "clock".to_string()];
        cfg.pet.orbit_ring_modules = vec!["ai-quota".to_string(), "sysinfo".to_string()];
        cfg.sanitize();
        assert_eq!(cfg.pet.orbit_tunnel_modules, vec!["ai-quota", "clock"]);
        assert_eq!(cfg.pet.orbit_ring_modules, vec!["ai-quota", "sysinfo"]);
        assert!(cfg.general.page_order.contains(&"ai-quota".to_string()));
    }

    #[test]
    fn sanitize_strips_unsupported_orbit_modules() {
        let mut cfg = AppConfig::default();
        cfg.pet.orbit_tunnel_modules = vec![
            "clock".to_string(),
            "live-pay".to_string(),
            "word-cards".to_string(),
        ];
        cfg.pet.orbit_tunnel_order = vec![
            "live-pay".to_string(),
            "word-cards".to_string(),
            "clock".to_string(),
        ];
        cfg.pet.orbit_ring_modules = vec![
            "sysinfo".to_string(),
            "live-pay".to_string(),
            "word-cards".to_string(),
        ];
        cfg.pet.orbit_ring_order = vec![
            "word-cards".to_string(),
            "live-pay".to_string(),
            "weather".to_string(),
        ];
        cfg.sanitize();

        assert_eq!(cfg.pet.orbit_tunnel_modules, vec!["clock".to_string()]);
        assert_eq!(cfg.pet.orbit_ring_modules, vec!["sysinfo".to_string()]);
        assert!(!cfg.pet.orbit_tunnel_order.contains(&"live-pay".to_string()));
        assert!(!cfg.pet.orbit_tunnel_order.contains(&"word-cards".to_string()));
        assert!(!cfg.pet.orbit_ring_order.contains(&"live-pay".to_string()));
        assert!(!cfg.pet.orbit_ring_order.contains(&"word-cards".to_string()));
        assert_eq!(cfg.pet.orbit_tunnel_order[0], "clock");
        assert_eq!(cfg.pet.orbit_ring_order[0], "weather");
    }

    #[test]
    fn legacy_general_config_gets_new_defaults() {
        let cfg: AppConfig = serde_json::from_str(r#"{"general":{}}"#).unwrap();
        assert!(!cfg.general.click_to_expand);
        assert!(!cfg.general.minimal_hover_wide);
        assert!(!cfg.general.follow_mouse_display);
        assert_eq!(cfg.general.clock_timezone, "");
        assert!(cfg.general.perf_ring_metrics.is_empty());
        assert!(cfg.general.edge_glow_enabled);
        assert_eq!(cfg.general.notification_duration_secs, 8);
        let entry: AvoidAppEntry =
            serde_json::from_str(r#"{"process_name":"app.exe","display_name":"App"}"#).unwrap();
        assert_eq!(entry.package_family_name, None);
    }

    #[test]
    fn runtime_state_dock_monitor_anchor_roundtrip_and_compat() {
        let mut rt = AppRuntimeState::default();
        assert_eq!(rt.dock_monitor_anchor, None);

        rt.dock_monitor_anchor = Some((-960, 540));
        let json = serde_json::to_string(&rt).unwrap();
        let back: AppRuntimeState = serde_json::from_str(&json).unwrap();
        assert_eq!(back.dock_monitor_anchor, Some((-960, 540)));

        let legacy: AppRuntimeState = serde_json::from_str(
            r#"{"schema_version":1,"pet_visible":true,"last_form":"full","last_x":100.0,"last_y":100.0,"docked":true,"dock_edge":"top","dock_ratio":0.5}"#,
        )
        .unwrap();
        assert_eq!(legacy.dock_monitor_anchor, None);
    }
}

use crate::config::AppConfig;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum DockEdge {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PetForm {
    Full,
    Orb,
    Dot,
    Pip,
}

impl PetForm {
    pub fn as_str(&self) -> &'static str {
        match self {
            PetForm::Full => "full",
            PetForm::Orb => "orb",
            PetForm::Dot => "dot",
            PetForm::Pip => "pip",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModuleCategory {
    System,
    Productivity,
    Ai,
    Pet,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModuleManifest {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: ModuleCategory,
    pub icon: String,
    pub default_enabled: bool,
    pub requires_permissions: Vec<String>,
    pub phase: String,
    pub coming_soon: bool,
    pub overhead_hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModuleStatus {
    pub manifest: ModuleManifest,
    pub enabled: bool,
    pub running: bool,
    pub last_data: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProcMetricDto {
    pub name: String,
    pub cpu_percent: f32,
    pub memory_mb: u64,
    #[serde(default)]
    pub io_kbps: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GpuEngineDto {
    pub name: String,
    pub percent: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DiskVolumeDto {
    pub letter: String,
    pub used_gb: f64,
    pub total_gb: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SysinfoPayload {
    pub cpu_percent: f32,
    pub memory_used_mb: u64,
    pub memory_total_mb: u64,
    pub memory_percent: f32,
    pub timestamp_ms: u64,
    #[serde(default)]
    pub cpu_cores: Vec<f32>,
    #[serde(default)]
    pub cpu_cores_peak: Vec<f32>,
    #[serde(default)]
    pub cpu_freq_ghz: Option<f32>,
    #[serde(default)]
    pub cpu_kernel_percent: Option<f32>,
    #[serde(default)]
    pub cpu_history: Vec<f32>,
    #[serde(default)]
    pub mem_history: Vec<f32>,
    #[serde(default)]
    pub mem_apps_mb: u64,
    #[serde(default)]
    pub mem_kernel_mb: u64,
    #[serde(default)]
    pub mem_cache_mb: u64,
    #[serde(default)]
    pub mem_free_mb: u64,
    #[serde(default)]
    pub gpu_percent: Option<f32>,
    #[serde(default)]
    pub gpu_name: String,
    #[serde(default)]
    pub gpu_temp_c: Option<f32>,
    #[serde(default)]
    pub gpu_vram_used_mb: Option<u64>,
    #[serde(default)]
    pub gpu_vram_total_mb: Option<u64>,
    #[serde(default)]
    pub gpu_shared_used_mb: Option<u64>,
    #[serde(default)]
    pub gpu_shared_total_mb: Option<u64>,
    #[serde(default)]
    pub gpu_engines: Vec<GpuEngineDto>,
    #[serde(default)]
    pub gpu_history: Vec<f32>,
    #[serde(default)]
    pub disk_read_kbps: f64,
    #[serde(default)]
    pub disk_write_kbps: f64,
    #[serde(default)]
    pub disk_active_percent: Option<f32>,
    #[serde(default)]
    pub disk_read_history: Vec<f64>,
    #[serde(default)]
    pub disk_write_history: Vec<f64>,
    #[serde(default)]
    pub disk_volumes: Vec<DiskVolumeDto>,
    #[serde(default)]
    pub net_rx_kbps: f64,
    #[serde(default)]
    pub net_tx_kbps: f64,
    #[serde(default)]
    pub net_history: Vec<f64>,
    #[serde(default)]
    pub net_rx_history: Vec<f64>,
    #[serde(default)]
    pub net_tx_history: Vec<f64>,
    #[serde(default)]
    pub net_link_speed_bps: Option<u64>,
    #[serde(default)]
    pub net_total_rx_bytes: Option<u64>,
    #[serde(default)]
    pub net_total_tx_bytes: Option<u64>,
    #[serde(default)]
    pub top_cpu_procs: Vec<ProcMetricDto>,
    #[serde(default)]
    pub top_mem_procs: Vec<ProcMetricDto>,
    #[serde(default)]
    pub top_io_procs: Vec<ProcMetricDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BatteryHistorySampleDto {
    pub ts_ms: i64,
    pub percent: u8,
    pub charging: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WirelessBatteryDevice {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub percent: u8,
    pub charging: bool,
    pub connected: bool,
    pub source: String,
    pub estimated_minutes_left: Option<u32>,
    pub history: Vec<BatteryHistorySampleDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WirelessBatteryPayload {
    pub devices: Vec<WirelessBatteryDevice>,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LyricLineDto {
    pub time_secs: f32,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MediaSmtcPayload {
    pub has_session: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source_app: String,
    pub playing: bool,
    pub is_music: bool,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub cover_data_url: Option<String>,
    pub lyrics: Vec<LyricLineDto>,
    pub active_lyric_index: Option<usize>,
    pub synced_lyrics: bool,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WeatherDayDto {
    pub label: String,
    pub date: String,
    pub high_c: f32,
    pub low_c: f32,
    pub weather_code: u8,
    pub condition: String,
    pub rain_prob: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WeatherHourDto {
    pub time: String,
    pub hour: u8,
    pub temp_c: f32,
    pub weather_code: u8,
    pub rain_prob: u32,
    pub wind_kmh: f32,
    pub wind_dir_deg: u32,
    pub is_day: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WeatherPayload {
    pub city: String,
    pub temp_c: f32,
    pub feels_like_c: f32,
    pub humidity: u32,
    pub wind_kmh: f32,
    pub weather_code: u8,
    pub condition: String,
    pub is_day: bool,
    pub forecast: Vec<WeatherDayDto>,
    pub updated_at_ms: u64,
    pub error: Option<String>,
    #[serde(default)]
    pub sunrise: Option<String>,
    #[serde(default)]
    pub sunset: Option<String>,
    #[serde(default)]
    pub hourly: Vec<WeatherHourDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ClipboardEntryDto {
    pub id: i64,
    pub kind: String,
    pub preview: String,
    pub text_content: Option<String>,
    pub image_data_url: Option<String>,
    pub pinned: bool,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ShelfEntryDto {
    pub id: i64,
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub added_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ClipboardShelfPayload {
    pub clips: Vec<ClipboardEntryDto>,
    pub shelf: Vec<ShelfEntryDto>,
    pub search_query: String,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PomodoroFocusPayload {
    pub phase: String,
    pub running: bool,
    pub remaining_secs: u32,
    pub total_secs: u32,
    pub focus_minutes: u32,
    pub break_minutes: u32,
    pub water_interval_minutes: u32,
    pub sedentary_interval_minutes: u32,
    pub water_next_in_secs: u32,
    pub sedentary_next_in_secs: u32,
    pub completed_today: u32,
    pub focus_minutes_today: u32,
    pub active_reminder: Option<String>,
    pub updated_at_ms: u64,
    #[serde(default)]
    pub water_ml_today: u32,
    #[serde(default)]
    pub water_goal_ml: u32,
    #[serde(default)]
    pub water_hourly_ml: Vec<u32>,
    #[serde(default)]
    pub sedentary_elapsed_secs: u32,
    #[serde(default = "default_serving_ml")]
    pub water_serving_ml: u32,
    #[serde(default = "default_true")]
    pub water_remind_enabled: bool,
    #[serde(default = "default_true")]
    pub sedentary_remind_enabled: bool,
    #[serde(default)]
    pub lunch_rest_enabled: bool,
    #[serde(default)]
    pub water_pending: bool,
    #[serde(default)]
    pub sedentary_pending: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HealthReminderPayload {
    pub water_interval_minutes: u32,
    pub sedentary_interval_minutes: u32,
    pub water_next_in_secs: u32,
    pub sedentary_next_in_secs: u32,
    pub water_ml_today: u32,
    pub water_goal_ml: u32,
    pub water_hourly_ml: Vec<u32>,
    pub sedentary_elapsed_secs: u32,
    pub water_serving_ml: u32,
    pub water_remind_enabled: bool,
    pub sedentary_remind_enabled: bool,
    pub remind_start_hour: u32,
    pub remind_end_hour: u32,
    pub lunch_rest_enabled: bool,
    pub lunch_start_min: u32,
    pub lunch_end_min: u32,
    pub water_pending: bool,
    pub sedentary_pending: bool,
    pub active_reminder: Option<String>,
    pub in_remind_window: bool,
    pub in_lunch_quiet: bool,
    #[serde(default)]
    pub stand_up_count_today: u32,
    pub updated_at_ms: u64,
}

fn default_serving_ml() -> u32 {
    250
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct OnboardingProgress {
    pub dragged: bool,
    pub poked: bool,
    pub morphed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSnapshot {
    pub seq: u64,
    pub config: AppConfig,
    pub mood: String,
    pub form: PetForm,
    pub docked: bool,
    pub dock_edge: DockEdge,
    pub dock_ratio: f64,
    pub island_open: bool,
    pub pet_visible: bool,
    pub modules: Vec<ModuleStatus>,
    pub module_data: HashMap<String, serde_json::Value>,
    pub onboarding_progress: OnboardingProgress,
    #[serde(default)]
    pub auto_avoiding: bool,
    #[serde(default)]
    pub pet_sleep_dnd: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppEventEnvelope {
    pub seq: u64,
    #[serde(flatten)]
    pub event: AppEvent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum AppEvent {
    PetMoodChanged {
        mood: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        transient: Option<bool>,
    },
    PetFormRequested {
        form: PetForm,
        #[serde(skip_serializing_if = "Option::is_none")]
        anchor_x: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        anchor_y: Option<f64>,
    },
    PetDragMotion {
        active: bool,
        vx: f64,
        vy: f64,
    },
    PetPaletteChanged {
        palette: String,
    },
    PetVisibilityChanged {
        visible: bool,
    },
    IslandVisibilityChanged {
        open: bool,
    },
    DockStateChanged {
        docked: bool,
        edge: DockEdge,
        ratio: f64,
        open: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        capsule_x: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        capsule_y: Option<f64>,
        #[serde(default)]
        pet_anchored: bool,
    },
    OnboardingStepRequested {
        step: u8,
        #[serde(skip_serializing_if = "Option::is_none")]
        section: Option<String>,
    },
    ModuleDataUpdated {
        module_id: String,
        payload: serde_json::Value,
    },
    ModuleStateChanged {
        module_id: String,
        enabled: bool,
        running: bool,
    },
    OnboardingInteraction {
        action: String,
        progress: OnboardingProgress,
    },
    ConfigUpdated {
        config: AppConfig,
    },
    CursorGaze {
        gx: f32,
        gy: f32,
        pet_gx: f32,
        pet_gy: f32,
    },
    AutoAvoidStateChanged {
        avoiding: bool,
    },
    PetActionRequested {
        action: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        arg: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        value: Option<f32>,
    },
    PetMenuStateChanged {
        mode: String,
        open: bool,
        anchor_x: f64,
        anchor_y: f64,
        sector_dir: String,
    },
    PetDragDropHover {
        hovering: bool,
    },
    TaskbarThemeChanged {
        dark: bool,
    },
}

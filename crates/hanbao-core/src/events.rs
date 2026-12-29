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
    #[serde(default)]
    pub us_aqi: Option<u32>,
    #[serde(default)]
    pub pm2_5: Option<f32>,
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
    #[serde(default)]
    pub remind_sound_enabled: bool,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiQuotaAmountDto {
    pub remaining: f64,
    pub limit: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiQuotaWindowDto {
    pub label: String,
    pub seconds: Option<i64>,
    pub remaining: f32,
    pub reset: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<AiQuotaAmountDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiQuotaWalletBalanceDto {
    pub currency: String,
    pub total: f64,
    pub granted: f64,
    pub topped_up: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiQuotaWalletDto {
    pub available: bool,
    pub balances: Vec<AiQuotaWalletBalanceDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiQuotaCreditsDto {
    pub remaining: f64,
    pub packages: Vec<(String, f64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiQuotaRelayAmountDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<f64>,
    pub unit: String,
    pub unlimited: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiQuotaRelayDto {
    pub source: String,
    pub amounts: Vec<AiQuotaRelayAmountDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiQuotaKiroPoolDto {
    pub name: String,
    pub remaining: f64,
    pub limit: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiQuotaAntigravityDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credits: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    pub unavailable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiQuotaSnapshotDto {
    pub plan: String,
    pub windows: Vec<AiQuotaWindowDto>,
    pub extra: Vec<AiQuotaWindowDto>,
    pub at: i64,
    pub stale: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallet: Option<AiQuotaWalletDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credits: Option<AiQuotaCreditsDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<AiQuotaRelayDto>,
    #[serde(default)]
    pub kiro_pools: Vec<AiQuotaKiroPoolDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub antigravity: Option<AiQuotaAntigravityDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiQuotaAccountDto {
    pub id: String,
    pub provider: String,
    pub alias: String,
    pub source: String,
    pub enabled: bool,
    pub pinned: bool,
    pub accent: String,
    pub relay_icon: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub refreshing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<AiQuotaSnapshotDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiQuotaPayload {
    pub selected_id: String,
    pub accounts: Vec<AiQuotaAccountDto>,
    #[serde(default)]
    pub balance_decimals: Option<u8>,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiQuotaDiscoveredDto {
    pub provider: String,
    pub alias: String,
    pub source: String,
    pub slot: String,
    pub already_added: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LivePayBreakDto {
    pub from: String,
    pub to: String,
    pub paid: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LivePayBreakRangeDto {
    pub start_ratio: f32,
    pub end_ratio: f32,
    pub paid: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LivePayPayload {
    pub monthly_salary: f64,
    pub work_start: String,
    pub work_end: String,
    pub breaks: Vec<LivePayBreakDto>,
    pub work_days: Vec<u8>,
    pub pinned_show: String,
    pub status: String,
    pub earned_today: f64,
    pub earned_this_hour: f64,
    pub daily_pay: f64,
    pub per_second: f64,
    pub current_work_hour: u32,
    pub work_hours_total: u32,
    pub month_work_days: u32,
    pub shift_progress: f32,
    pub remaining_secs: u64,
    pub break_ranges: Vec<LivePayBreakRangeDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_error: Option<String>,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InputStatusPayload {
    pub caps_lock: bool,
    pub num_lock: bool,
    pub scroll_lock: bool,
    pub lang_label: String,
    pub lang_short: String,
    pub is_native: bool,
    pub show_lang_indicator: bool,
    pub show_caps_indicator: bool,
    pub show_num_indicator: bool,
    pub show_scroll_indicator: bool,
    pub caps_lock_hud: bool,
    pub input_language_hud: bool,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WordBookMetaDto {
    pub id: String,
    pub name: String,
    pub total: u32,
    pub due: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct WordCardIntervalPreviewDto {
    #[serde(default)]
    pub forgot: String,
    #[serde(default)]
    pub fuzzy: String,
    #[serde(default)]
    pub know: String,
    #[serde(default)]
    pub easy: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WordCardItemDto {
    pub id: String,
    pub lang: String,
    #[serde(default)]
    pub book: String,
    pub word: String,
    #[serde(default)]
    pub phonetic: String,
    #[serde(default)]
    pub kana: String,
    #[serde(default)]
    pub romaji: String,
    pub meaning: String,
    #[serde(default)]
    pub example: String,
    #[serde(default)]
    pub example_cn: String,
    pub custom: bool,
    #[serde(default)]
    pub level: u8,
    #[serde(default)]
    pub is_due: bool,
    #[serde(default)]
    pub err_count: u32,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub stability_days: f32,
    #[serde(default)]
    pub interval_preview: WordCardIntervalPreviewDto,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WordCardsQuizOptionDto {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub sublabel: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WordCardsPayload {
    pub lang: String,
    #[serde(default)]
    pub book: String,
    pub mode: String,
    #[serde(default)]
    pub quiz_type: String,
    #[serde(default)]
    pub hide_furigana: bool,
    #[serde(default)]
    pub voice_accent: String,
    pub daily_goal: u32,
    pub learned_today: u32,
    #[serde(default)]
    pub new_today: u32,
    #[serde(default)]
    pub reviewed_today: u32,
    pub total_words: u32,
    pub mastered_count: u32,
    #[serde(default)]
    pub learning_count: u32,
    #[serde(default)]
    pub due_count: u32,
    #[serde(default)]
    pub mistake_count: u32,
    #[serde(default)]
    pub streak_days: u32,
    #[serde(default)]
    pub spell_hint_count: u32,
    #[serde(default)]
    pub study_queue: String,
    pub show_in_capsule: bool,
    pub capsule_rotate_secs: u32,
    #[serde(default)]
    pub available_books: Vec<WordBookMetaDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<WordCardItemDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capsule_word: Option<WordCardItemDto>,
    #[serde(default)]
    pub quiz_options: Vec<WordCardsQuizOptionDto>,
    #[serde(default)]
    pub custom_words: Vec<WordCardItemDto>,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    #[default]
    ClaudeCode,
    Codex,
    Agy,
    Opencode,
    Workbuddy,
    Codebuddy,
    DeepseekHarness,
    Cursor,
    GeminiCli,
    QwenCode,
    Trae,
    Custom,
}

impl AgentKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude_code",
            AgentKind::Codex => "codex",
            AgentKind::Agy => "agy",
            AgentKind::Opencode => "opencode",
            AgentKind::Workbuddy => "workbuddy",
            AgentKind::Codebuddy => "codebuddy",
            AgentKind::DeepseekHarness => "deepseek_harness",
            AgentKind::Cursor => "cursor",
            AgentKind::GeminiCli => "gemini_cli",
            AgentKind::QwenCode => "qwen_code",
            AgentKind::Trae => "trae",
            AgentKind::Custom => "custom",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "Claude Code",
            AgentKind::Codex => "Codex",
            AgentKind::Agy => "agy",
            AgentKind::Opencode => "OpenCode",
            AgentKind::Workbuddy => "WorkBuddy",
            AgentKind::Codebuddy => "CodeBuddy",
            AgentKind::DeepseekHarness => "DeepSeek Harness",
            AgentKind::Cursor => "Cursor",
            AgentKind::GeminiCli => "Gemini CLI",
            AgentKind::QwenCode => "Qwen Code",
            AgentKind::Trae => "Trae",
            AgentKind::Custom => "Agent",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AgentPhase {
    #[default]
    Idle,
    Thinking,
    Searching,
    ToolRunning,
    WaitingApproval,
    Completed,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentToolEventDto {
    pub id: String,
    pub tool_name: String,
    #[serde(default)]
    pub summary: String,
    pub status: String,
    pub started_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentSessionDto {
    pub session_id: String,
    pub agent: AgentKind,
    pub title: String,
    #[serde(default)]
    pub cwd: String,
    pub phase: AgentPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_thought: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_tool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_tool_summary: Option<String>,
    #[serde(default)]
    pub recent_tools: Vec<AgentToolEventDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert_acked_ms: Option<u64>,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentApprovalDto {
    pub approval_id: String,
    pub session_id: String,
    pub agent: AgentKind,
    pub tool_name: String,
    pub summary: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub cwd: String,
    pub created_at_ms: u64,
    pub expires_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentIntegrationStatusDto {
    pub agent: AgentKind,
    pub label: String,
    pub detected: bool,
    pub hook_installed: bool,
    pub config_path: String,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AiAgentHudPayload {
    pub server_port: u16,
    pub server_running: bool,
    #[serde(default)]
    pub sessions: Vec<AgentSessionDto>,
    #[serde(default)]
    pub pending_approvals: Vec<AgentApprovalDto>,
    #[serde(default)]
    pub integrations: Vec<AgentIntegrationStatusDto>,
    pub total_tools_today: u32,
    pub total_approvals_today: u32,
    pub auto_open_bubble: bool,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MediaTimelineMode {
    #[default]
    SmtcSynced,
    LocalFallback,
    Static,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LyricLineDto {
    pub time_secs: f64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trans: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roma: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LyricCandidateDto {
    pub provider: String,
    pub provider_track_id: String,
    pub title: String,
    pub artist: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<f64>,
    pub has_trans: bool,
    pub has_roma: bool,
    pub score: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MediaSmtcPayload {
    pub has_session: bool,
    pub track_key: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source_app: String,
    pub playback_status: String,
    pub is_music: bool,
    pub is_ad_or_podcast: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_data_url: Option<String>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub position_updated_at_ms: u64,
    pub timeline_mode: MediaTimelineMode,
    pub offset_ms: i32,
    pub lyrics_status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyrics_provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trans_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roma_source: Option<String>,
    pub has_trans: bool,
    pub has_roma: bool,
    #[serde(default)]
    pub lines: Vec<LyricLineDto>,
    #[serde(default)]
    pub candidates: Vec<LyricCandidateDto>,
    pub show_trans: bool,
    pub show_roma: bool,
    pub capsule_lyrics_mode: String,
    #[serde(default = "default_true")]
    pub capsule_lyrics_enabled: bool,
    #[serde(default)]
    pub hide_lyrics_when_paused: bool,
    pub overlay_enabled: bool,
    pub overlay_locked: bool,
    pub overlay_font_size: u32,
    pub overlay_opacity: f32,
    pub overlay_max_lines: u8,
    #[serde(default = "default_overlay_bg_style")]
    pub overlay_bg_style: String,
    #[serde(default = "default_overlay_bg_color")]
    pub overlay_bg_color: String,
    #[serde(default = "default_overlay_bg_opacity")]
    pub overlay_bg_opacity: f32,
    #[serde(default = "default_overlay_font_family")]
    pub overlay_font_family: String,
    #[serde(default = "default_overlay_text_color")]
    pub overlay_text_color: String,
    #[serde(default)]
    pub overlay_sub_color: String,
    #[serde(default = "default_overlay_stroke_width")]
    pub overlay_stroke_width: f32,
    #[serde(default = "default_overlay_stroke_color")]
    pub overlay_stroke_color: String,
    pub updated_at_ms: u64,
}

fn default_overlay_bg_style() -> String {
    "none".to_string()
}

fn default_overlay_bg_color() -> String {
    "#14181e".to_string()
}

fn default_overlay_bg_opacity() -> f32 {
    0.62
}

fn default_overlay_font_family() -> String {
    "system".to_string()
}

fn default_overlay_text_color() -> String {
    "#ffffff".to_string()
}

fn default_overlay_stroke_width() -> f32 {
    1.5
}

fn default_overlay_stroke_color() -> String {
    "#000000".to_string()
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

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum UpdateStateKind {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Installing,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UpdateStatusDto {
    pub status: UpdateStateKind,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub release_notes: Option<String>,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub asset_size: Option<u64>,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub error: Option<String>,
    pub checked_at_ms: Option<u64>,
}

impl Default for UpdateStatusDto {
    fn default() -> Self {
        Self {
            status: UpdateStateKind::Idle,
            current_version: env!("CARGO_PKG_VERSION").to_string(),
            latest_version: None,
            release_notes: None,
            download_url: None,
            asset_name: None,
            asset_size: None,
            downloaded_bytes: 0,
            total_bytes: 0,
            error: None,
            checked_at_ms: None,
        }
    }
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
    #[serde(default)]
    pub last_island_page: Option<String>,
    #[serde(default)]
    pub caps_lock_on: bool,
    #[serde(default)]
    pub update: UpdateStatusDto,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        focus_module_id: Option<String>,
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
    PetLiveBehavior {
        keys: u32,
        clicks: u32,
        audio_active: bool,
        audio_level: f32,
    },
    TaskbarThemeChanged {
        dark: bool,
    },
    InputHudNotice {
        kind: String,
        label: String,
        active: bool,
        caps_lock_on: bool,
    },
    UpdateStatusChanged(UpdateStatusDto),
}

/// Coarse factual foreground application category derived purely from a
/// local process executable whitelist (never window titles or keystrokes).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppCategory {
    Focus,
    Leisure,
    Media,
    #[default]
    Idle,
}

/// Factual domain activity events emitted by productivity modules for any
/// downstream subscriber (e.g. pet progression extensions, analytics) with zero
/// upstream coupling.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum ActivityEvent {
    PomodoroCompleted {
        duration_secs: u64,
    },
    WordBatchCompleted {
        count: u32,
    },
    HealthCheckIn {
        kind: String,
    },
    AgentTaskCompleted {
        agent: String,
    },
    InputActivitySummary {
        key_count: u32,
        click_count: u32,
        window_secs: u64,
    },
    AppCategoryPulse {
        category: AppCategory,
        is_quiet_mode: bool,
        elapsed_secs: u32,
    },
    BehaviorWindowSummary {
        keys: u32,
        clicks: u32,
        audio_active_secs: u32,
        silent_secs: u32,
    },
}

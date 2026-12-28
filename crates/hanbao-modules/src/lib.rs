pub mod ai_agent_hud;
pub mod ai_quota;
pub mod clipboard_shelf_mod;
pub mod health_reminder_mod;
pub mod input_status_mod;
pub mod live_pay_mod;
pub mod media_smtc;
pub mod pomodoro_focus_mod;
pub mod registry;
#[cfg(windows)]
pub mod shelf_tools;
pub mod sysinfo_mod;
#[cfg(windows)]
pub mod sysinfo_win;
pub mod weather_mod;
pub mod winhttp;
pub mod wireless_battery;
pub mod wireless_battery_mod;
pub mod word_cards_mod;

pub use ai_agent_hud::AiAgentHudModule;
pub use ai_quota::AiQuotaModule;
pub use clipboard_shelf_mod::ClipboardShelfModule;
pub use health_reminder_mod::HealthReminderModule;
pub use input_status_mod::InputStatusModule;
pub use live_pay_mod::LivePayModule;
pub use media_smtc::MediaSmtcModule;
pub use pomodoro_focus_mod::PomodoroFocusModule;
pub use registry::{
    is_local_night_hour, placeholder_manifests, Module, ModuleContext, ModuleError,
    ModuleEventSink, ModuleRegistry,
};
pub use sysinfo_mod::SysinfoModule;
pub use weather_mod::WeatherModule;
pub use wireless_battery_mod::WirelessBatteryModule;
pub use word_cards_mod::WordCardsModule;

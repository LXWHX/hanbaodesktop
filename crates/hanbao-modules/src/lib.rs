pub mod clipboard_shelf_mod;
pub mod health_reminder_mod;
pub mod media_smtc_mod;
pub mod pomodoro_focus_mod;
pub mod registry;
pub mod sysinfo_mod;
#[cfg(windows)]
pub mod sysinfo_win;
pub mod weather_mod;
pub mod winhttp;
pub mod wireless_battery;
pub mod wireless_battery_mod;

pub use clipboard_shelf_mod::ClipboardShelfModule;
pub use health_reminder_mod::HealthReminderModule;
pub use media_smtc_mod::{control_smtc_session, seek_smtc_session, MediaSmtcModule};
pub use pomodoro_focus_mod::PomodoroFocusModule;
pub use registry::{
    is_local_night_hour, placeholder_manifests, Module, ModuleContext, ModuleError,
    ModuleEventSink, ModuleRegistry,
};
pub use sysinfo_mod::SysinfoModule;
pub use weather_mod::WeatherModule;
pub use wireless_battery_mod::WirelessBatteryModule;

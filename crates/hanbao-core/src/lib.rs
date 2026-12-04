pub mod config;
pub mod events;
pub mod pet_map;

pub use config::{
    normalize_hex_color, AppConfig, AppRuntimeState, AvoidAppEntry, BatteryResidentLocation,
    BatteryResidentStyle, BatteryWidgetConfig, GeneralConfig, IslandLayoutMode, ModuleConfig,
    PetConfig, ALLOWED_PALETTES, CONFIG_SCHEMA_VERSION, STATE_SCHEMA_VERSION,
};
pub use events::{
    AppEvent, AppEventEnvelope, AppSnapshot, BatteryHistorySampleDto, ClipboardEntryDto,
    ClipboardShelfPayload, DiskVolumeDto, DockEdge, GpuEngineDto, HealthReminderPayload,
    LyricLineDto, MediaSmtcPayload, ModuleCategory, ModuleManifest, ModuleStatus,
    OnboardingProgress, PetForm, PomodoroFocusPayload, ProcMetricDto, ShelfEntryDto,
    SysinfoPayload, WeatherDayDto, WeatherHourDto, WeatherPayload, WirelessBatteryDevice,
    WirelessBatteryPayload,
};
pub use pet_map::{CooldownTracker, PetMapperInput, PetSignalCoordinator, PetStateMapper};

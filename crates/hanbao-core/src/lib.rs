pub mod config;
pub mod events;
pub mod pet_map;

pub use config::{
    normalize_hex_color, normalize_passthrough_key, AppConfig, AppRuntimeState, AvoidAppEntry,
    BatteryResidentLocation, BatteryResidentStyle, BatteryWidgetConfig, ClipboardShelfLayout,
    GeneralConfig, IslandLayoutMode, IslandPanelStyle, MascotCapsulePosition, ModuleConfig,
    PerfBarStyle, PetConfig, PetIslandMode, ALLOWED_ORBIT_RING_MODULES,
    ALLOWED_ORBIT_TUNNEL_MODULES, ALLOWED_PALETTES, ALLOWED_PASSTHROUGH_KEYS, ALLOWED_PERF_METRICS,
    CONFIG_SCHEMA_VERSION, STATE_SCHEMA_VERSION,
};
pub use events::{
    ActivityEvent, AgentApprovalDto, AgentIntegrationStatusDto, AgentKind, AgentPhase,
    AgentSessionDto, AgentToolEventDto, AiAgentHudPayload, AiQuotaAccountDto, AiQuotaAmountDto,
    AiQuotaAntigravityDto, AiQuotaCreditsDto, AiQuotaDiscoveredDto, AiQuotaKiroPoolDto,
    AiQuotaPayload, AiQuotaRelayAmountDto, AiQuotaRelayDto, AiQuotaSnapshotDto,
    AiQuotaWalletBalanceDto, AiQuotaWalletDto, AiQuotaWindowDto, AppCategory, AppEvent,
    AppEventEnvelope, AppSnapshot, BatteryHistorySampleDto, ClipboardEntryDto,
    ClipboardShelfPayload, DiskVolumeDto, DockEdge, GpuEngineDto, HealthReminderPayload,
    InputStatusPayload, LivePayBreakDto, LivePayBreakRangeDto, LivePayPayload, LyricCandidateDto,
    LyricLineDto, MediaSmtcPayload, MediaTimelineMode, ModuleCategory,
    ModuleManifest, ModuleStatus, OnboardingProgress, PetForm, PomodoroFocusPayload,
    ProcMetricDto, ShelfEntryDto, SysinfoPayload, UpdateStateKind, UpdateStatusDto, WeatherDayDto,
    WeatherHourDto, WeatherPayload, WirelessBatteryDevice, WirelessBatteryPayload,
    WordBookMetaDto, WordCardIntervalPreviewDto, WordCardItemDto, WordCardsPayload,
    WordCardsQuizOptionDto,
};
pub use pet_map::{CooldownTracker, PetMapperInput, PetSignalCoordinator, PetStateMapper};

export type PetForm = "full" | "orb" | "dot" | "pip";

export type DockEdge = "top" | "bottom" | "left" | "right";

export type UiTheme = "light" | "console";

export type IslandLayoutMode = "single" | "grid";

export type BatteryResidentLocation = "island" | "taskbar" | "both";

export type BatteryResidentStyle = "ring" | "pill" | "bar" | "minimal" | "vertical";

export interface BatteryWidgetConfig {
  location: BatteryResidentLocation;
  style: BatteryResidentStyle;
  pinned_device_ids: string[];
  low_battery_threshold: number;
  taskbar_show_percent: boolean;
  device_colors?: Record<string, string>;
}

export type PaletteId =
  | "teal"
  | "butter"
  | "pink"
  | "dusk"
  | "lilac"
  | "slate"
  | "black"
  | "blue";

export interface PaletteMeta {
  id: PaletteId;
  code: string;
  name: string;
  bun: string;
  lettuce: string;
  accent: string;
  gradient: [string, string, string];
  inkOnAccent: string;
}

export const PALETTES: PaletteMeta[] = [
  {
    id: "teal",
    code: "PLT-01",
    name: "青绿海盐",
    bun: "#FFFBEF",
    lettuce: "#8CBA67",
    accent: "#32667B",
    gradient: ["#FFFBEF", "#8CBA67", "#32667B"],
    inkOnAccent: "#F4F3EF",
  },
  {
    id: "butter",
    code: "PLT-02",
    name: "黄油橄榄",
    bun: "#FCEAB5",
    lettuce: "#909654",
    accent: "#576974",
    gradient: ["#FCEAB5", "#909654", "#576974"],
    inkOnAccent: "#F4F3EF",
  },
  {
    id: "pink",
    code: "PLT-03",
    name: "粉红开心果",
    bun: "#FBC8CF",
    lettuce: "#C95A71",
    accent: "#8AA484",
    gradient: ["#FBC8CF", "#C95A71", "#8AA484"],
    inkOnAccent: "#20232A",
  },
  {
    id: "dusk",
    code: "PLT-04",
    name: "暮紫李子",
    bun: "#FCF2DF",
    lettuce: "#EE9578",
    accent: "#513D47",
    gradient: ["#FCF2DF", "#EE9578", "#513D47"],
    inkOnAccent: "#F4F3EF",
  },
  {
    id: "lilac",
    code: "PLT-05",
    name: "丁香葡萄",
    bun: "#F3EAFC",
    lettuce: "#9472B5",
    accent: "#74549A",
    gradient: ["#F3EAFC", "#9472B5", "#74549A"],
    inkOnAccent: "#F4F3EF",
  },
  {
    id: "slate",
    code: "PLT-06",
    name: "石板芥末",
    bun: "#3C4D58",
    lettuce: "#F0C068",
    accent: "#DCA347",
    gradient: ["#3C4D58", "#F0C068", "#DCA347"],
    inkOnAccent: "#20232A",
  },
  {
    id: "black",
    code: "PLT-07",
    name: "黑麦可可",
    bun: "#362E27",
    lettuce: "#CD965D",
    accent: "#AD7844",
    gradient: ["#362E27", "#CD965D", "#AD7844"],
    inkOnAccent: "#F4F3EF",
  },
  {
    id: "blue",
    code: "PLT-08",
    name: "蓝莓玫瑰",
    bun: "#EFF7FF",
    lettuce: "#44649D",
    accent: "#2E4A7F",
    gradient: ["#EFF7FF", "#44649D", "#2E4A7F"],
    inkOnAccent: "#F4F3EF",
  },
];

export interface PetConfig {
  palette: PaletteId;
  x: number;
  y: number;
  display_id: string | null;
  idle_fps: number;
  size_px: number;
  hover_island_enabled?: boolean;
  ambient_bubble_enabled?: boolean;
  night_sleep_enabled?: boolean;
}

export interface ModuleConfig {
  enabled: boolean;
  settings: Record<string, unknown>;
}

export interface AvoidAppEntry {
  process_name: string;
  display_name: string;
}

export interface GeneralConfig {
  autostart: boolean;
  toggle_island_shortcut: string;
  coexistence_mode: boolean;
  island_layout: IslandLayoutMode;
  clock_12h: boolean;
  clock_seconds: boolean;
  show_date_in_capsule: boolean;
  show_mascot_in_capsule: boolean;
  minimal_capsule: boolean;
  show_page_shortcuts: boolean;
  hide_page_arrows: boolean;
  capsule_hidden_modules: string[];
  page_order: string[];
  hide_from_capture: boolean;
  auto_avoid: boolean;
  avoid_browsers: boolean;
  avoid_fullscreen: boolean;
  avoid_apps: AvoidAppEntry[];
  oled_pixel_shift: boolean;
  hidden_sidebar_modules: string[];
}

export interface AppConfig {
  schema_version: number;
  onboarding_completed: boolean;
  pet: PetConfig;
  modules: Record<string, ModuleConfig>;
  general: GeneralConfig;
  battery_widget: BatteryWidgetConfig;
}

export interface ModuleManifest {
  id: string;
  name: string;
  description: string;
  category: "system" | "productivity" | "ai" | "pet";
  icon: string;
  default_enabled: boolean;
  requires_permissions: string[];
  phase: string;
  coming_soon: boolean;
  overhead_hint: string;
}

export interface ModuleStatus {
  manifest: ModuleManifest;
  enabled: boolean;
  running: boolean;
  last_data: unknown | null;
}

export interface ProcMetricDto {
  name: string;
  cpu_percent: number;
  memory_mb: number;
  io_kbps?: number;
  icon_data_url?: string | null;
}

export interface GpuEngineDto {
  name: string;
  percent: number;
}

export interface DiskVolumeDto {
  letter: string;
  used_gb: number;
  total_gb: number;
}

export interface SysinfoPayload {
  cpu_percent: number;
  memory_used_mb: number;
  memory_total_mb: number;
  memory_percent: number;
  timestamp_ms: number;
  cpu_cores?: number[];
  cpu_cores_peak?: number[];
  cpu_freq_ghz?: number | null;
  cpu_kernel_percent?: number | null;
  cpu_history?: number[];
  mem_history?: number[];
  mem_apps_mb?: number;
  mem_kernel_mb?: number;
  mem_cache_mb?: number;
  mem_free_mb?: number;
  gpu_percent?: number | null;
  gpu_name?: string;
  gpu_temp_c?: number | null;
  gpu_vram_used_mb?: number | null;
  gpu_vram_total_mb?: number | null;
  gpu_shared_used_mb?: number | null;
  gpu_shared_total_mb?: number | null;
  gpu_engines?: GpuEngineDto[];
  gpu_history?: number[];
  disk_read_kbps?: number;
  disk_write_kbps?: number;
  disk_active_percent?: number | null;
  disk_read_history?: number[];
  disk_write_history?: number[];
  disk_volumes?: DiskVolumeDto[];
  net_rx_kbps?: number;
  net_tx_kbps?: number;
  net_history?: number[];
  net_rx_history?: number[];
  net_tx_history?: number[];
  net_link_speed_bps?: number | null;
  net_total_rx_bytes?: number | null;
  net_total_tx_bytes?: number | null;
  top_cpu_procs?: ProcMetricDto[];
  top_mem_procs?: ProcMetricDto[];
  top_io_procs?: ProcMetricDto[];
}

export interface BatteryHistorySampleDto {
  ts_ms: number;
  percent: number;
  charging: boolean;
}

export interface WirelessBatteryDevice {
  id: string;
  name: string;
  kind: string;
  percent: number;
  charging: boolean;
  connected: boolean;
  source: string;
  estimated_minutes_left: number | null;
  history: BatteryHistorySampleDto[];
}

export interface WirelessBatteryPayload {
  devices: WirelessBatteryDevice[];
  updated_at_ms: number;
}

export interface LyricLineDto {
  time_secs: number;
  text: string;
}

export interface MediaSmtcPayload {
  has_session: boolean;
  title: string;
  artist: string;
  album: string;
  source_app: string;
  playing: boolean;
  is_music: boolean;
  position_secs: number;
  duration_secs: number;
  cover_data_url: string | null;
  lyrics: LyricLineDto[];
  active_lyric_index: number | null;
  synced_lyrics: boolean;
  updated_at_ms: number;
}

export interface WeatherDayDto {
  label: string;
  date: string;
  high_c: number;
  low_c: number;
  weather_code: number;
  condition: string;
  rain_prob: number;
}

export interface WeatherHourDto {
  time: string;
  hour: number;
  temp_c: number;
  weather_code: number;
  rain_prob: number;
  wind_kmh: number;
  wind_dir_deg: number;
  is_day: boolean;
}

export interface WeatherPayload {
  city: string;
  temp_c: number;
  feels_like_c: number;
  humidity: number;
  wind_kmh: number;
  weather_code: number;
  condition: string;
  is_day: boolean;
  forecast: WeatherDayDto[];
  updated_at_ms: number;
  error: string | null;
  sunrise?: string | null;
  sunset?: string | null;
  hourly?: WeatherHourDto[];
}

export interface ClipboardEntryDto {
  id: number;
  kind: "text" | "image";
  preview: string;
  text_content: string | null;
  image_data_url: string | null;
  pinned: boolean;
  updated_at_ms: number;
}

export interface ShelfEntryDto {
  id: number;
  path: string;
  name: string;
  is_dir: boolean;
  size_bytes: number;
  added_at_ms: number;
}

export interface ClipboardShelfPayload {
  clips: ClipboardEntryDto[];
  shelf: ShelfEntryDto[];
  search_query: string;
  updated_at_ms: number;
}

export interface PomodoroFocusPayload {
  phase: "idle" | "focus" | "break";
  running: boolean;
  remaining_secs: number;
  total_secs: number;
  focus_minutes: number;
  break_minutes: number;
  water_interval_minutes: number;
  sedentary_interval_minutes: number;
  water_next_in_secs: number;
  sedentary_next_in_secs: number;
  completed_today: number;
  focus_minutes_today: number;
  active_reminder: string | null;
  updated_at_ms: number;
  water_ml_today?: number;
  water_goal_ml?: number;
  water_hourly_ml?: number[];
  sedentary_elapsed_secs?: number;
  water_serving_ml?: number;
  water_remind_enabled?: boolean;
  sedentary_remind_enabled?: boolean;
  lunch_rest_enabled?: boolean;
  water_pending?: boolean;
  sedentary_pending?: boolean;
}

export interface HealthReminderPayload {
  water_interval_minutes: number;
  sedentary_interval_minutes: number;
  water_next_in_secs: number;
  sedentary_next_in_secs: number;
  water_ml_today: number;
  water_goal_ml: number;
  water_hourly_ml: number[];
  sedentary_elapsed_secs: number;
  water_serving_ml: number;
  water_remind_enabled: boolean;
  sedentary_remind_enabled: boolean;
  remind_start_hour: number;
  remind_end_hour: number;
  lunch_rest_enabled: boolean;
  lunch_start_min: number;
  lunch_end_min: number;
  water_pending: boolean;
  sedentary_pending: boolean;
  active_reminder: string | null;
  in_remind_window: boolean;
  in_lunch_quiet: boolean;
  stand_up_count_today?: number;
  updated_at_ms: number;
}

export interface OnboardingProgress {
  dragged: boolean;
  poked: boolean;
  morphed: boolean;
}

export interface AppSnapshot {
  seq: number;
  config: AppConfig;
  mood: string;
  form: PetForm;
  docked: boolean;
  dock_edge: DockEdge;
  dock_ratio: number;
  island_open: boolean;
  pet_visible: boolean;
  modules: ModuleStatus[];
  module_data: Record<string, unknown>;
  onboarding_progress: OnboardingProgress;
  auto_avoiding?: boolean;
  pet_sleep_dnd?: boolean;
}

export type AppEvent =
  | { seq: number; type: "pet_mood_changed"; payload: { mood: string; transient?: boolean } }
  | { seq: number; type: "pet_form_requested"; payload: { form: PetForm; anchor_x?: number; anchor_y?: number } }
  | { seq: number; type: "pet_drag_motion"; payload: { active: boolean; vx: number; vy: number } }
  | { seq: number; type: "pet_palette_changed"; payload: { palette: PaletteId } }
  | { seq: number; type: "pet_visibility_changed"; payload: { visible: boolean } }
  | { seq: number; type: "island_visibility_changed"; payload: { open: boolean } }
  | {
      seq: number;
      type: "dock_state_changed";
      payload: {
        docked: boolean;
        edge: DockEdge;
        ratio: number;
        open: boolean;
        capsule_x?: number;
        capsule_y?: number;
        pet_anchored?: boolean;
      };
    }
  | { seq: number; type: "onboarding_step_requested"; payload: { step: number; section?: string } }
  | { seq: number; type: "module_data_updated"; payload: { module_id: string; payload: unknown } }
  | { seq: number; type: "module_state_changed"; payload: { module_id: string; enabled: boolean; running: boolean } }
  | { seq: number; type: "onboarding_interaction"; payload: { action: string; progress: OnboardingProgress } }
  | { seq: number; type: "config_updated"; payload: { config: AppConfig } }
  | { seq: number; type: "cursor_gaze"; payload: { gx: number; gy: number; pet_gx: number; pet_gy: number } }
  | { seq: number; type: "auto_avoid_state_changed"; payload: { avoiding: boolean } }
  | { seq: number; type: "pet_action_requested"; payload: { action: string; arg?: string; value?: number } }
  | {
      seq: number;
      type: "pet_menu_state_changed";
      payload: {
        mode: "radial" | "context" | string;
        open: boolean;
        anchor_x: number;
        anchor_y: number;
        sector_dir: string;
      };
    }
  | { seq: number; type: "pet_drag_drop_hover"; payload: { hovering: boolean } }
  | { seq: number; type: "taskbar_theme_changed"; payload: { dark: boolean } };

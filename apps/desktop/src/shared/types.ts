export type PetForm = "full" | "orb" | "dot" | "pip";

export type PetIslandMode = "off" | "hover" | "orbit";

declare global {
  const __HANBAO_VARIANT__: "community" | "pro";
}

export interface AppCapabilities {
  has_pet_window: boolean;
  has_pro_pet: boolean;
  has_pet_game: boolean;
  has_wardrobe: boolean;
  has_social: boolean;
  distribution: "community" | "standalone" | "steam";
}

export type DockEdge = "top" | "bottom" | "left" | "right";

export type UiTheme = "light" | "console";

export type IslandLayoutMode = "single" | "grid" | "bento" | "sidebar" | "stack" | "tabs";

export type IslandPanelStyle = "instrument" | "glass" | "minimal" | "hud" | "card";

export type MascotCapsulePosition = "left" | "center" | "right";

export type ClipboardShelfLayout = "vertical" | "horizontal";

export type PerfBarStyle = "custom" | "gauges" | "cores" | "pulse" | "network" | "dashboard";

export type PerfMetricId =
  | "cpu"
  | "gpu"
  | "ram"
  | "vram"
  | "gpu_temp"
  | "upload"
  | "download"
  | "read"
  | "write";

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

export type AnyPaletteId = PaletteId | (string & {});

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
  pet_island_mode?: PetIslandMode;
  orbit_tunnel_modules?: string[];
  orbit_tunnel_order?: string[];
  orbit_ring_modules?: string[];
  orbit_ring_order?: string[];
  orbit_auto_rotate?: boolean;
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
  package_family_name?: string | null;
}

export interface GeneralConfig {
  autostart: boolean;
  toggle_island_shortcut: string;
  coexistence_mode: boolean;
  island_layout: IslandLayoutMode;
  island_panel_style?: IslandPanelStyle;
  clock_12h: boolean;
  clock_seconds: boolean;
  show_date_in_capsule: boolean;
  show_mascot_in_capsule: boolean;
  mascot_capsule_position?: MascotCapsulePosition;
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
  perf_bar_style?: PerfBarStyle;
  perf_custom_metrics?: PerfMetricId[];
  perf_metric_order?: PerfMetricId[];
  mouse_passthrough_enabled?: boolean;
  mouse_passthrough_key?: string;
  fullscreen_game_guard?: boolean;
  hover_open_module?: boolean;
  hover_page_nav?: boolean;
  clipboard_shelf_layout?: ClipboardShelfLayout;
  caps_lock_hud?: boolean;
  input_language_hud?: boolean;
  mcp_enabled?: boolean;
  update_feed_url?: string;
  click_to_expand?: boolean;
  minimal_hover_wide?: boolean;
  follow_mouse_display?: boolean;
  clock_timezone?: string;
  perf_ring_metrics?: PerfMetricId[];
  edge_glow_enabled?: boolean;
  notification_duration_secs?: number;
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
  us_aqi?: number | null;
  pm2_5?: number | null;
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
  remind_sound_enabled?: boolean;
  updated_at_ms: number;
}

export interface AiQuotaAmountDto {
  remaining: number;
  limit: number;
}

export interface AiQuotaWindowDto {
  label: string;
  seconds: number | null;
  remaining: number;
  reset: number | null;
  amount?: AiQuotaAmountDto | null;
}

export interface AiQuotaWalletBalanceDto {
  currency: string;
  total: number;
  granted: number;
  topped_up: number;
}

export interface AiQuotaWalletDto {
  available: boolean;
  balances: AiQuotaWalletBalanceDto[];
}

export interface AiQuotaCreditsDto {
  remaining: number;
  packages: [string, number][];
}

export interface AiQuotaRelayAmountDto {
  label?: string | null;
  remaining?: number | null;
  total?: number | null;
  used?: number | null;
  unit: string;
  unlimited: boolean;
}

export interface AiQuotaRelayDto {
  source: string;
  amounts: AiQuotaRelayAmountDto[];
  expires_at?: number | null;
}

export interface AiQuotaKiroPoolDto {
  name: string;
  remaining: number;
  limit: number;
  reset?: number | null;
}

export interface AiQuotaAntigravityDto {
  credits?: number | null;
  mode?: string | null;
  unavailable: boolean;
}

export interface AiQuotaSnapshotDto {
  plan: string;
  windows: AiQuotaWindowDto[];
  extra: AiQuotaWindowDto[];
  at: number;
  stale: boolean;
  wallet?: AiQuotaWalletDto | null;
  credits?: AiQuotaCreditsDto | null;
  relay?: AiQuotaRelayDto | null;
  kiro_pools?: AiQuotaKiroPoolDto[];
  antigravity?: AiQuotaAntigravityDto | null;
}

export interface AiQuotaAccountDto {
  id: string;
  provider: string;
  alias: string;
  source: string;
  enabled: boolean;
  pinned: boolean;
  accent: string;
  relay_icon: string;
  status: string;
  error?: string | null;
  refreshing: boolean;
  snapshot?: AiQuotaSnapshotDto | null;
}

export interface AiQuotaPayload {
  selected_id: string;
  accounts: AiQuotaAccountDto[];
  balance_decimals?: number | null;
  updated_at_ms: number;
}

export interface AiQuotaDiscoveredDto {
  provider: string;
  alias: string;
  source: string;
  slot: string;
  already_added: boolean;
  detail: string;
}

export interface LivePayBreakDto {
  from: string;
  to: string;
  paid: boolean;
}

export interface LivePayBreakRangeDto {
  start_ratio: number;
  end_ratio: number;
  paid: boolean;
}

export interface LivePayPayload {
  monthly_salary: number;
  work_start: string;
  work_end: string;
  breaks: LivePayBreakDto[];
  work_days: number[];
  pinned_show: "amount" | "countdown" | "rotate";
  status:
    | "unconfigured"
    | "day_off"
    | "before_work"
    | "working"
    | "break_unpaid"
    | "break_paid"
    | "after_work";
  earned_today: number;
  earned_this_hour: number;
  daily_pay: number;
  per_second: number;
  current_work_hour: number;
  work_hours_total: number;
  month_work_days: number;
  shift_progress: number;
  remaining_secs: number;
  break_ranges: LivePayBreakRangeDto[];
  validation_error?: string | null;
  updated_at_ms: number;
}

export interface InputStatusPayload {
  caps_lock: boolean;
  num_lock: boolean;
  scroll_lock: boolean;
  lang_label: string;
  lang_short: string;
  is_native: boolean;
  show_lang_indicator: boolean;
  show_caps_indicator: boolean;
  show_num_indicator: boolean;
  show_scroll_indicator: boolean;
  caps_lock_hud: boolean;
  input_language_hud: boolean;
  updated_at_ms: number;
}

export interface WordBookMetaDto {
  id: string;
  name: string;
  total: number;
  due: number;
}

export interface WordCardIntervalPreviewDto {
  forgot: string;
  fuzzy: string;
  know: string;
  easy: string;
}

export interface WordCardItemDto {
  id: string;
  lang: "en" | "ja";
  book: string;
  word: string;
  phonetic: string;
  kana: string;
  romaji: string;
  meaning: string;
  example: string;
  example_cn: string;
  custom: boolean;
  level: number;
  is_due: boolean;
  err_count: number;
  state: "new" | "learning" | "review" | "relearning";
  stability_days: number;
  interval_preview: WordCardIntervalPreviewDto;
}

export interface WordCardsQuizOptionDto {
  id: string;
  label: string;
  sublabel: string;
}

export interface WordCardsPayload {
  lang: "en" | "ja";
  book: string;
  mode: "flashcard" | "quiz" | "spell";
  quiz_type: "meaning" | "reading";
  hide_furigana: boolean;
  voice_accent: "us" | "uk";
  daily_goal: number;
  learned_today: number;
  new_today: number;
  reviewed_today: number;
  total_words: number;
  mastered_count: number;
  learning_count: number;
  due_count: number;
  mistake_count: number;
  streak_days: number;
  spell_hint_count: number;
  study_queue: "mixed" | "review" | "random" | "new";
  show_in_capsule: boolean;
  capsule_rotate_secs: number;
  available_books: WordBookMetaDto[];
  current?: WordCardItemDto | null;
  capsule_word?: WordCardItemDto | null;
  quiz_options: WordCardsQuizOptionDto[];
  custom_words: WordCardItemDto[];
  updated_at_ms: number;
}

export type AgentKind =
  | "claude_code"
  | "codex"
  | "agy"
  | "opencode"
  | "workbuddy"
  | "codebuddy"
  | "deepseek_harness"
  | "cursor"
  | "gemini_cli"
  | "qwen_code"
  | "trae"
  | "custom";

export type AgentPhase =
  | "idle"
  | "thinking"
  | "searching"
  | "tool_running"
  | "waiting_approval"
  | "completed"
  | "error";

export interface AgentToolEventDto {
  id: string;
  tool_name: string;
  summary: string;
  status: string;
  started_at_ms: number;
  finished_at_ms?: number | null;
}

export interface AgentSessionDto {
  session_id: string;
  agent: AgentKind;
  title: string;
  cwd: string;
  phase: AgentPhase;
  current_thought?: string | null;
  active_tool?: string | null;
  active_tool_summary?: string | null;
  recent_tools: AgentToolEventDto[];
  alert_acked_ms?: number | null;
  updated_at_ms: number;
}

export interface AgentApprovalDto {
  approval_id: string;
  session_id: string;
  agent: AgentKind;
  tool_name: string;
  summary: string;
  detail: string;
  cwd: string;
  created_at_ms: number;
  expires_at_ms: number;
}

export interface AgentIntegrationStatusDto {
  agent: AgentKind;
  label: string;
  detected: boolean;
  hook_installed: boolean;
  config_path: string;
  mode: string;
}

export interface AiAgentHudPayload {
  server_port: number;
  server_running: boolean;
  sessions: AgentSessionDto[];
  pending_approvals: AgentApprovalDto[];
  integrations: AgentIntegrationStatusDto[];
  total_tools_today: number;
  total_approvals_today: number;
  auto_open_bubble: boolean;
  updated_at_ms: number;
}

export interface OnboardingProgress {
  dragged: boolean;
  poked: boolean;
  morphed: boolean;
}

export type UpdateStateKind =
  | "idle"
  | "checking"
  | "up_to_date"
  | "available"
  | "downloading"
  | "installing"
  | "error";

export interface UpdateStatusDto {
  status: UpdateStateKind;
  current_version: string;
  latest_version?: string | null;
  release_notes?: string | null;
  download_url?: string | null;
  asset_name?: string | null;
  asset_size?: number | null;
  downloaded_bytes: number;
  total_bytes: number;
  error?: string | null;
  checked_at_ms?: number | null;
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
  last_island_page?: string | null;
  caps_lock_on?: boolean;
  update?: UpdateStatusDto;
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
        focus_module_id?: string;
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
  | {
      seq: number;
      type: "pet_live_behavior";
      payload: {
        keys: number;
        clicks: number;
        audio_active: boolean;
        audio_level: number;
      };
    }
  | { seq: number; type: "taskbar_theme_changed"; payload: { dark: boolean } }
  | {
      seq: number;
      type: "input_hud_notice";
      payload: {
        kind: "caps_lock" | "input_language";
        label: string;
        active: boolean;
        caps_lock_on: boolean;
      };
    }
  | { seq: number; type: "update_status_changed"; payload: UpdateStatusDto };

export interface PetGameBuffDto {
  id: string;
  label: string;
  kind: "idle_mult" | "tap_mult";
  mult: number;
  expires_at: number;
}

export interface PetGameCatalogItemDto {
  id: string;
  name: string;
  slot: "palette" | "hat";
  price: number;
  unlocked: boolean;
  equipped: boolean;
}

export interface PetGameRecipeStatusDto {
  id: string;
  name: string;
  palette: string;
  hat: string;
  discovered: boolean;
  bonus_pct: number;
}

export interface PetGameDailyReceiptDto {
  date: string;
  today_taps: number;
  daily_stack_layers: number;
  max_daily_stack: number;
  next_milestone_taps?: number | null;
}

export interface ResonancePartnerDto {
  id: string;
  name: string;
  activity_label: string;
  mood_dot: string;
}

export interface SocialStickyNoteDto {
  note_id: string;
  author_name: string;
  message: string;
  tip_coins: number;
  tip_claimed: boolean;
  created_at: number;
  pos_x: number;
  pos_y: number;
}

export interface SocialInboxDto {
  resonance_buff_until: number;
  today_resonance_count: number;
  sticky_notes: SocialStickyNoteDto[];
}

export interface PetGameSnapshot {
  schema_version: number;
  revision?: number;
  updated_at_ms?: number;
  pet_id: string;
  nickname: string;
  level: number;
  exp: number;
  exp_to_next: number;
  cheese_coins: number;
  mood: string;
  equipped: {
    palette: string;
    hat: string;
  };
  unlocked_palettes: string[];
  unlocked_hats: string[];
  discovered_recipes: string[];
  pending_offline_coins: number;
  pending_offline_secs: number;
  lifetime_taps: number;
  today_taps: number;
  today_chests_earned: number;
  chest_progress: number;
  chest_target: number;
  unopened_chests: number;
  daily_stack_layers: number;
  max_daily_stack: number;
  sizzle_heat: number;
  is_fever: boolean;
  fever_remaining_secs: number;
  idle_coins_per_min: number;
  level_bonus_pct: number;
  recipe_bonus_pct: number;
  active_buff_mult: number;
  active_buffs: PetGameBuffDto[];
  palettes: PetGameCatalogItemDto[];
  hats: PetGameCatalogItemDto[];
  recipes: PetGameRecipeStatusDto[];
  daily_receipt: PetGameDailyReceiptDto;
  is_quiet_mode?: boolean;
  social_inbox?: SocialInboxDto;
  resonance_partners?: ResonancePartnerDto[];
}

export interface ChestOpenResult {
  opened: boolean;
  reward_kind: "palette" | "hat" | "coins" | string;
  item_id?: string | null;
  item_slot?: string | null;
  item_name: string;
  bonus_coins: number;
  bonus_exp: number;
  snapshot: PetGameSnapshot;
  rarity?: string;
  is_duplicate?: boolean;
  duplicate_refund_coins?: number;
}

export interface PetGameToast {
  kind: string;
  title: string;
  detail: string;
}

export type MediaTimelineMode = "smtc_synced" | "local_fallback" | "static";

export type CapsuleLyricsMode = "compact" | "wide" | "stacked";

export interface LyricLineDto {
  time_secs: number;
  text: string;
  trans?: string | null;
  roma?: string | null;
}

export interface LyricCandidateDto {
  provider: string;
  provider_track_id: string;
  title: string;
  artist: string;
  duration_secs?: number | null;
  has_trans: boolean;
  has_roma: boolean;
  score: number;
}

export interface MediaSmtcPayload {
  has_session: boolean;
  track_key: string;
  title: string;
  artist: string;
  album: string;
  source_app: string;
  playback_status: "playing" | "paused" | "stopped" | string;
  is_music: boolean;
  is_ad_or_podcast: boolean;
  cover_data_url?: string | null;
  position_secs: number;
  duration_secs: number;
  position_updated_at_ms: number;
  timeline_mode: MediaTimelineMode;
  offset_ms: number;
  lyrics_status: "idle" | "loading" | "synced" | "plain" | "not_found" | "skipped" | string;
  lyrics_provider?: string | null;
  trans_source?: string | null;
  roma_source?: string | null;
  has_trans: boolean;
  has_roma: boolean;
  lines: LyricLineDto[];
  candidates: LyricCandidateDto[];
  show_trans: boolean;
  show_roma: boolean;
  capsule_lyrics_mode: CapsuleLyricsMode | string;
  capsule_lyrics_enabled?: boolean;
  hide_lyrics_when_paused?: boolean;
  overlay_enabled: boolean;
  overlay_locked: boolean;
  overlay_font_size: number;
  overlay_opacity: number;
  overlay_max_lines: number;
  overlay_bg_style?: "none" | "glass" | "solid" | string;
  overlay_bg_color?: string;
  overlay_bg_opacity?: number;
  overlay_font_family?: string;
  overlay_text_color?: string;
  overlay_sub_color?: string;
  overlay_stroke_width?: number;
  overlay_stroke_color?: string;
  updated_at_ms: number;
}

import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  ensureExtraPalettesRegistered,
  mountIslandSocialBar,
} from "@hanbao-pro/island-entry";
import { aiAccentColor, aiProviderIcon, getAiProviderMeta } from "../shared/ai-icons";
import { paletteFallbackColor, resolveDeviceThemeColor } from "../shared/battery-theme";
import { playGentleChime } from "../shared/chime";
import { icon, type IconName } from "../shared/icons";
import { DEFAULT_PERF_CUSTOM_METRICS, renderPerfBarHtml } from "../shared/perf-resident";
import { renderJapaneseWordHtml, romajiToHiragana } from "../shared/romaji";
import {
  applyBurgerTheme,
  applyCachedBurgerTheme,
  resolveEffectivePalette,
  subscribeUiTheme,
} from "../shared/theme";
import { speakWordText } from "../shared/tts";
import {
  type AiAgentHudPayload,
  type AiQuotaAccountDto,
  type AiQuotaPayload,
  type AiQuotaWindowDto,
  type AppCapabilities,
  type AppEvent,
  type AppSnapshot,
  type BatteryHistorySampleDto,
  type BatteryResidentStyle,
  type BatteryWidgetConfig,
  type CapsuleLyricsMode,
  type ClipboardShelfLayout,
  type ClipboardShelfPayload,
  type DockEdge,
  type HealthReminderPayload,
  type InputStatusPayload,
  type IslandLayoutMode,
  type IslandPanelStyle,
  type LivePayPayload,
  type LyricCandidateDto,
  type MediaSmtcPayload,
  type ModuleStatus,
  type PetGameSnapshot,
  type PomodoroFocusPayload,
  type ProcMetricDto,
  type SysinfoPayload,
  type WeatherHourDto,
  type WeatherPayload,
  type WirelessBatteryDevice,
  type WirelessBatteryPayload,
  type WordCardsPayload,
} from "../shared/types";
import { MascotFace, type MascotState } from "./mascot-face";

ensureExtraPalettesRegistered();
applyCachedBurgerTheme();

const shell = document.getElementById("shell") as HTMLElement;
let equippedGamePalette: string | null = null;
let latestGameSnap: PetGameSnapshot | null = null;
let socialBarActive = false;
function escResHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}
function renderResonanceBar() {
  if (!resonanceBarEl || socialBarActive) return;
  const partners = latestGameSnap?.resonance_partners;
  if (!partners || partners.length === 0) {
    resonanceBarEl.style.display = "none";
    resonanceBarEl.innerHTML = "";
    syncOpenPanelSize();
    return;
  }
  const used = latestGameSnap?.social_inbox?.today_resonance_count ?? 0;
  const remaining = Math.max(0, 3 - used);
  const chips = partners
    .slice(0, 3)
    .map(
      (p) =>
        `<span class="res-chip" title="${escResHtml(p.name)} · ${escResHtml(p.activity_label)}"><span class="res-dot is-${escResHtml(p.mood_dot)}"></span><span class="res-name">${escResHtml(p.name)}</span><span>${escResHtml(p.activity_label)}</span></span>`
    )
    .join("");
  const targetId = partners[0].id;
  resonanceBarEl.style.display = "flex";
  resonanceBarEl.innerHTML = `<div class="res-partners">${chips}</div><button type="button" class="np-btn mini res-coffee-btn" data-res-partner="${escResHtml(targetId)}"${remaining <= 0 ? " disabled" : ""}>☕ 递咖啡 (${remaining}/3)</button>`;
  const btn = resonanceBarEl.querySelector<HTMLButtonElement>("[data-res-partner]");
  btn?.addEventListener("click", () => {
    const partnerId = btn.dataset.resPartner;
    if (!partnerId) return;
    btn.disabled = true;
    void invoke<PetGameSnapshot>("plugin:hanbao-pro|pet_game_trigger_resonance", { partnerId })
      .then((nextSnap) => {
        latestGameSnap = nextSnap;
        renderResonanceBar();
      })
      .catch(() => {
        renderResonanceBar();
      });
  });
  syncOpenPanelSize();
}
function syncActiveBurgerTheme() {
  if (!state) return;
  applyBurgerTheme(resolveEffectivePalette(state.config.pet.palette, equippedGamePalette));
}
const morphEl = document.getElementById("morph") as HTMLElement;
const capsule = document.getElementById("capsule") as HTMLElement;
const edgeGrip = document.getElementById("edge-grip") as HTMLElement;
const islandHeader = document.getElementById("island-header") as HTMLElement;
const capClock = document.getElementById("cap-clock") as HTMLElement;
const capDivider = document.querySelector(".capsule-divider") as HTMLElement | null;
const capsuleTrack = document.getElementById("capsule-track") as HTMLElement;
const capChipsPre = document.getElementById("cap-chips-pre") as HTMLElement;
const capChips = document.getElementById("cap-chips") as HTMLElement;
const capLyricsBand = document.getElementById("cap-lyrics-band") as HTMLDivElement;
const capHealthBadges = document.getElementById("cap-health-badges") as HTMLElement;
const capInputLights = document.getElementById("cap-input-lights") as HTMLElement;
const capHudNotice = document.getElementById("cap-hud-notice") as HTMLElement;
const panelHealthBadges = document.getElementById("panel-health-badges") as HTMLElement | null;
const healthSideBubble = document.getElementById("health-side-bubble") as HTMLElement;
const capMascotSvg = document.getElementById("cap-mascot") as unknown as SVGSVGElement;
const headerMascotSvg = document.getElementById("header-mascot") as unknown as SVGSVGElement;
const cardsEl = document.getElementById("cards") as HTMLElement;
const sidebarShell = document.getElementById("sidebar-shell") as HTMLElement;
const sidebarRail = document.getElementById("sidebar-rail") as HTMLElement;
const sidebarCard = document.getElementById("sidebar-card") as HTMLElement;
const tabsShell = document.getElementById("tabs-shell") as HTMLElement;
const tabsStrip = document.getElementById("tabs-strip") as HTMLElement;
const tabsCard = document.getElementById("tabs-card") as HTMLElement;
const pagerShell = document.getElementById("pager-shell") as HTMLElement;
const pagerPrev = document.getElementById("pager-prev") as HTMLButtonElement;
const pagerNext = document.getElementById("pager-next") as HTMLButtonElement;
const pagerCard = document.getElementById("pager-card") as HTMLElement;
const pagerFooter = document.getElementById("pager-footer") as HTMLElement;
const resonanceBarEl = document.getElementById("island-resonance-bar") as HTMLElement | null;
const btnLayoutCycle = document.getElementById("btn-layout-cycle") as HTMLButtonElement | null;
const btnPin = document.getElementById("btn-pin") as HTMLButtonElement;
const btnModules = document.getElementById("btn-modules") as HTMLButtonElement;
const btnUndock = document.getElementById("btn-undock") as HTMLButtonElement;

const capMascot = new MascotFace(capMascotSvg);
const headerMascot = new MascotFace(headerMascotSvg);

let state: AppSnapshot | null = null;
let hoverExpandTimer: number | null = null;
let pendingHoverModuleId: string | null = null;
const selectedShelfIds = new Set<number>();

// Hover page navigation guard (MIT pattern from xiaotang-daozai hover_navigation.rs):
// 200ms dwell, ignores stationary cursor after switches/manual clicks so panel animations don't skip pages.
const HOVER_NAV_DWELL_MS = 200;
let hoverNavTimer: number | null = null;
let hoverNavPendingId: string | null = null;
let hoverNavSelectedAt: { x: number; y: number } | null = null;

function resetHoverNav() {
  if (hoverNavTimer !== null) {
    window.clearTimeout(hoverNavTimer);
    hoverNavTimer = null;
  }
  hoverNavPendingId = null;
}

function markHoverNavManual(x?: number, y?: number) {
  resetHoverNav();
  hoverNavSelectedAt = typeof x === "number" && typeof y === "number" ? { x, y } : null;
}

function scheduleHoverNav(targetId: string, x: number, y: number, onTrigger: (id: string) => void) {
  if (!state?.config.general.hover_page_nav) {
    resetHoverNav();
    return;
  }
  if (hoverNavSelectedAt) {
    const dist = Math.hypot(x - hoverNavSelectedAt.x, y - hoverNavSelectedAt.y);
    if (dist < 2) return;
    hoverNavSelectedAt = null;
  }
  if (targetId === activePageModuleId) {
    resetHoverNav();
    return;
  }
  if (hoverNavPendingId === targetId && hoverNavTimer !== null) return;
  resetHoverNav();
  hoverNavPendingId = targetId;
  hoverNavTimer = window.setTimeout(() => {
    const id = hoverNavPendingId;
    hoverNavTimer = null;
    hoverNavPendingId = null;
    if (!id || !state?.config.general.hover_page_nav) return;
    hoverNavSelectedAt = { x, y };
    onTrigger(id);
  }, HOVER_NAV_DWELL_MS);
}

function formatMediaSourceLabel(sourceApp: string): string {
  const low = sourceApp.toLowerCase();
  if (!low) return "SMTC";
  if (low.includes("spotify")) return "SPOTIFY";
  if (low.includes("cloudmusic") || low.includes("netease") || low.includes("orpheus")) return "网易云";
  if (low.includes("qqmusic") || low.includes("qq music")) return "QQ音乐";
  if (low.includes("qishui") || low.includes("soda")) return "汽水音乐";
  if (low.includes("kugou")) return "酷狗";
  if (low.includes("kuwo") || low.includes("kwmusic")) return "酷我";
  if (low.includes("bodian")) return "波点";
  if (low.includes("anylisten") || low.includes("any-listen")) return "ANY LISTEN";
  if (low.includes("billy")) return "BILLYPRO";
  if (low.includes("applemusic") || low.includes("apple music")) return "APPLE MUSIC";
  if (low.includes("lx-music")) return "LX MUSIC";
  if (low.includes("yesplaymusic")) return "YESPLAY";
  if (low.includes("musicbee")) return "MUSICBEE";
  if (low.includes("foobar")) return "FOOBAR2000";
  if (low.includes("aimp")) return "AIMP";
  if (low.includes("salt")) return "SALT";
  if (low.includes("migu")) return "咪咕";
  if (low.includes("cider")) return "CIDER";
  if (low.includes("feishin")) return "FEISHIN";
  if (low.includes("dopamine")) return "DOPAMINE";
  if (low.includes("tidal")) return "TIDAL";
  if (low.includes("deezer")) return "DEEZER";
  if (low.includes("youtube music") || low.includes("youtubemusic")) return "YT MUSIC";
  if (low.includes("soundcloud")) return "SOUNDCLOUD";
  if (low.includes("potplayer")) return "POTPLAYER";
  if (low.includes("vlc")) return "VLC";
  return sourceApp.replace(/\.exe$/i, "").toUpperCase().slice(0, 10);
}
let lastCapsulePointerDownModId: string | null = null;
let leaveCollapseTimer: number | null = null;
let pinnedOpen = false;
let lastRenderedModuleIds = "";
let lastPagerFooterKey = "";
let lastSidebarModulesKey = "";
let lastTabsModulesKey = "";
let headerStaticIconsReady = false;
let lastHeaderLayout: IslandLayoutMode | null = null;
let lastHeaderPinned: boolean | null = null;
let lastHeaderUpdateAvailable: boolean | null = null;
let activePageModuleId: string | null = null;
let lastSavedPageModuleId: string | null = null;
let lastWheelTurnAt = 0;

const AGENT_TERMINAL_REMINDER_MS = 90_000;
const AGENT_CHIP_MIN_DWELL_MS = 5000;
type AgentChipSpec = {
  moduleId: string;
  iconName: IconName | null;
  text: string;
  highlight?: boolean;
  tone?: "alert" | "done";
  agent?: boolean;
};
let agentChipShown: AgentChipSpec | null = null;
let agentChipShownAt = 0;
let agentChipRefreshTimer: number | null = null;
const acknowledgedAgentAlerts = new Map<string, number>();
const autoOpenedApprovalIds = new Set<string>();
const autoOpenedWaitingKeys = new Set<string>();
let islandAutoExpandedForAgent = false;
let lastAgentSessionCount = 0;
let agentAutoCollapseTimer: number | null = null;
const AGENT_AUTO_COLLAPSE_DELAY_MS = 6000;

function isAgentChoiceTool(tool?: string | null): boolean {
  const lower = (tool ?? "").trim().toLowerCase();
  return (
    lower === "ask_question" ||
    lower === "askuserquestion" ||
    lower === "ask_user_question" ||
    lower === "request_user_input"
  );
}

function acknowledgeCurrentAgentAlerts(hud?: AiAgentHudPayload | null) {
  if (!hud?.sessions?.length) return;
  let changed = false;
  const toSync: { session_id: string; updated_at_ms: number }[] = [];
  for (const s of hud.sessions) {
    if (s.phase === "completed" || s.phase === "error") {
      if (acknowledgedAgentAlerts.get(s.session_id) !== s.updated_at_ms) {
        acknowledgedAgentAlerts.set(s.session_id, s.updated_at_ms);
        changed = true;
      }
      if (s.alert_acked_ms !== s.updated_at_ms) {
        toSync.push({ session_id: s.session_id, updated_at_ms: s.updated_at_ms });
      }
    }
  }
  if (toSync.length > 0) {
    void invoke("ai_agent_hud_action", {
      action: "ack_alerts",
      payload: { alerts: toSync },
    });
  }
  if (changed && state) {
    updateCapsuleClockAndChips();
  }
}
let suppressCapsuleClickUntil = 0;
let lastInteractionAt = Date.now();
let autoAvoiding = false;
let petAnchored = false;
let lastHealthBadgeKey = "";
let prevHealthWaterPending = false;
let prevHealthSedentaryPending = false;
let healthStateSeeded = false;
let edgeGlowTimer: number | null = null;
let lastChipsHtmlKey = "";
let lastLyricsBandKey = "";

function triggerEdgeGlow(color = "#38bdf8") {
  if (!state || state.config.general.edge_glow_enabled === false) return;
  morphEl.style.setProperty("--edge-glow-color", color);
  morphEl.classList.remove("is-edge-glow");
  void morphEl.offsetWidth;
  morphEl.classList.add("is-edge-glow");
  if (edgeGlowTimer !== null) window.clearTimeout(edgeGlowTimer);
  edgeGlowTimer = window.setTimeout(() => {
    edgeGlowTimer = null;
    morphEl.classList.remove("is-edge-glow");
  }, 1250);
}
let capsLockOn = false;
let activeInputHud: {
  kind: "caps_lock" | "input_language";
  label: string;
  active: boolean;
} | null = null;
let inputHudTimer: number | null = null;

// Module sub-view state (preserved across 1-2s telemetry updates)
let sysSubTab: "overview" | "cpu" | "gpu" | "mem" | "disk" | "net" = "overview";
let sysRenderedTab: string = "";
let batteryPage = 0;
let batterySelectedId: string | null = null;
let weatherSunView = false;
let weatherForecastMode: "daily" | "hourly" = "daily";
let weatherPickerOpen = false;
let weatherCooldownUntil = 0;
let weatherLoading = false;
let weatherCooldownTimer: number | null = null;
let healthSubTab: "water" | "sedentary" = "water";
let waterChartMode: "ring" | "chart" = "ring";
let clipToast = "";
let shelfToolBusy = false;
let shelfSmartResult: {
  kind: string;
  text: string;
  lines: string[];
  pages?: number | null;
  sourceName?: string;
} | null = null;
let confirmClearShelfUntil = 0;
let confirmClearClipsUntil = 0;
let aiDetailExpanded = false;
let bentoHeroId: string | null = null;
let wordCardRevealed = false;
let wordQuizWordId: string | null = null;
let wordQuizWrongIds = new Set<string>();
let wordQuizCorrectPicked = false;
let wordQuizTimer: number | null = null;
let wordActionLockedId: string | null = null;
let wordSpellInput = "";
let wordSpellFeedback: "idle" | "wrong" | "correct" = "idle";
let wordSpellComposing = false;
let wordComboCount = 0;
let wordMascotReaction: "idle" | "happy" | "encourage" | "curious" = "idle";
let wordMascotTimer: number | null = null;
let confirmPostponeDueUntil = 0;
const wordExampleCache = new Map<string, { example: string; example_cn: string }>();
const wordExamplePending = new Set<string>();
let livePayMasked = (() => {
  try {
    return localStorage.getItem("hanbao.livePayMasked") === "1";
  } catch {
    return false;
  }
})();
let prevLivePayDigits = "";
let livePayConfettiDate = "";
let livePayExprTick = 0;
let lastInputLightsKey = "";

const LS_SAVED_CITIES = "hanbao.savedCities";
const LS_TEMP_UNIT = "hanbao.tempUnit";
const LS_LAST_PAGE_MODULE = "hanbao.lastPageModuleId";

function rememberActivePage(id: string | null) {
  if (!id || id === lastSavedPageModuleId) return;
  lastSavedPageModuleId = id;
  try {
    localStorage.setItem(LS_LAST_PAGE_MODULE, id);
  } catch {
    // ignore
  }
  void invoke("set_last_island_page", { moduleId: id }).catch(() => {});
}

let clockTimerId: number | null = null;
let clockTimerIsSeconds = false;

function getTempUnit(): "c" | "f" {
  return localStorage.getItem(LS_TEMP_UNIT) === "f" ? "f" : "c";
}

function fmtTemp(celsius: number, withUnit = true): string {
  const unit = getTempUnit();
  const val = unit === "f" ? Math.round((celsius * 9) / 5 + 32) : Math.round(celsius);
  return withUnit ? `${val}°${unit === "f" ? "F" : "C"}` : `${val}°`;
}

function getBatteryWidgetConfig(): BatteryWidgetConfig {
  return (
    state?.config.battery_widget ?? {
      location: "both",
      style: "ring",
      pinned_device_ids: [],
      low_battery_threshold: 20,
      taskbar_show_percent: true,
    }
  );
}

function getLowBatThreshold(): number {
  const v = getBatteryWidgetConfig().low_battery_threshold ?? 20;
  return Number.isFinite(v) ? Math.max(5, Math.min(50, v)) : 20;
}

function syncClockInterval() {
  const needSeconds = Boolean(state?.config.general.clock_seconds);
  if (clockTimerId !== null && clockTimerIsSeconds === needSeconds) return;
  if (clockTimerId !== null) window.clearInterval(clockTimerId);
  clockTimerIsSeconds = needSeconds;
  clockTimerId = window.setInterval(updateCapsuleClockAndChips, needSeconds ? 1000 : 15_000);
}

function getPinnedBatteryIds(): string[] {
  return getBatteryWidgetConfig().pinned_device_ids ?? [];
}

function getSavedCities(): string[] {
  try {
    const raw = localStorage.getItem(LS_SAVED_CITIES);
    const parsed = raw ? (JSON.parse(raw) as unknown) : [];
    if (Array.isArray(parsed)) {
      return parsed.filter((x): x is string => typeof x === "string" && x.trim().length > 0).slice(0, 6);
    }
  } catch {
    // ignore
  }
  return [];
}

function recordSavedCity(city: string) {
  const c = city.trim();
  if (!c) return;
  const list = [c, ...getSavedCities().filter((x) => x !== c)].slice(0, 6);
  localStorage.setItem(LS_SAVED_CITIES, JSON.stringify(list));
}

function escapeHtml(raw: string): string {
  return raw
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

const LAYOUT_LABELS: Record<IslandLayoutMode, string> = {
  single: "单页",
  bento: "便当",
  sidebar: "侧栏",
  tabs: "标签",
  grid: "网格",
  stack: "纵览",
};

function updateHeaderButtonIcons() {
  const layout = currentLayoutMode();
  if (btnLayoutCycle && layout !== lastHeaderLayout) {
    lastHeaderLayout = layout;
    btnLayoutCycle.innerHTML = `${icon("layout", 11)} <span>${LAYOUT_LABELS[layout]}</span>`;
    btnLayoutCycle.title = `当前排列：${LAYOUT_LABELS[layout]}（点击切换）`;
  }
  if (pinnedOpen !== lastHeaderPinned) {
    lastHeaderPinned = pinnedOpen;
    btnPin.classList.toggle("is-active", pinnedOpen);
    btnPin.innerHTML = `${icon("pin", 12)} <span>${pinnedOpen ? "已固定" : "固定"}</span>`;
  }
  const updateAvailable = state?.update?.status === "available";
  if (!headerStaticIconsReady || updateAvailable !== lastHeaderUpdateAvailable) {
    lastHeaderUpdateAvailable = updateAvailable;
    btnModules.innerHTML = `${icon("settings", 12)} <span>设置</span>${updateAvailable ? `<span class="header-update-dot" title="发现新版本"></span>` : ""}`;
  }
  if (!headerStaticIconsReady) {
    headerStaticIconsReady = true;
    btnUndock.innerHTML = `${icon("burger", 12)} <span>变回汉堡</span>`;
    pagerPrev.innerHTML = icon("chevronLeft", 14);
    pagerNext.innerHTML = icon("chevronRight", 14);
  }
}

function formatClock(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return `${String(m).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
}

function formatHms(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
}

function formatDurationShort(mins: number): string {
  if (mins >= 60) {
    const h = Math.floor(mins / 60);
    const m = mins % 60;
    return m > 0 ? `${h}h${m}m` : `${h}h`;
  }
  return `${mins}m`;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

function formatKbps(kbps: number): string {
  if (kbps >= 1024 * 1024) return `${(kbps / (1024 * 1024)).toFixed(1)} GB/s`;
  if (kbps >= 1024) return `${(kbps / 1024).toFixed(1)} MB/s`;
  return `${kbps.toFixed(0)} KB/s`;
}

function formatKbpsCompact(kbps: number): string {
  if (kbps >= 1024) return `${(kbps / 1024).toFixed(1)}M`;
  return `${Math.round(kbps)}K`;
}

function formatMbShort(mb: number): string {
  if (mb >= 1024) return `${(mb / 1024).toFixed(1)}G`;
  return `${Math.round(mb)}M`;
}

function formatLinkBps(bps: number): string {
  if (bps >= 1_000_000_000) return `${(bps / 1_000_000_000).toFixed(1)} Gbps`;
  return `${Math.round(bps / 1_000_000)} Mbps`;
}

function formatRelativeTime(ms: number): string {
  const diff = Math.max(0, Math.floor((Date.now() - ms) / 1000));
  if (diff < 60) return "刚刚";
  if (diff < 3600) return `${Math.floor(diff / 60)}分钟前`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}小时前`;
  return `${Math.floor(diff / 86400)}天前`;
}

function deviceIconName(kind: string): IconName {
  switch (kind) {
    case "earbuds":
    case "headphones":
      return "headphones";
    case "mouse":
      return "mouse";
    case "keyboard":
      return "keyboard";
    case "gamepad":
      return "gamepad";
    case "watch":
      return "watch";
    case "speaker":
      return "speaker";
    case "laptop":
      return "laptop";
    default:
      return "battery";
  }
}

function weatherIconName(code: number, isDay: boolean): IconName {
  if (code === 0) return isDay ? "sun" : "moon";
  if (code === 1 || code === 2 || code === 3) return "cloud";
  if (code === 45 || code === 48) return "mist";
  if ((code >= 51 && code <= 67) || (code >= 80 && code <= 86)) return "cloudRain";
  if (code >= 71 && code <= 77) return "snow";
  if (code >= 95) return "storm";
  return isDay ? "sun" : "cloud";
}

function deviceBatteryColor(dev: WirelessBatteryDevice): string {
  if (dev.charging) return "#4CD97B";
  const thr = getLowBatThreshold();
  if (dev.percent < Math.min(12, thr)) return "#E05252";
  if (dev.percent < thr) return "var(--np-warn)";
  const bw = getBatteryWidgetConfig();
  const fallback = paletteFallbackColor(
    resolveEffectivePalette(state?.config.pet.palette ?? "teal", equippedGamePalette)
  );
  return resolveDeviceThemeColor(dev, bw.device_colors, fallback).color;
}

function buildSparklineSvg(points: BatteryHistorySampleDto[], w = 68, h = 18): string {
  if (points.length < 2) return "";
  const coords = points.map((p, idx) => {
    const x = (idx / (points.length - 1)) * w;
    const y = h - (Math.max(0, Math.min(100, p.percent)) / 100) * (h - 3) - 1.5;
    return `${x.toFixed(1)},${y.toFixed(1)}`;
  });
  return `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" style="flex-shrink:0"><polyline fill="none" stroke="var(--np-accent)" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" points="${coords.join(" ")}" /></svg>`;
}

function buildNumberSparkSvg(values: number[], maxVal = 100, w = 96, h = 24, color = "var(--np-accent)"): string {
  const pts = values.length >= 2 ? values : [0, values[0] ?? 0];
  const top = Math.max(1, maxVal);
  const coords = pts.map((v, idx) => {
    const x = (idx / (pts.length - 1)) * w;
    const y = h - (Math.max(0, Math.min(top, v)) / top) * (h - 4) - 2;
    return `${x.toFixed(1)},${y.toFixed(1)}`;
  });
  const area = `0,${h} ${coords.join(" ")} ${w},${h}`;
  return `<svg width="100%" height="${h}" viewBox="0 0 ${w} ${h}" preserveAspectRatio="none" style="display:block">
    <polygon points="${area}" fill="${color}" opacity="0.16" />
    <polyline fill="none" stroke="${color}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" points="${coords.join(" ")}" />
  </svg>`;
}

function buildTrendSvg(values: number[], maxVal = 100, w = 180, h = 34, color = "var(--np-accent)"): string {
  const pts = values.length >= 2 ? values : [0, values[0] ?? 0];
  const top = Math.max(1, maxVal);
  const coords = pts.map((v, idx) => {
    const x = (idx / (pts.length - 1)) * w;
    const y = h - (Math.max(0, Math.min(top, v)) / top) * (h - 5) - 2.5;
    return [x, y] as const;
  });
  const poly = coords.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(" ");
  const area = `0,${h} ${poly} ${w},${h}`;
  const last = coords[coords.length - 1];
  return `<svg width="100%" height="${h}" viewBox="0 0 ${w} ${h}" preserveAspectRatio="none" style="display:block">
    <line x1="0" y1="${(h * 0.5).toFixed(1)}" x2="${w}" y2="${(h * 0.5).toFixed(1)}" stroke="var(--np-rule)" stroke-width="0.7" stroke-dasharray="2 2" />
    <line x1="0" y1="${(h - 0.5).toFixed(1)}" x2="${w}" y2="${(h - 0.5).toFixed(1)}" stroke="var(--np-rule)" stroke-width="0.8" />
    <polygon points="${area}" fill="${color}" opacity="0.16" />
    <polyline fill="none" stroke="${color}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" points="${poly}" />
    <circle cx="${last[0].toFixed(1)}" cy="${last[1].toFixed(1)}" r="2.2" fill="${color}" />
  </svg>`;
}

function buildMirrorSvg(
  topVals: number[],
  botVals: number[],
  maxVal: number,
  w = 240,
  h = 56,
  topColor = "var(--np-accent)",
  botColor = "var(--np-accent-2)"
): string {
  const topPts = topVals.length >= 2 ? topVals : [0, topVals[0] ?? 0];
  const botPts = botVals.length >= 2 ? botVals : [0, botVals[0] ?? 0];
  const topMax = Math.max(1, maxVal);
  const mid = h / 2;
  const half = mid - 2;
  const topCoords = topPts.map((v, idx) => {
    const x = (idx / (topPts.length - 1)) * w;
    const f = Math.max(0, Math.min(1, v / topMax));
    const y = mid - 1 - f * half;
    return `${x.toFixed(1)},${y.toFixed(1)}`;
  });
  const botCoords = botPts.map((v, idx) => {
    const x = (idx / (botPts.length - 1)) * w;
    const f = Math.max(0, Math.min(1, v / topMax));
    const y = mid + 1 + f * half;
    return `${x.toFixed(1)},${y.toFixed(1)}`;
  });
  const topPoly = topCoords.join(" ");
  const botPoly = botCoords.join(" ");
  const topArea = `0,${(mid - 1).toFixed(1)} ${topPoly} ${w},${(mid - 1).toFixed(1)}`;
  const botArea = `0,${(mid + 1).toFixed(1)} ${botPoly} ${w},${(mid + 1).toFixed(1)}`;
  return `<svg width="100%" height="${h}" viewBox="0 0 ${w} ${h}" preserveAspectRatio="none" style="display:block">
    <polygon points="${topArea}" fill="${topColor}" opacity="0.20" />
    <polyline fill="none" stroke="${topColor}" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" points="${topPoly}" />
    <polygon points="${botArea}" fill="${botColor}" opacity="0.16" />
    <polyline fill="none" stroke="${botColor}" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" points="${botPoly}" />
    <line x1="0" y1="${mid.toFixed(1)}" x2="${w}" y2="${mid.toFixed(1)}" stroke="var(--np-border)" stroke-width="0.9" />
  </svg>`;
}

function buildRingSvg(percent: number, size: number, strokeWidth: number, color: string, openGap = false): string {
  const r = (size - strokeWidth) / 2;
  const cx = size / 2;
  const cy = size / 2;
  const circ = 2 * Math.PI * r;
  const arcSpan = openGap ? circ * (276 / 360) : circ;
  const clamped = Math.max(0, Math.min(100, percent));
  const filled = (clamped / 100) * arcSpan;
  const rot = openGap ? 132 : -90;
  return `<svg width="${size}" height="${size}" viewBox="0 0 ${size} ${size}" style="display:block;flex-shrink:0">
    <circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="var(--np-gauge-track)" stroke-width="${strokeWidth}" stroke-dasharray="${arcSpan.toFixed(2)} ${circ.toFixed(2)}" stroke-linecap="round" transform="rotate(${rot} ${cx} ${cy})" />
    <circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="${color}" stroke-width="${strokeWidth}" stroke-dasharray="${filled.toFixed(2)} ${circ.toFixed(2)}" stroke-linecap="round" transform="rotate(${rot} ${cx} ${cy})" style="transition:stroke-dasharray 260ms var(--ease-out)" />
  </svg>`;
}

function renderChipHtml(iconName: IconName | null, text: string): string {
  const safeText = escapeHtml(text);
  return iconName ? `${icon(iconName, 11)}<span>${safeText}</span>` : `<span>${safeText}</span>`;
}

type HealthReminderKind = "water" | "sedentary";

function healthBadgeSvg(kind: HealthReminderKind, size: number): string {
  if (kind === "water") {
    return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path d="M5.5 11.5h10l-1.3 8.2a1 1 0 0 1-1 .8H7.8a1 1 0 0 1-1-.8l-1.3-8.2z" fill="#3B82F6" opacity="0.88"/>
      <path d="M4 5.5h13l-1.7 14a1.2 1.2 0 0 1-1.2 1H6.9a1.2 1.2 0 0 1-1.2-1L4 5.5z" stroke="#38BDF8" stroke-width="1.8" stroke-linejoin="round"/>
      <path d="M16.6 8.5h2.2a2 2 0 0 1 1.9 2.5l-.6 2.5a2 2 0 0 1-1.9 1.5h-2.1" stroke="#38BDF8" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
      <line x1="7.2" y1="8.2" x2="7.7" y2="10.8" stroke="rgba(255,255,255,0.72)" stroke-width="1.2" stroke-linecap="round"/>
    </svg>`;
  }
  return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="#4ADE80" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d="M7 4.5v7.5"/>
    <rect x="6" y="12" width="12" height="2.8" rx="1" fill="#22C55E" fill-opacity="0.35"/>
    <path d="M7.5 14.8v5.2M16.5 14.8v5.2"/>
  </svg>`;
}

function getPendingHealthBadges(): HealthReminderKind[] {
  if (!state) return [];
  const enabled = state.modules.some(
    (m) => m.manifest.id === "health-reminder" && !m.manifest.coming_soon && m.enabled
  );
  if (!enabled) return [];
  const h = state.module_data["health-reminder"] as HealthReminderPayload | undefined;
  if (!h) return [];
  const list: HealthReminderKind[] = [];
  if (h.water_pending && h.water_remind_enabled !== false) {
    list.push("water");
  }
  if (h.sedentary_pending && h.sedentary_remind_enabled !== false) {
    list.push("sedentary");
  }
  return list;
}

function confirmHealthBadge(kind: HealthReminderKind) {
  capMascot.react("happy");
  headerMascot.react("happy");
  void invoke("health_action", {
    action: kind === "water" ? "confirm_water" : "confirm_sedentary",
  });
}

function syncSideBubbleGeom(reveal: number, opening: boolean) {
  const count = Number(healthSideBubble.dataset.count || "0");
  if (count <= 0) {
    healthSideBubble.style.opacity = "0";
    healthSideBubble.style.pointerEvents = "none";
    return;
  }
  const edge = currentEdge();
  const target = openTargetRect(edge);
  const bx = edge === "right" ? target.x - 8 - 40 : target.x + target.w + 8;
  const panelTop = morphPhase === "open" ? ySpring.pos : target.y;
  const by = edge === "top" ? panelTop + 8 : panelTop;
  const scale = lerp(0.65, 1.0, reveal);

  healthSideBubble.style.left = `${bx.toFixed(2)}px`;
  healthSideBubble.style.top = `${by.toFixed(2)}px`;
  healthSideBubble.style.opacity = reveal.toFixed(3);
  healthSideBubble.style.transform = `scale(${scale.toFixed(3)})`;
  healthSideBubble.style.pointerEvents = reveal > 0.65 && opening ? "auto" : "none";
}

function syncHealthBadges() {
  const badges = getPendingHealthBadges();
  const h = state?.module_data["health-reminder"] as HealthReminderPayload | undefined;
  const nowWater = badges.includes("water");
  const nowSedentary = badges.includes("sedentary");
  const islandVisible = Boolean(state && (state.docked || state.config.general.coexistence_mode));
  if (healthStateSeeded) {
    if (!prevHealthWaterPending && nowWater) {
      if (islandVisible && h?.remind_sound_enabled) playGentleChime("water");
      triggerEdgeGlow("#38bdf8");
    } else if (!prevHealthSedentaryPending && nowSedentary) {
      if (islandVisible && h?.remind_sound_enabled) playGentleChime("sedentary");
      triggerEdgeGlow("#22c55e");
    }
  }
  prevHealthWaterPending = nowWater;
  prevHealthSedentaryPending = nowSedentary;
  if (state) healthStateSeeded = true;

  const key = badges.join(",");
  const badgeChanged = key !== lastHealthBadgeKey;
  if (badgeChanged) {
    lastHealthBadgeKey = key;
    if (badges.length === 0) {
      capHealthBadges.innerHTML = "";
      healthSideBubble.innerHTML = "";
      healthSideBubble.dataset.count = "0";
      if (panelHealthBadges) panelHealthBadges.innerHTML = "";
    } else {
      capHealthBadges.innerHTML = badges
        .map((kind) => {
          const tip =
            kind === "water"
              ? "待喝水 · 点击记录喝水并重新计时"
              : "待活动 · 点击记录起身活动并重新计时";
          return `<button type="button" class="cap-health-btn" data-health-kind="${kind}" title="${tip}">${healthBadgeSvg(kind, 14)}<span class="health-dot" aria-hidden="true"></span></button>`;
        })
        .join("");

      if (panelHealthBadges) {
        panelHealthBadges.innerHTML = badges
          .map((kind) => {
            const label = kind === "water" ? "待喝水" : "待活动";
            const cls = kind === "sedentary" ? " is-sedentary" : "";
            const tip =
              kind === "water"
                ? "点击记录喝水并重新计时"
                : "点击记录起身活动并重新计时";
            return `<button type="button" class="panel-health-pill${cls}" data-health-kind="${kind}" title="${tip}">${healthBadgeSvg(kind, 12)}<span>${label}</span></button>`;
          })
          .join("");
        panelHealthBadges.querySelectorAll<HTMLButtonElement>("[data-health-kind]").forEach((btn) => {
          btn.addEventListener("pointerdown", (e) => e.stopPropagation());
          btn.addEventListener("click", (e) => {
            e.stopPropagation();
            const kind = btn.dataset.healthKind as HealthReminderKind;
            if (kind) confirmHealthBadge(kind);
          });
        });
      }

      healthSideBubble.dataset.count = String(badges.length);
      healthSideBubble.innerHTML = badges
        .map((kind) => {
          const tip =
            kind === "water"
              ? "待喝水 · 点击记录喝水并重新计时"
              : "待活动 · 点击记录起身活动并重新计时";
          return `<button type="button" class="side-health-btn" data-health-kind="${kind}" title="${tip}">${healthBadgeSvg(kind, 19)}<span class="health-dot" aria-hidden="true"></span></button>`;
        })
        .join("");

      capHealthBadges.querySelectorAll<HTMLButtonElement>("[data-health-kind]").forEach((btn) => {
        btn.addEventListener("pointerdown", (e) => {
          e.stopPropagation();
        });
        btn.addEventListener("click", (e) => {
          e.stopPropagation();
          const kind = btn.dataset.healthKind as HealthReminderKind;
          if (kind) confirmHealthBadge(kind);
        });
      });

      healthSideBubble.querySelectorAll<HTMLButtonElement>("[data-health-kind]").forEach((btn) => {
        btn.addEventListener("click", (e) => {
          e.stopPropagation();
          const kind = btn.dataset.healthKind as HealthReminderKind;
          if (kind) confirmHealthBadge(kind);
        });
      });
    }
  }

  if (badgeChanged && !activeInputHud) {
    syncDynamicCapsuleSize();
  }

  const opening = morphPhase === "opening" || morphPhase === "open";
  const reveal = morphPhase === "open" ? 1 : morphPhase === "collapsed" || morphPhase === "swell" ? 0 : Number(morphEl.style.getPropertyValue("--panel-opacity") || "0");
  syncSideBubbleGeom(reveal, opening);
  syncCapsuleReminderGlow();
}

function syncCapsuleReminderGlow() {
  if (!state) {
    delete morphEl.dataset.reminderTone;
    return;
  }
  const enabledIds = new Set(getEnabledModules().map((m) => m.manifest.id));
  const nowMs = Date.now();
  let hasAlert = getPendingHealthBadges().length > 0;
  let hasDone = false;

  if (!hasAlert && enabledIds.has("pomodoro-focus")) {
    const p = state.module_data["pomodoro-focus"] as PomodoroFocusPayload | undefined;
    if (p?.active_reminder) {
      hasAlert = true;
    }
  }

  if (!hasAlert && enabledIds.has("wireless-battery")) {
    const b = state.module_data["wireless-battery"] as WirelessBatteryPayload | undefined;
    if (b?.devices?.some((d) => !d.charging && d.percent <= 15)) {
      hasAlert = true;
    }
  }

  if (enabledIds.has("ai-agent-hud")) {
    const hud = state.module_data["ai-agent-hud"] as AiAgentHudPayload | undefined;
    const sessions = hud?.sessions ?? [];
    if (
      (hud?.pending_approvals?.length ?? 0) > 0 ||
      sessions.some((s) => s.phase === "waiting_approval")
    ) {
      hasAlert = true;
    } else {
      const isUnackedTerminal = (s: {
        session_id: string;
        updated_at_ms: number;
        alert_acked_ms?: number | null;
      }) =>
        nowMs - s.updated_at_ms <= AGENT_TERMINAL_REMINDER_MS &&
        s.alert_acked_ms !== s.updated_at_ms &&
        acknowledgedAgentAlerts.get(s.session_id) !== s.updated_at_ms;
      if (sessions.some((s) => s.phase === "error" && isUnackedTerminal(s))) {
        hasAlert = true;
      } else if (sessions.some((s) => s.phase === "completed" && isUnackedTerminal(s))) {
        hasDone = true;
      }
    }
  }

  if (hasAlert) {
    morphEl.dataset.reminderTone = "alert";
  } else if (hasDone) {
    morphEl.dataset.reminderTone = "done";
  } else {
    delete morphEl.dataset.reminderTone;
  }
}

function syncInputStatusLights() {
  const modEnabled = Boolean(
    state?.modules.some((m) => m.manifest.id === "input-status" && !m.manifest.coming_soon && m.enabled)
  );
  if (!modEnabled) {
    if (lastInputLightsKey !== "OFF") {
      lastInputLightsKey = "OFF";
      capInputLights.hidden = true;
      capInputLights.innerHTML = "";
      if (!activeInputHud) {
        syncDynamicCapsuleSize();
      }
    }
    return;
  }

  const inp = state?.module_data["input-status"] as InputStatusPayload | undefined;
  const capsOn = inp ? inp.caps_lock : capsLockOn;
  const showLang = inp ? inp.show_lang_indicator : true;
  const showCaps = inp ? inp.show_caps_indicator : true;
  const showNum = inp ? inp.show_num_indicator : false;
  const showScroll = inp ? inp.show_scroll_indicator : false;

  const parts: string[] = [];
  if (showLang && inp) {
    parts.push(
      `<span class="cap-lang-pill${inp.is_native ? " is-native" : ""}" title="当前输入模式：${escapeHtml(inp.lang_label)}">${escapeHtml(inp.lang_short || "英")}</span>`
    );
  }
  if (showNum) {
    parts.push(
      `<span class="cap-lock-chip${inp?.num_lock ? " is-on" : ""}" title="Num Lock">NUM</span>`
    );
  }
  if (showScroll) {
    parts.push(
      `<span class="cap-lock-chip${inp?.scroll_lock ? " is-on" : ""}" title="Scroll Lock">SCR</span>`
    );
  }
  if (showCaps && capsOn) {
    parts.push(
      `<span class="cap-caps-indicator" title="大写锁定已开启"><svg width="13" height="13" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M4 11L12 3L20 11H15V16.5Q15 17 14.5 17H9.5Q9 17 9 16.5V11Z M8.8 19H15.2Q16 19 16 19.8V20.2Q16 21 15.2 21H8.8Q8 21 8 20.2V19.8Q8 19 8.8 19Z"/></svg></span>`
    );
  }

  const html = parts.join("");
  const key = html || "EMPTY";
  if (key === lastInputLightsKey) return;
  lastInputLightsKey = key;
  capInputLights.innerHTML = html;
  capInputLights.hidden = parts.length === 0;
  if (!activeInputHud) {
    syncDynamicCapsuleSize();
  }
}

function inputHudLangGlyph(label: string): string {
  switch (label) {
    case "中文":
      return "中";
    case "英语":
      return "EN";
    case "日语":
      return "日";
    case "韩语":
      return "韩";
    default:
      return "Aa";
  }
}

function buildHudNoticeHtml(
  hud: { kind: "caps_lock" | "input_language"; label: string; active: boolean },
  isSide: boolean
): string {
  if (hud.kind === "caps_lock") {
    const color = hud.active ? "#34D399" : "var(--np-ink-muted)";
    const stateText = isSide ? (hud.active ? "开启" : "关闭") : hud.label;
    return `
      <span class="cap-hud-left">
        <span class="cap-hud-icon" style="color:${color}">
          <svg width="17" height="17" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
            <path d="M4 11L12 3L20 11H15V16.5Q15 17 14.5 17H9.5Q9 17 9 16.5V11Z M8.8 19H15.2Q16 19 16 19.8V20.2Q16 21 15.2 21H8.8Q8 21 8 20.2V19.8Q8 19 8.8 19Z"/>
          </svg>
        </span>
        <span class="cap-hud-title">大写锁定</span>
      </span>
      <span class="cap-hud-state" style="color:${color}">${escapeHtml(stateText)}</span>
    `;
  }
  const glyph = inputHudLangGlyph(hud.label);
  const badgeColor = hud.active ? "var(--np-ink-strong)" : "var(--np-ink-subtle)";
  const stateColor = hud.active ? "var(--np-accent)" : "var(--np-ink-subtle)";
  const stateText = isSide ? glyph : hud.label;
  return `
    <span class="cap-hud-left">
      <span class="cap-hud-icon" style="color:${badgeColor}">
        <span class="cap-hud-lang-badge">${escapeHtml(glyph)}</span>
      </span>
      <span class="cap-hud-title">输入语言</span>
    </span>
    <span class="cap-hud-state" style="color:${stateColor}">${escapeHtml(stateText)}</span>
  `;
}

function clearInputHudNotice(immediate = false) {
  if (inputHudTimer !== null) {
    window.clearTimeout(inputHudTimer);
    inputHudTimer = null;
  }
  if (!activeInputHud && !capsule.classList.contains("is-hud-active")) return;
  activeInputHud = null;
  capsule.classList.remove("is-hud-active");
  capHudNotice.classList.remove("is-pop");
  syncCoexistenceChrome();

  if (immediate || morphPhase === "open" || morphPhase === "opening") {
    return;
  }

  syncDynamicCapsuleSize();

  const edge = currentEdge();
  const isSide = edge === "left" || edge === "right";
  if (!petAnchored) {
    if (!isSide && dynamicCapsuleHorizW > sentWindowHorizW) {
      xSpring.pos += (dynamicCapsuleHorizW - sentWindowHorizW) * 0.5;
      sentWindowHorizW = dynamicCapsuleHorizW;
      pendingWindowShrink = false;
      void invoke("resize_island_capsule", {
        horizVisW: dynamicCapsuleHorizW,
        vertVisH: dynamicCapsuleVertH,
      }).catch(() => {});
    } else if (isSide && dynamicCapsuleVertH > sentWindowVertH) {
      ySpring.pos += (dynamicCapsuleVertH - sentWindowVertH) * 0.5;
      sentWindowVertH = dynamicCapsuleVertH;
      pendingWindowShrink = false;
      void invoke("resize_island_capsule", {
        horizVisW: dynamicCapsuleHorizW,
        vertVisH: dynamicCapsuleVertH,
      }).catch(() => {});
    } else {
      pendingWindowShrink = isSide
        ? sentWindowVertH > dynamicCapsuleVertH
        : sentWindowHorizW > dynamicCapsuleHorizW;
    }
  }
  const rest = collapsedRestRect(edge);
  xSpring.tune(SPRING_CLOSE.k, SPRING_CLOSE.zeta);
  ySpring.tune(SPRING_CLOSE.k, SPRING_CLOSE.zeta);
  wSpring.tune(SPRING_CLOSE.k, SPRING_CLOSE.zeta);
  hSpring.tune(SPRING_CLOSE.k, SPRING_CLOSE.zeta);
  xSpring.target = rest.x;
  ySpring.target = rest.y;
  wSpring.target = rest.w;
  hSpring.target = rest.h;
  ensureMorphLoop();
}

function showInputHudNotice(payload: {
  kind: "caps_lock" | "input_language";
  label: string;
  active: boolean;
  caps_lock_on: boolean;
}) {
  capsLockOn = Boolean(payload.caps_lock_on);
  syncInputStatusLights();

  if (!state) return;
  const gen = state.config.general;
  const inp = state.module_data["input-status"] as InputStatusPayload | undefined;
  if (payload.kind === "caps_lock" && inp?.caps_lock_hud === false) return;
  if (payload.kind === "input_language" && inp?.input_language_hud === false) return;
  if (gen.minimal_capsule || autoAvoiding) {
    clearInputHudNotice();
    return;
  }

  const islandVisible = state.docked || gen.coexistence_mode;
  if (!islandVisible || petAnchored) return;
  if (morphPhase !== "collapsed" && morphPhase !== "swell") return;

  const edge = currentEdge();
  const isSide = edge === "left" || edge === "right";
  activeInputHud = {
    kind: payload.kind,
    label: payload.label,
    active: payload.active,
  };
  syncCoexistenceChrome();

  capHudNotice.innerHTML = buildHudNoticeHtml(activeInputHud, isSide);
  capsule.classList.add("is-hud-active");
  capHudNotice.classList.remove("is-pop");
  void capHudNotice.offsetWidth;
  capHudNotice.classList.add("is-pop");

  const hudSize = inputHudCapsuleSize(edge);
  const hudW = hudSize.w;
  const hudH = hudSize.h;
  if (!isSide && sentWindowHorizW < hudW) {
    xSpring.pos += (hudW - sentWindowHorizW) * 0.5;
    sentWindowHorizW = hudW;
    pendingWindowShrink = false;
    void invoke("resize_island_capsule", {
      horizVisW: hudW,
      vertVisH: dynamicCapsuleVertH,
      horizVisH: sentWindowHorizH,
    }).catch(() => {});
  } else if (isSide && sentWindowVertH < hudH) {
    ySpring.pos += (hudH - sentWindowVertH) * 0.5;
    sentWindowVertH = hudH;
    pendingWindowShrink = false;
    void invoke("resize_island_capsule", {
      horizVisW: dynamicCapsuleHorizW,
      vertVisH: hudH,
    }).catch(() => {});
  }

  const rest = collapsedRestRect(edge);
  xSpring.tune(SPRING_SWELL.k, 0.84);
  ySpring.tune(SPRING_SWELL.k, 0.84);
  wSpring.tune(SPRING_SWELL.k, 0.84);
  hSpring.tune(SPRING_SWELL.k, 0.84);
  xSpring.target = rest.x;
  ySpring.target = rest.y;
  wSpring.target = rest.w;
  hSpring.target = rest.h;
  ensureMorphLoop();

  if (inputHudTimer !== null) {
    window.clearTimeout(inputHudTimer);
  }
  const hudDurMs = Math.max(1600, Math.min(4500, (state.config.general.notification_duration_secs ?? 8) * 300));
  inputHudTimer = window.setTimeout(() => {
    inputHudTimer = null;
    clearInputHudNotice();
  }, hudDurMs);
}

function syncMascotState() {
  if (!state) return;
  const enabled = new Set(
    state.modules.filter((m) => !m.manifest.coming_soon && m.enabled).map((m) => m.manifest.id)
  );

  let next: MascotState = "awake";
  const pomo = enabled.has("pomodoro-focus")
    ? (state.module_data["pomodoro-focus"] as PomodoroFocusPayload | undefined)
    : undefined;
  const health = enabled.has("health-reminder")
    ? (state.module_data["health-reminder"] as HealthReminderPayload | undefined)
    : undefined;
  const bat = enabled.has("wireless-battery")
    ? (state.module_data["wireless-battery"] as WirelessBatteryPayload | undefined)
    : undefined;
  const sys = enabled.has("sysinfo")
    ? (state.module_data["sysinfo"] as SysinfoPayload | undefined)
    : undefined;

  const lowBatThr = getLowBatThreshold();
  const hasLowBat = Boolean(bat?.devices?.some((d) => d.percent < lowBatThr && !d.charging));
  const idleMs = Date.now() - lastInteractionAt;

  if (
    pomo?.active_reminder ||
    (health?.water_pending && health.water_remind_enabled !== false) ||
    (health?.sedentary_pending && health.sedentary_remind_enabled !== false) ||
    hasLowBat
  ) {
    next = "worried";
  } else if (pomo?.running && pomo.phase === "focus") {
    next = "focused";
  } else if (state.mood === "working" || (sys && sys.cpu_percent > 75)) {
    next = "working";
  } else if (idleMs > 90_000) {
    next = "dozing";
  }

  capMascot.setState(next);
  headerMascot.setState(next);

  const islandVisible = state.docked || state.config.general.coexistence_mode;
  const isOpen = morphPhase === "open" || morphPhase === "opening";
  const showCapMascot = state.config.general.show_mascot_in_capsule !== false;
  capMascot.setPaused(!islandVisible || isOpen || !showCapMascot);
  headerMascot.setPaused(!islandVisible || !isOpen);
}

function updateCapsuleClockAndChips() {
  const now = new Date();
  const gen = state?.config.general;
  let rawH = now.getHours();
  let monthNum = now.getMonth() + 1;
  let dayNum = now.getDate();
  let mm = String(now.getMinutes()).padStart(2, "0");
  let ss = String(now.getSeconds()).padStart(2, "0");
  const tz = gen?.clock_timezone?.trim();
  if (tz) {
    try {
      const parts = new Intl.DateTimeFormat("en-US", {
        timeZone: tz,
        hour12: false,
        month: "numeric",
        day: "numeric",
        hour: "2-digit",
        minute: "2-digit",
        second: "2-digit",
      }).formatToParts(now);
      const get = (type: string) => parts.find((p) => p.type === type)?.value;
      const hStr = get("hour");
      const mStr = get("minute");
      const sStr = get("second");
      const moStr = get("month");
      const dStr = get("day");
      if (hStr != null && mStr != null && sStr != null) {
        rawH = Number(hStr) % 24;
        mm = mStr.padStart(2, "0");
        ss = sStr.padStart(2, "0");
      }
      if (moStr != null && dStr != null) {
        monthNum = Number(moStr);
        dayNum = Number(dStr);
      }
    } catch {
      // Invalid IANA timezone string: fall back cleanly to local clock.
    }
  }
  const hNum = gen?.clock_12h ? rawH % 12 || 12 : rawH;
  const hh = String(hNum).padStart(2, "0");
  const edge = (shell.dataset.edge || "top") as DockEdge;
  const isSide = edge === "left" || edge === "right";
  if (isSide) {
    capClock.textContent = `${hh}\n${mm}`;
  } else {
    const ampm = gen?.clock_12h ? (rawH >= 12 ? "PM " : "AM ") : "";
    const secPart = gen?.clock_seconds ? `:${ss}` : "";
    const datePart = gen?.show_date_in_capsule
      ? `${monthNum}/${dayNum} `
      : "";
    capClock.textContent = `${datePart}${ampm}${hh}:${mm}${secPart}`;
  }

  if (!state) return;
  const hiddenCaps = new Set(gen?.capsule_hidden_modules ?? []);
  const orderedMods = getEnabledModules().filter((m) => !hiddenCaps.has(m.manifest.id));

  let lyricsBandHtml = "";
  let lyricsBandRowCount = 0;
  let lyricsBandMediaModId = "";
  let lyricsBandFallbackTitle = "";
  let lyricsBandIsPlaying = false;

  const chips: {
    moduleId: string;
    iconName: IconName | null;
    text: string;
    highlight?: boolean;
    tone?: "alert" | "done";
    rawHtml?: string;
    wide?: boolean;
    placeholder?: boolean;
    agent?: boolean;
  }[] = [];

  for (const mod of orderedMods) {
    switch (mod.manifest.id) {
      case "pomodoro-focus": {
        const p = state.module_data["pomodoro-focus"] as PomodoroFocusPayload | undefined;
        if (p?.active_reminder) {
          chips.push({
            moduleId: mod.manifest.id,
            iconName: "alert",
            text: isSide ? "REM" : "提醒",
            highlight: true,
            tone: "alert",
          });
        } else if (p?.running) {
          const prefix = p.phase === "break" ? "BRK" : "FOC";
          chips.push({
            moduleId: mod.manifest.id,
            iconName: "timer",
            text: isSide ? formatClock(p.remaining_secs) : `${prefix} ${formatClock(p.remaining_secs)}`,
            highlight: true,
            wide: true,
          });
        }
        break;
      }

      case "weather": {
        const w = state.module_data["weather"] as WeatherPayload | undefined;
        if (w) {
          chips.push({
            moduleId: mod.manifest.id,
            iconName: weatherIconName(w.weather_code, w.is_day),
            text: fmtTemp(w.temp_c, false),
          });
        } else {
          chips.push({
            moduleId: mod.manifest.id,
            iconName: "cloud",
            text: "--°",
            placeholder: true,
          });
        }
        break;
      }

      case "wireless-battery": {
        const bw = getBatteryWidgetConfig();
        if (bw.location === "island" || bw.location === "both") {
          const b = state.module_data["wireless-battery"] as WirelessBatteryPayload | undefined;
          const st: BatteryResidentStyle = bw.style ?? "ring";
          if (b === undefined) {
            const pinnedCount = (bw.pinned_device_ids ?? []).length;
            const expectedCount = pinnedCount > 0 ? Math.min(pinnedCount, isSide ? 1 : 2) : 1;
            const mutedCol = "var(--np-border-strong)";
            for (let i = 0; i < expectedCount; i++) {
              if (st === "ring") {
                const ring = buildRingSvg(0, 14, 2, mutedCol);
                chips.push({
                  moduleId: mod.manifest.id,
                  iconName: null,
                  text: "",
                  placeholder: true,
                  rawHtml: isSide
                    ? `<span class="cap-mini-ring" title="设备电量探测中">${ring}</span>`
                    : `<span class="cap-mini-ring" title="设备电量探测中">${ring}<span>--%</span></span>`,
                });
              } else if (st === "bar") {
                const barSvg = `<svg width="18" height="10" viewBox="0 0 18 10" style="flex-shrink:0"><rect x="0.7" y="1" width="14.5" height="8" rx="1.6" fill="none" stroke="currentColor" stroke-width="1.2"/><rect x="15.8" y="3" width="1.5" height="4" rx="0.6" fill="currentColor"/></svg>`;
                chips.push({
                  moduleId: mod.manifest.id,
                  iconName: null,
                  text: "",
                  placeholder: true,
                  rawHtml: isSide
                    ? barSvg
                    : `<span style="display:inline-flex;align-items:center;gap:4px">${barSvg}<span>--%</span></span>`,
                });
              } else if (st === "minimal") {
                chips.push({
                  moduleId: mod.manifest.id,
                  iconName: null,
                  text: "--%",
                  placeholder: true,
                  rawHtml: `<span style="display:inline-flex;align-items:center;gap:4px"><span style="width:6px;height:6px;border-radius:50%;background:${mutedCol};flex-shrink:0"></span><span>--%</span></span>`,
                });
              } else if (st === "vertical") {
                chips.push({
                  moduleId: mod.manifest.id,
                  iconName: null,
                  text: "",
                  placeholder: true,
                  rawHtml: `<span class="cap-bat-vert" title="设备电量探测中"><span class="cap-bat-vert-ic" style="color:var(--np-ink-muted)">${icon("battery", 11)}</span><span class="cap-bat-vert-pct">--%</span></span>`,
                });
              } else {
                chips.push({
                  moduleId: mod.manifest.id,
                  iconName: null,
                  text: "",
                  placeholder: true,
                  rawHtml: isSide
                    ? `<span style="display:inline-flex;align-items:center;gap:2px"><span style="color:var(--np-ink-muted);display:inline-flex">${icon("battery", 10)}</span><span>--%</span></span>`
                    : `<span style="display:inline-flex;align-items:center;gap:3px"><span style="color:var(--np-ink-muted);display:inline-flex">${icon("battery", 11)}</span><span>--%</span></span>`,
                });
              }
            }
          } else if (b.devices?.length) {
            const pinnedIds = bw.pinned_device_ids ?? [];
            let pickedDevices: WirelessBatteryDevice[] = [];
            if (pinnedIds.length > 0) {
              const byId = new Map(b.devices.map((x) => [x.id, x]));
              for (const id of pinnedIds) {
                const dev = byId.get(id);
                if (dev) pickedDevices.push(dev);
              }
            }
            if (pickedDevices.length === 0) {
              const periph = b.devices.find((x) => !x.id.startsWith("system:"));
              pickedDevices = [periph ?? b.devices[0]];
            }
            for (const d of pickedDevices.slice(0, isSide ? 1 : 2)) {
              const col = deviceBatteryColor(d);
              const lowTone: "alert" | undefined = !d.charging && d.percent <= 15 ? "alert" : undefined;
              if (st === "ring") {
                const ring = buildRingSvg(d.percent, 14, 2, col);
                chips.push({
                  moduleId: mod.manifest.id,
                  iconName: null,
                  text: "",
                  tone: lowTone,
                  rawHtml: isSide
                    ? `<span class="cap-mini-ring" title="${escapeHtml(d.name)} ${d.percent}%">${ring}</span>`
                    : `<span class="cap-mini-ring" title="${escapeHtml(d.name)} ${d.percent}%">${ring}<span>${d.percent}%</span></span>`,
                });
              } else if (st === "bar") {
                const barW = Math.max(2, Math.round((Math.max(0, Math.min(100, d.percent)) / 100) * 12));
                const barSvg = `<svg width="18" height="10" viewBox="0 0 18 10" style="flex-shrink:0"><rect x="0.7" y="1" width="14.5" height="8" rx="1.6" fill="none" stroke="currentColor" stroke-width="1.2"/><rect x="15.8" y="3" width="1.5" height="4" rx="0.6" fill="currentColor"/><rect x="2" y="2.3" width="${barW}" height="5.4" rx="0.8" fill="${col}"/></svg>`;
                chips.push({
                  moduleId: mod.manifest.id,
                  iconName: null,
                  text: "",
                  tone: lowTone,
                  rawHtml: isSide
                    ? barSvg
                    : `<span style="display:inline-flex;align-items:center;gap:4px">${barSvg}<span>${d.percent}%</span></span>`,
                });
              } else if (st === "minimal") {
                chips.push({
                  moduleId: mod.manifest.id,
                  iconName: null,
                  text: `${d.charging ? "⚡" : ""}${d.percent}%`,
                  tone: lowTone,
                  rawHtml: `<span style="display:inline-flex;align-items:center;gap:4px"><span style="width:6px;height:6px;border-radius:50%;background:${col};flex-shrink:0"></span><span>${d.charging ? "⚡" : ""}${d.percent}%</span></span>`,
                });
              } else if (st === "vertical") {
                chips.push({
                  moduleId: mod.manifest.id,
                  iconName: null,
                  text: "",
                  tone: lowTone,
                  rawHtml: `<span class="cap-bat-vert" title="${escapeHtml(d.name)} ${d.percent}%"><span class="cap-bat-vert-ic" style="color:${col}">${icon(deviceIconName(d.kind), 11)}${d.charging ? icon("bolt", 8) : ""}</span><span class="cap-bat-vert-pct">${d.percent}%</span></span>`,
                });
              } else {
                // pill
                chips.push({
                  moduleId: mod.manifest.id,
                  iconName: null,
                  text: "",
                  tone: lowTone,
                  rawHtml: isSide
                    ? `<span style="display:inline-flex;align-items:center;gap:2px"><span style="color:${col};display:inline-flex">${icon(deviceIconName(d.kind), 10)}</span><span>${d.percent}%</span></span>`
                    : `<span style="display:inline-flex;align-items:center;gap:3px"><span style="color:${col};display:inline-flex">${icon(deviceIconName(d.kind), 11)}</span><span>${d.charging ? "⚡" : ""}${d.percent}%</span></span>`,
                });
              }
            }
          }
        }
        break;
      }

      case "sysinfo": {
        const s = state.module_data["sysinfo"] as SysinfoPayload | undefined;
        const perfStyle = gen?.perf_bar_style ?? "gauges";
        const customMetrics = gen?.perf_custom_metrics ?? DEFAULT_PERF_CUSTOM_METRICS;
        const metricOrder = gen?.perf_metric_order;
        if (perfStyle !== "custom" || customMetrics.length > 0) {
          if (s) {
            const html = renderPerfBarHtml(perfStyle, s, {
              customMetrics,
              metricOrder,
              ringMetrics: gen?.perf_ring_metrics,
              isSide,
            });
            if (html) {
              chips.push({ moduleId: mod.manifest.id, iconName: null, text: "", rawHtml: html, wide: true });
            }
          } else {
            chips.push({
              moduleId: mod.manifest.id,
              iconName: "cpu",
              text: isSide ? "--%" : "CPU --%",
              placeholder: true,
            });
          }
        }
        break;
      }

      case "ai-quota": {
        const aq = state.module_data["ai-quota"] as AiQuotaPayload | undefined;
        const pinned = (aq?.accounts ?? []).filter((a) => a.enabled && a.pinned);
        if (pinned.length > 0) {
          const itemsHtml = pinned
            .slice(0, isSide ? 2 : 3)
            .map((acc) => buildAiCapsuleItemHtml(acc, isSide, aq?.balance_decimals))
            .join("");
          chips.push({
            moduleId: mod.manifest.id,
            iconName: null,
            text: "",
            rawHtml: `<span class="cap-ai-wrap">${itemsHtml}</span>`,
            wide: true,
          });
        }
        break;
      }

      case "live-pay": {
        const lp = state.module_data["live-pay"] as LivePayPayload | undefined;
        if (lp && lp.monthly_salary > 0) {
          const showCountdown =
            lp.pinned_show === "countdown" ||
            (lp.pinned_show === "rotate" && Math.floor(Date.now() / 8000) % 2 === 1);
          if (showCountdown) {
            chips.push({
              moduleId: mod.manifest.id,
              iconName: "flag",
              text: lp.status === "after_work" ? "通关" : formatHms(lp.remaining_secs),
              highlight: lp.status === "after_work",
            });
          } else {
            chips.push({
              moduleId: mod.manifest.id,
              iconName: "wallet",
              text: isSide ? `¥${Math.round(lp.earned_today)}` : `¥${lp.earned_today.toFixed(2)}`,
              highlight: lp.status === "working" || lp.status === "break_paid",
            });
          }
        }
        break;
      }

      case "word-cards": {
        const wc = state.module_data["word-cards"] as WordCardsPayload | undefined;
        const capWord = wc?.capsule_word ?? wc?.current;
        if (wc?.show_in_capsule && capWord) {
          chips.push({
            moduleId: mod.manifest.id,
            iconName: "book",
            text: isSide ? capWord.word.slice(0, 6) : capWord.word,
          });
        }
        break;
      }

      case "media-smtc": {
        const m = state.module_data["media-smtc"] as MediaSmtcPayload | undefined;
        const capsuleLyricsOn = m?.capsule_lyrics_enabled !== false;
        const pausedHidden = Boolean(m?.hide_lyrics_when_paused) && m?.playback_status !== "playing";
        if (m && m.has_session && m.title && capsuleLyricsOn && !m.overlay_enabled && !pausedHidden) {
          const isPlaying = m.playback_status === "playing";
          const pos = mediaPosSecs(m);
          const idx = m.lyrics_status === "synced" ? mediaActiveLineIdx(m, pos) : -1;
          const activeLine = idx >= 0 ? m.lines[idx] : null;
          const lyricMain = activeLine?.text?.trim() || "";
          const fallbackTitle = m.artist ? `${m.title} - ${m.artist}` : m.title;
          const maxLines = Math.max(1, Math.min(3, m.overlay_max_lines || 2));
          const capMode: "compact" | "wide" = isSide
            ? "compact"
            : m.capsule_lyrics_mode === "wide" || m.capsule_lyrics_mode === "stacked"
              ? "wide"
              : "compact";
          const useInnerBand = !isSide && maxLines >= 2;
          const dotHtml = `<span class="cap-media-dot${isPlaying ? " is-playing" : ""}"></span>`;

          if (useInnerBand) {
            const rows = buildCapsuleLyricRows(m, maxLines);
            lyricsBandRowCount = rows.length;
            lyricsBandMediaModId = mod.manifest.id;
            lyricsBandFallbackTitle = m.title;
            lyricsBandIsPlaying = isPlaying;
            lyricsBandHtml = rows
              .map(
                (r) =>
                  `<div class="cap-lyric-row is-${r.kind}">${r.kind === "main" ? dotHtml : ""}<span class="cap-lyric-row-text">${escResHtml(r.text)}</span></div>`
              )
              .join("");
          } else if (capMode === "wide") {
            const mainTxt = lyricMain || fallbackTitle;
            chips.push({
              moduleId: mod.manifest.id,
              iconName: null,
              text: "",
              rawHtml: `<span class="cap-media-chip is-wide">${dotHtml}<span class="cap-media-text">${escResHtml(mainTxt)}</span></span>`,
              wide: true,
            });
          } else {
            const mainTxt = isSide
              ? (lyricMain || m.title).slice(0, 6)
              : (lyricMain || fallbackTitle);
            chips.push({
              moduleId: mod.manifest.id,
              iconName: "music",
              text: mainTxt.length > 22 ? `${mainTxt.slice(0, 22)}…` : mainTxt,
              highlight: isPlaying,
            });
          }
        }
        break;
      }

      case "ai-agent-hud": {
        const chipsBeforeAgent = chips.length;
        const hud = state.module_data["ai-agent-hud"] as AiAgentHudPayload | undefined;
        const sessions = hud?.sessions ?? [];
        const aprCount = hud?.pending_approvals?.length ?? 0;
        const waitingSessions = sessions.filter((s) => s.phase === "waiting_approval");
        const activeSessions = sessions.filter(
          (s) => s.phase === "thinking" || s.phase === "searching" || s.phase === "tool_running"
        );
        const nowMs = Date.now();
        const isUnackedTerminal = (s: {
          session_id: string;
          updated_at_ms: number;
          alert_acked_ms?: number | null;
        }) =>
          nowMs - s.updated_at_ms <= AGENT_TERMINAL_REMINDER_MS &&
          s.alert_acked_ms !== s.updated_at_ms &&
          acknowledgedAgentAlerts.get(s.session_id) !== s.updated_at_ms;
        const recentErrorSessions = sessions.filter(
          (s) => s.phase === "error" && isUnackedTerminal(s)
        );
        const recentCompletedSessions = sessions.filter(
          (s) => s.phase === "completed" && isUnackedTerminal(s)
        );

        if (waitingSessions.length > 0) {
          const wSess = waitingSessions[0];
          const shortAgent = agentShortLabel(wSess.agent);
          const kindLabel = isAgentChoiceTool(wSess.active_tool) ? "待选择" : "待确认";
          const extra = waitingSessions.length - 1;
          const text = isSide
            ? extra > 0
              ? `${kindLabel.slice(1)}+${extra}`
              : kindLabel
            : extra > 0
              ? `${shortAgent}·${kindLabel}+${extra}`
              : `${shortAgent}·${kindLabel}`;
          chips.push({
            moduleId: mod.manifest.id,
            iconName: "alert",
            text,
            highlight: true,
            tone: "alert",
          });
        } else if (aprCount > 0) {
          chips.push({
            moduleId: mod.manifest.id,
            iconName: "alert",
            text: isSide ? `确认${aprCount}` : `待确认 ${aprCount}`,
            highlight: true,
            tone: "alert",
          });
        } else if (activeSessions.length > 0) {
          const activeSess = activeSessions[0];
          const shortAgent = agentShortLabel(activeSess.agent);
          const extra = activeSessions.length - 1;
          let text: string;
          if (extra > 0) {
            if (isSide) {
              text = `${shortAgent}+${extra}`;
            } else {
              const stepText = activeSess.active_tool
                ? activeSess.active_tool
                : activeSess.phase === "searching"
                  ? "检索"
                  : "思考";
              text = `${shortAgent}·${stepText.slice(0, 7)} +${extra}`;
            }
          } else {
            const label = activeSess.active_tool
              ? `${shortAgent}·${activeSess.active_tool}`
              : `${shortAgent}·${activeSess.phase === "searching" ? "检索" : "思考"}`;
            text = label.slice(0, isSide ? 8 : 14);
          }
          chips.push({
            moduleId: mod.manifest.id,
            iconName: "terminal",
            text,
            highlight: true,
          });
        } else if (recentErrorSessions.length > 0) {
          const eSess = recentErrorSessions[0];
          const shortAgent = agentShortLabel(eSess.agent);
          chips.push({
            moduleId: mod.manifest.id,
            iconName: "alert",
            text: isSide ? "异常" : `${shortAgent}·异常`,
            highlight: true,
            tone: "alert",
          });
        } else if (recentCompletedSessions.length > 0) {
          const cSess = recentCompletedSessions[0];
          const shortAgent = agentShortLabel(cSess.agent);
          chips.push({
            moduleId: mod.manifest.id,
            iconName: "check",
            text: isSide ? "完成" : `${shortAgent}·已完成`,
            highlight: true,
            tone: "done",
          });
        } else if (sessions.length > 0) {
          chips.push({
            moduleId: mod.manifest.id,
            iconName: "terminal",
            text: isSide ? "待命" : `${agentShortLabel(sessions[0].agent)}·待命`,
          });
        }

        // 状态芯片至少停留 5 秒，并占位固定宽度，避免胶囊反复伸缩
        const cand: AgentChipSpec | null =
          chips.length > chipsBeforeAgent ? { ...(chips.pop() as AgentChipSpec), agent: true } : null;
        const sameChip =
          (cand?.text ?? "") === (agentChipShown?.text ?? "") &&
          (cand?.tone ?? "") === (agentChipShown?.tone ?? "");
        if (!sameChip) {
          const heldFor = nowMs - agentChipShownAt;
          const urgent = cand?.tone === "alert";
          if (agentChipShown && !urgent && heldFor < AGENT_CHIP_MIN_DWELL_MS) {
            if (agentChipRefreshTimer === null) {
              agentChipRefreshTimer = window.setTimeout(() => {
                agentChipRefreshTimer = null;
                updateCapsuleClockAndChips();
              }, AGENT_CHIP_MIN_DWELL_MS - heldFor + 50);
            }
          } else {
            agentChipShown = cand;
            agentChipShownAt = nowMs;
          }
        }
        if (agentChipShown) {
          chips.push(agentChipShown);
        }
        break;
      }

      default:
        break;
    }
  }

  if (chips.length === 0 && lyricsBandRowCount > 0 && lyricsBandMediaModId) {
    chips.push({
      moduleId: lyricsBandMediaModId,
      iconName: "music",
      text: lyricsBandFallbackTitle.length > 20
        ? `${lyricsBandFallbackTitle.slice(0, 20)}…`
        : lyricsBandFallbackTitle,
      highlight: lyricsBandIsPlaying,
    });
  }

  const mascotPos = gen?.mascot_capsule_position ?? "left";
  const showMascot = gen?.show_mascot_in_capsule !== false;
  const mascotCentered = mascotPos === "center" && showMascot;
  const hasChips = chips.length > 0;
  const chipHtmlOf = (c: {
    moduleId: string;
    iconName: IconName | null;
    text: string;
    highlight?: boolean;
    tone?: "alert" | "done";
    rawHtml?: string;
    wide?: boolean;
    placeholder?: boolean;
    agent?: boolean;
  }) => {
    const toneCls = c.tone === "alert" ? " is-alert" : c.tone === "done" ? " is-done" : "";
    const cls = `capsule-chip${c.highlight ? " highlight" : ""}${toneCls}${c.wide ? " is-wide" : ""}${c.placeholder ? " is-placeholder" : ""}${c.agent ? " is-agent" : ""}`;
    const inner = c.rawHtml ?? renderChipHtml(c.iconName, c.text);
    return `<span class="${cls}" data-cap-module-id="${escapeHtml(c.moduleId)}">${inner}</span>`;
  };

  const allChipsHtml = hasChips
    ? chips.map(chipHtmlOf).join("")
    : `<span class="capsule-chip">${escapeHtml(isSide ? "READY" : "HANBAO READY")}</span>`;
  const nextCombinedKey = `${mascotPos}|${showMascot}|${isSide}|${hasChips ? allChipsHtml : "EMPTY"}`;

  if (nextCombinedKey !== lastChipsHtmlKey) {
    lastChipsHtmlKey = nextCombinedKey;
    capChipsPre.innerHTML = "";
    capChips.innerHTML = allChipsHtml;
    const bindAiCapsuleClick = (container: HTMLElement) => {
      container.querySelectorAll<HTMLElement>("[data-cap-ai-acc]").forEach((el) => {
        el.addEventListener("pointerdown", (e) => e.stopPropagation());
        el.addEventListener("click", (e) => {
          e.stopPropagation();
          const id = el.dataset.capAiAcc;
          if (id) {
            void invoke("ai_quota_select_account", { id });
          }
          activePageModuleId = "ai-quota";
          rememberActivePage("ai-quota");
          clearTimers();
          pendingClickKick = true;
          void invoke("expand_island");
        });
      });
    };
    bindAiCapsuleClick(capChips);
  }

  const nextBandKey = `${lyricsBandRowCount}|${lyricsBandHtml}`;
  if (nextBandKey !== lastLyricsBandKey) {
    lastLyricsBandKey = nextBandKey;
    if (lyricsBandRowCount > 0) {
      capLyricsBand.innerHTML = lyricsBandHtml;
      capLyricsBand.dataset.rows = String(lyricsBandRowCount);
      capLyricsBand.hidden = false;
    } else {
      capLyricsBand.innerHTML = "";
      capLyricsBand.dataset.rows = "0";
      capLyricsBand.hidden = true;
    }
  }
  capsule.classList.toggle("has-lyrics-band", lyricsBandRowCount > 0);

  syncHealthBadges();
  syncInputStatusLights();
  rebalanceCenteredMascot(isSide, mascotCentered, hasChips);
  syncMascotState();
  syncDynamicCapsuleSize();
}

function rebalanceCenteredMascot(isSide: boolean, mascotCentered: boolean, hasChips: boolean) {
  if (!mascotCentered || !hasChips) {
    if (capChipsPre.childElementCount > 0) {
      const preNodes = Array.from(capChipsPre.childNodes);
      const postNodes = Array.from(capChips.childNodes);
      capChipsPre.replaceChildren();
      capChips.replaceChildren(...preNodes, ...postNodes);
    }
    if (capDivider) {
      capDivider.style.display = !hasChips && mascotCentered ? "none" : "";
    }
    return;
  }

  const chipEls = [
    ...Array.from(capChipsPre.children),
    ...Array.from(capChips.children),
  ] as HTMLElement[];
  const n = chipEls.length;
  if (n === 0) {
    if (capDivider) capDivider.style.display = "none";
    return;
  }

  const gap = isSide ? 5 : 6;
  const sepPad = isSide ? 4 : 6;
  const dividerSpan = isSide ? 6 : 7;
  const clockSpan = isSide ? capClock.offsetHeight : capClock.offsetWidth;
  const inputLightsSpan =
    !capInputLights.hidden && capInputLights.childElementCount > 0
      ? (isSide ? capInputLights.offsetHeight : capInputLights.offsetWidth)
      : 0;
  const healthSpan =
    capHealthBadges.childElementCount > 0
      ? (isSide ? capHealthBadges.offsetHeight : capHealthBadges.offsetWidth)
      : 0;
  const extraRightCount =
    (inputLightsSpan > 0 ? 1 : 0) + (healthSpan > 0 ? 1 : 0);
  const extraRightSpan =
    inputLightsSpan + healthSpan + (inputLightsSpan > 0 && healthSpan > 0 ? gap : 0);

  const chipSpans = chipEls.map((el) => {
    const raw = isSide ? el.offsetHeight : el.offsetWidth;
    // Strip the `.capsule-chip + .capsule-chip` sibling padding when measuring individual width.
    return el.previousElementSibling ? Math.max(0, raw - sepPad) : raw;
  });

  const groupSpan = (start: number, end: number): number => {
    const count = end - start;
    if (count <= 0) return 0;
    let total = 0;
    for (let i = start; i < end; i++) total += chipSpans[i];
    return total + (count - 1) * (gap + sepPad);
  };

  let bestK = 0;
  let bestDiff = Number.POSITIVE_INFINITY;
  for (let k = 0; k <= n; k++) {
    const leftSpan =
      k > 0 ? clockSpan + dividerSpan + gap + groupSpan(0, k) : clockSpan;
    const postWidth = groupSpan(k, n);
    const rightSpan =
      postWidth + (extraRightCount > 0 ? (k < n ? gap : 0) + extraRightSpan : 0);
    const diff = Math.abs(leftSpan - rightSpan);
    if (diff < bestDiff) {
      bestDiff = diff;
      bestK = k;
    }
  }

  if (capChipsPre.childElementCount !== bestK) {
    capChipsPre.replaceChildren(...chipEls.slice(0, bestK));
    capChips.replaceChildren(...chipEls.slice(bestK));
  }
  if (capDivider) {
    capDivider.style.display = bestK > 0 ? "" : "none";
  }
}

function getModuleData<T>(mod: ModuleStatus): T | null {
  if (!state) return null;
  return (state.module_data[mod.manifest.id] ?? mod.last_data ?? null) as T | null;
}

function compactTitleBar(mod: ModuleStatus, iconName: IconName, label: string, badgeHtml: string): string {
  return `
    <div class="card-title" style="padding-bottom:3px">
      <span class="card-title-left">${icon(iconName, 12)} <span>${escapeHtml(label)}</span></span>
      <div style="display:flex;align-items:center;gap:4px">
        ${badgeHtml}
        <button class="np-btn mini" data-open-detail="${escapeHtml(mod.manifest.id)}" title="切到单页查看详情" style="padding:1.5px 4px">${icon("expand", 10)}</button>
      </div>
    </div>
  `;
}

function bindCompactExpand(card: HTMLElement) {
  card.querySelectorAll<HTMLButtonElement>("[data-open-detail]").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      const id = btn.dataset.openDetail;
      if (!id) return;
      activePageModuleId = id;
      if (state) state.config.general.island_layout = "single";
      renderCards();
      void invoke("set_island_layout", { layout: "single" });
    });
  });
}

/* ================================================================
   1. SYSINFO CARD (Compact Grid + 6-View Daozai-Parity Dashboard)
   ================================================================ */

const SYS_COLOR = {
  cpu: "var(--np-accent)",
  gpu: "#9E8DF0",
  mem: "#D9A441",
  disk: "#E67E9F",
  net: "#5AA8F5",
  kernel: "#E87D5A",
  cache: "#6E9EC9",
  free: "rgba(128,136,148,0.28)",
};

function renderProcIconHtml(proc: ProcMetricDto, tint: string): string {
  if (proc.icon_data_url) {
    return `<img class="proc-ico" src="${proc.icon_data_url}" alt="" />`;
  }
  const ch = (proc.name.trim()[0] || "?").toUpperCase();
  return `<span class="proc-ico-fallback" style="background:${tint}26;color:${tint}">${escapeHtml(ch)}</span>`;
}

function renderProcRows(
  procs: ProcMetricDto[],
  mode: "cpu" | "mem" | "io",
  maxRef: number,
  limit = 10,
  tint = SYS_COLOR.cpu
): string {
  if (!procs || procs.length === 0) {
    return `<div class="muted" style="padding:3px 0">采集进程中…</div>`;
  }
  return procs
    .slice(0, limit)
    .map((p, idx) => {
      const val = mode === "cpu" ? p.cpu_percent : mode === "mem" ? p.memory_mb : p.io_kbps ?? 0;
      const pct = Math.min(100, Math.max(4, (val / Math.max(0.1, maxRef)) * 100));
      const label =
        mode === "cpu"
          ? `${p.cpu_percent.toFixed(1)}%`
          : mode === "mem"
            ? formatMbShort(p.memory_mb)
            : formatKbps(p.io_kbps ?? 0);
      const memAttr = mode === "mem" ? ` data-mem-proc-idx="${idx}"` : "";
      const interactiveCls = mode === "mem" ? " is-interactive" : "";
      return `
        <div class="proc-row${interactiveCls}"${memAttr} title="${escapeHtml(p.name)}">
          <div class="proc-fill" style="width:${pct.toFixed(0)}%;background:${tint}22"></div>
          <span class="proc-left">${renderProcIconHtml(p, tint)}<span class="proc-name">${escapeHtml(p.name)}</span></span>
          <span class="proc-val">${label}</span>
        </div>
      `;
    })
    .join("");
}

function shortGpuName(raw: string): string {
  return raw
    .replaceAll("(R)", "")
    .replaceAll("(TM)", "")
    .replace("NVIDIA ", "")
    .replace("AMD ", "")
    .replace("Intel ", "")
    .trim();
}

function renderSysCoreBars(cores: number[], peaks: number[], maxCols = 16, heightPx = 24): string {
  if (!cores.length) return `<div class="muted" style="font-size:8.5px">--</div>`;
  const group = Math.max(1, Math.ceil(cores.length / maxCols));
  const cols: { val: number; peak: number }[] = [];
  for (let i = 0; i < cores.length; i += group) {
    const slice = cores.slice(i, i + group);
    const pSlice = peaks.slice(i, i + group);
    const avg = slice.reduce((a, b) => a + b, 0) / slice.length;
    const pAvg = pSlice.length ? pSlice.reduce((a, b) => a + b, 0) / pSlice.length : avg;
    cols.push({ val: avg, peak: Math.max(avg, pAvg) });
  }
  return `<div class="sys-cores-grid" style="height:${heightPx}px">${cols
    .map(({ val, peak }) => {
      const h = Math.min(100, Math.max(4, val));
      const ph = Math.min(96, Math.max(6, peak));
      const col = val > 80 ? "var(--np-warn)" : SYS_COLOR.cpu;
      const peakLine =
        peak - val > 4
          ? `<div class="sys-core-peak" style="bottom:${ph.toFixed(0)}%"></div>`
          : "";
      return `<div class="sys-core-slot" title="${val.toFixed(0)}% (峰值 ${peak.toFixed(0)}%)">
        <div class="sys-core-bar" style="height:${h.toFixed(0)}%;background:${col}"></div>
        ${peakLine}
      </div>`;
    })
    .join("")}</div>`;
}

function renderSysinfoCard(card: HTMLElement, mod: ModuleStatus, fullPage: boolean) {
  const data = getModuleData<SysinfoPayload>(mod);
  const cpu = data ? data.cpu_percent : 0;
  const memPct = data ? data.memory_percent : 0;
  const memUsedG = data ? (data.memory_used_mb / 1024).toFixed(1) : "--";
  const memTotalG = data ? (data.memory_total_mb / 1024).toFixed(1) : "--";
  const gpu = data?.gpu_percent ?? null;
  const highCpu = cpu > 80;
  const highMem = memPct > 85;

  if (!fullPage) {
    card.classList.add("compact-card");
    const hasGpu = gpu !== null;
    card.innerHTML = `
      ${compactTitleBar(mod, "cpu", "系统性能", `<span class="np-tag${highCpu ? " is-warn" : " is-live"}">${cpu.toFixed(0)}%</span>`)}
      <div style="display:grid;grid-template-columns:repeat(${hasGpu ? 3 : 2},1fr);gap:6px">
        <div>
          <div class="row-between"><span class="muted">CPU</span><strong class="np-mono" style="font-size:11px">${data ? `${cpu.toFixed(0)}%` : "--"}</strong></div>
          <div class="np-gauge" style="margin-top:3px"><div class="np-gauge-fill${highCpu ? " is-warn" : ""}" style="width:${Math.min(100, Math.max(3, cpu)).toFixed(1)}%"></div></div>
        </div>
        ${
          hasGpu
            ? `<div>
                <div class="row-between"><span class="muted">GPU</span><strong class="np-mono" style="font-size:11px">${gpu.toFixed(0)}%</strong></div>
                <div class="np-gauge" style="margin-top:3px"><div class="np-gauge-fill" style="width:${Math.min(100, Math.max(3, gpu)).toFixed(1)}%;background:${SYS_COLOR.gpu}"></div></div>
              </div>`
            : ""
        }
        <div>
          <div class="row-between"><span class="muted">内存</span><strong class="np-mono" style="font-size:11px">${data ? `${memPct.toFixed(0)}%` : "--"}</strong></div>
          <div class="np-gauge" style="margin-top:3px"><div class="np-gauge-fill${highMem ? " is-warn" : ""}" style="width:${Math.min(100, Math.max(3, memPct)).toFixed(1)}%;background:${highMem ? "var(--np-warn)" : SYS_COLOR.mem}"></div></div>
        </div>
      </div>
    `;
    bindCompactExpand(card);
    return;
  }

  // Preserve scroll position in .proc-scroll across 1-2s telemetry updates on the same tab
  const prevScroll =
    sysRenderedTab === sysSubTab
      ? card.querySelector<HTMLElement>(".proc-scroll")?.scrollTop ?? 0
      : 0;
  sysRenderedTab = sysSubTab;

  const cpuHist = data?.cpu_history ?? [];
  const memHist = data?.mem_history ?? [];
  const gpuHist = data?.gpu_history ?? [];
  const diskReadHist = data?.disk_read_history ?? [];
  const diskWriteHist = data?.disk_write_history ?? [];
  const netRxHist = data?.net_rx_history ?? [];
  const netTxHist = data?.net_tx_history ?? [];
  const cpuPeak = cpuHist.length > 0 ? Math.max(...cpuHist) : cpu;
  const gpuPeak = gpuHist.length > 0 ? Math.max(...gpuHist) : (gpu ?? 0);
  const rx = data?.net_rx_kbps ?? 0;
  const tx = data?.net_tx_kbps ?? 0;
  const dRead = data?.disk_read_kbps ?? 0;
  const dWrite = data?.disk_write_kbps ?? 0;
  const cores = data?.cpu_cores ?? [];
  const coresPeak = data?.cpu_cores_peak ?? [];
  const topCpu = data?.top_cpu_procs ?? [];
  const topMem = data?.top_mem_procs ?? [];
  const topIo = data?.top_io_procs ?? [];

  if (sysSubTab === "overview") {
    const memTotalMb = Math.max(1, data?.memory_total_mb ?? 1);
    const appsMb = data?.mem_apps_mb ?? (data?.memory_used_mb ?? 0);
    const kernelMb = data?.mem_kernel_mb ?? 0;
    const cacheMb = data?.mem_cache_mb ?? 0;
    const appsPct = (appsMb / memTotalMb) * 100;
    const kernelPct = (kernelMb / memTotalMb) * 100;
    const cachePct = (cacheMb / memTotalMb) * 100;

    const integrated =
      data?.gpu_shared_total_mb != null &&
      (data?.gpu_vram_total_mb == null || data.gpu_vram_total_mb < 512);
    const vramUsed = integrated ? data?.gpu_shared_used_mb : data?.gpu_vram_used_mb;
    const vramTotal = integrated ? data?.gpu_shared_total_mb : data?.gpu_vram_total_mb;
    const vramPct =
      vramUsed != null && vramTotal != null && vramTotal > 0
        ? Math.min(100, (vramUsed / vramTotal) * 100)
        : 0;

    const diskCombHist = diskReadHist.map((r, i) => r + (diskWriteHist[i] ?? 0));
    const diskMax = Math.max(1024, ...(diskCombHist.length ? diskCombHist : [1024]));
    const netCombHist = netRxHist.map((r, i) => r + (netTxHist[i] ?? 0));
    const netMax = Math.max(64, ...(netCombHist.length ? netCombHist : [64]));

    const cpuSub =
      data?.cpu_freq_ghz != null ? `${data.cpu_freq_ghz.toFixed(2)} GHz` : `${cores.length || "-"} 核`;
    const gpuSub =
      data?.gpu_temp_c != null
        ? `${data.gpu_temp_c.toFixed(0)}°C`
        : shortGpuName(data?.gpu_name ?? "") || "暂无 GPU";

    const maxOverviewCpu = Math.max(10, topCpu[0]?.cpu_percent ?? 10);
    const maxOverviewMem = Math.max(128, topMem[0]?.memory_mb ?? 128);

    card.innerHTML = `
      <div class="sys-overview-wrap">
        <div class="sys-hw-grid">
          <div class="sys-glass-card" data-sys-jump="cpu" title="点击进入 CPU 详情">
            <div class="sys-hw-main">
              <div style="flex:1;min-width:0;display:flex;flex-direction:column;justify-content:space-between">
                <div class="row-between">
                  <span style="display:inline-flex;align-items:center;gap:3px;font-size:9.5px;font-weight:700"><span class="sys-legend-dot" style="background:${SYS_COLOR.cpu}"></span>CPU</span>
                  <span class="muted np-mono" style="font-size:8px">峰${cpuPeak.toFixed(0)}%</span>
                </div>
                <div style="display:flex;align-items:baseline;gap:4px">
                  <span class="card-metric" style="font-size:15px;line-height:1">${cpu.toFixed(0)}<span style="font-size:9px;opacity:0.7">%</span></span>
                  <span class="muted np-mono" style="font-size:8.5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${escapeHtml(cpuSub)}</span>
                </div>
                ${buildNumberSparkSvg(cpuHist, 100, 90, 12, highCpu ? "var(--np-warn)" : SYS_COLOR.cpu)}
              </div>
              <div class="sys-tank"><div class="sys-tank-fill${highCpu ? " is-warn" : ""}" style="height:${Math.min(100, Math.max(4, cpu)).toFixed(0)}%;background:${highCpu ? "var(--np-warn)" : SYS_COLOR.cpu}"></div></div>
            </div>
            ${renderSysCoreBars(cores, coresPeak, 12, 10)}
          </div>

          <div class="sys-glass-card" data-sys-jump="gpu" title="点击进入显卡详情">
            <div class="sys-hw-main">
              <div style="flex:1;min-width:0;display:flex;flex-direction:column;justify-content:space-between">
                <div class="row-between">
                  <span style="display:inline-flex;align-items:center;gap:3px;font-size:9.5px;font-weight:700"><span class="sys-legend-dot" style="background:${SYS_COLOR.gpu}"></span>显卡</span>
                  <span class="muted np-mono" style="font-size:8px">${gpu !== null ? `峰${gpuPeak.toFixed(0)}%` : "—"}</span>
                </div>
                <div style="display:flex;align-items:baseline;gap:4px">
                  <span class="card-metric" style="font-size:15px;line-height:1">${gpu !== null ? `${gpu.toFixed(0)}<span style="font-size:9px;opacity:0.7">%</span>` : "—"}</span>
                  <span class="muted" style="font-size:8.5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${escapeHtml(gpuSub)}</span>
                </div>
                ${buildNumberSparkSvg(gpuHist, 100, 90, 12, SYS_COLOR.gpu)}
              </div>
              <div class="sys-tank"><div class="sys-tank-fill" style="height:${Math.min(100, Math.max(4, gpu ?? 0)).toFixed(0)}%;background:${SYS_COLOR.gpu}"></div></div>
            </div>
            <div class="sys-seg-bar" style="height:6px" title="${integrated ? "共享显存" : "专用显存"}">
              <div class="sys-seg-slice" style="width:${vramPct.toFixed(1)}%;background:${SYS_COLOR.gpu}"></div>
            </div>
          </div>

          <div class="sys-glass-card" data-sys-jump="mem" title="点击进入内存详情">
            <div class="sys-hw-main">
              <div style="flex:1;min-width:0;display:flex;flex-direction:column;justify-content:space-between">
                <div class="row-between">
                  <span style="display:inline-flex;align-items:center;gap:3px;font-size:9.5px;font-weight:700"><span class="sys-legend-dot" style="background:${SYS_COLOR.mem}"></span>内存</span>
                  <span class="muted np-mono" style="font-size:8px">${memUsedG}/${memTotalG}G</span>
                </div>
                <div style="display:flex;align-items:baseline;gap:4px">
                  <span class="card-metric" style="font-size:15px;line-height:1">${memPct.toFixed(0)}<span style="font-size:9px;opacity:0.7">%</span></span>
                  <span class="muted np-mono" style="font-size:8.5px">余${formatMbShort(Math.max(0, (data?.memory_total_mb ?? 0) - (data?.memory_used_mb ?? 0)))}</span>
                </div>
                ${buildNumberSparkSvg(memHist, 100, 90, 12, highMem ? "var(--np-warn)" : SYS_COLOR.mem)}
              </div>
              <div class="sys-tank"><div class="sys-tank-fill${highMem ? " is-warn" : ""}" style="height:${Math.min(100, Math.max(4, memPct)).toFixed(0)}%;background:${highMem ? "var(--np-warn)" : SYS_COLOR.mem}"></div></div>
            </div>
            <div class="sys-seg-bar" style="height:6px" title="程序 / 内核 / 缓存">
              <div class="sys-seg-slice" style="width:${appsPct.toFixed(1)}%;background:${SYS_COLOR.mem}"></div>
              <div class="sys-seg-slice" style="width:${kernelPct.toFixed(1)}%;background:${SYS_COLOR.kernel}"></div>
              <div class="sys-seg-slice" style="width:${cachePct.toFixed(1)}%;background:${SYS_COLOR.cache}"></div>
            </div>
          </div>
        </div>

        <div class="sys-io-grid">
          <div class="sys-io-card" data-sys-jump="disk" title="点击进入磁盘详情">
            <div class="sys-io-bg">${buildNumberSparkSvg(diskCombHist, diskMax, 180, 16, SYS_COLOR.disk)}</div>
            <div class="row-between" style="position:relative;z-index:1">
              <span style="display:inline-flex;align-items:center;gap:3px;font-size:9.5px;font-weight:700"><span class="sys-legend-dot" style="background:${SYS_COLOR.disk}"></span>磁盘</span>
              <span class="muted np-mono" style="font-size:8.5px">${data?.disk_active_percent != null ? `活动 ${data.disk_active_percent.toFixed(0)}%` : "I/O"}</span>
            </div>
            <div class="row-between np-mono" style="position:relative;z-index:1;font-size:9.5px;font-weight:700">
              <span><span style="color:${SYS_COLOR.disk}">读</span> ${formatKbps(dRead)}</span>
              <span><span style="color:${SYS_COLOR.disk};opacity:0.78">写</span> ${formatKbps(dWrite)}</span>
            </div>
          </div>

          <div class="sys-io-card" data-sys-jump="net" title="点击进入网络详情">
            <div class="sys-io-bg">${buildNumberSparkSvg(netCombHist, netMax, 180, 16, SYS_COLOR.net)}</div>
            <div class="row-between" style="position:relative;z-index:1">
              <span style="display:inline-flex;align-items:center;gap:3px;font-size:9.5px;font-weight:700"><span class="sys-legend-dot" style="background:${SYS_COLOR.net}"></span>网络</span>
              <span class="muted np-mono" style="font-size:8.5px">${data?.net_link_speed_bps ? formatLinkBps(data.net_link_speed_bps) : "网卡"}</span>
            </div>
            <div class="row-between np-mono" style="position:relative;z-index:1;font-size:9.5px;font-weight:700">
              <span><span style="color:${SYS_COLOR.net}">↓</span> ${formatKbps(rx)}</span>
              <span><span style="color:${SYS_COLOR.net};opacity:0.78">↑</span> ${formatKbps(tx)}</span>
            </div>
          </div>
        </div>

        <div class="sys-app-table">
          <div class="sys-app-col">
            <div class="sys-sec-head"><span style="display:inline-flex;align-items:center;gap:3px;font-weight:700"><span class="sys-legend-dot" style="background:${SYS_COLOR.cpu}"></span>CPU 最高</span><span class="muted" style="cursor:pointer" data-sys-jump="cpu">详情 ›</span></div>
            <div class="proc-list">${renderProcRows(topCpu, "cpu", maxOverviewCpu, 5, SYS_COLOR.cpu)}</div>
          </div>
          <div class="sys-app-col">
            <div class="sys-sec-head"><span style="display:inline-flex;align-items:center;gap:3px;font-weight:700"><span class="sys-legend-dot" style="background:${SYS_COLOR.mem}"></span>内存最多</span><span class="muted" style="cursor:pointer" data-sys-jump="mem">详情 ›</span></div>
            <div class="proc-list">${renderProcRows(topMem, "mem", maxOverviewMem, 5, SYS_COLOR.mem)}</div>
          </div>
        </div>
      </div>
    `;
  } else {
    // 5-Tab Detail Strip + Back Button
    const diskMaxTab = Math.max(1024, ...diskReadHist.map((r, i) => r + (diskWriteHist[i] ?? 0)));
    const netMaxTab = Math.max(64, ...netRxHist);
    const tabs: {
      id: "cpu" | "gpu" | "mem" | "disk" | "net";
      label: string;
      val: string;
      col: string;
      hist: number[];
      max: number;
    }[] = [
      { id: "cpu", label: "CPU", val: `${cpu.toFixed(0)}%`, col: SYS_COLOR.cpu, hist: cpuHist, max: 100 },
      {
        id: "gpu",
        label: "显卡",
        val: gpu !== null ? `${gpu.toFixed(0)}%` : "—",
        col: SYS_COLOR.gpu,
        hist: gpuHist,
        max: 100,
      },
      { id: "mem", label: "内存", val: `${memPct.toFixed(0)}%`, col: SYS_COLOR.mem, hist: memHist, max: 100 },
      {
        id: "disk",
        label: "磁盘",
        val: formatKbpsCompact(dRead + dWrite),
        col: SYS_COLOR.disk,
        hist: diskReadHist.map((r, i) => r + (diskWriteHist[i] ?? 0)),
        max: diskMaxTab,
      },
      {
        id: "net",
        label: "网络",
        val: formatKbpsCompact(rx),
        col: SYS_COLOR.net,
        hist: netRxHist,
        max: netMaxTab,
      },
    ];

    const tabStripHtml = `
      <div class="sys-tab-strip">
        <button class="sys-back-btn" data-sys-tab="overview" title="返回系统总览">${icon("chevronLeft", 13)}</button>
        <div class="sys-mini-tabs">
          ${tabs
            .map(
              (t) => `<button class="sys-mini-tab${sysSubTab === t.id ? " is-active" : ""}" data-sys-tab="${t.id}" style="--tab-col:${t.col}">
                <div class="sys-mini-tab-top">
                  <span style="display:inline-flex;align-items:center;gap:2px"><span class="sys-legend-dot" style="background:${t.col}"></span>${t.label}</span>
                  <span class="sys-mini-tab-val">${t.val}</span>
                </div>
                <div class="sys-mini-tab-spark">${buildNumberSparkSvg(t.hist, t.max, 68, 9, t.col)}</div>
              </button>`
            )
            .join("")}
        </div>
      </div>
    `;

    let detailHtml = "";
    if (sysSubTab === "cpu") {
      const kernelPct = data?.cpu_kernel_percent;
      const userPct = kernelPct != null ? Math.max(0, cpu - kernelPct) : null;
      const busiest = cores.length ? Math.max(...cores) : cpu;
      const maxCpu = Math.max(10, topCpu[0]?.cpu_percent ?? 10);
      detailHtml = `
        <div class="sys-detail-body">
          <div class="sys-left-hero">
            <div class="bat-ring-wrap" style="width:62px;height:62px">
              ${buildRingSvg(cpu, 62, 6, highCpu ? "var(--np-warn)" : SYS_COLOR.cpu, true)}
              <div class="bat-ring-center">
                <strong class="np-mono" style="font-size:13.5px">${cpu.toFixed(0)}%</strong>
                <span class="muted" style="font-size:8px">CPU</span>
              </div>
            </div>
            <div class="sys-hero-rows">
              <div class="sys-hero-row"><span class="muted">频率</span><strong class="np-mono">${data?.cpu_freq_ghz != null ? `${data.cpu_freq_ghz.toFixed(2)} GHz` : "—"}</strong></div>
              <div class="sys-hero-row"><span class="muted">用户态</span><strong class="np-mono">${userPct != null ? `${userPct.toFixed(1)}%` : "—"}</strong></div>
              <div class="sys-hero-row"><span class="muted">内核态</span><strong class="np-mono">${kernelPct != null ? `${kernelPct.toFixed(1)}%` : "—"}</strong></div>
              <div class="sys-hero-row"><span class="muted">1分峰值</span><strong class="np-mono">${cpuPeak.toFixed(0)}%</strong></div>
            </div>
          </div>
          <div class="sys-right-col">
            <div class="sys-sec-head"><span class="muted" style="font-weight:700">最近 60 秒负载</span><span class="muted np-mono">峰值 ${cpuPeak.toFixed(0)}%</span></div>
            <div class="np-well" style="padding:3px 5px;border-radius:3px">${buildTrendSvg(cpuHist, 100, 240, 26, highCpu ? "var(--np-warn)" : SYS_COLOR.cpu)}</div>
            <div class="sys-sec-head"><span class="muted" style="font-weight:700">逻辑核心 · ${cores.length || 1}</span><span class="muted np-mono">最忙 ${busiest.toFixed(0)}%</span></div>
            ${renderSysCoreBars(cores, coresPeak, 24, 20)}
            <div class="sys-sec-head"><span class="muted" style="font-weight:700">CPU 占用 Top 10</span><span class="muted np-mono">${topCpu.length} 项</span></div>
            <div class="proc-scroll">${renderProcRows(topCpu, "cpu", maxCpu, 10, SYS_COLOR.cpu)}</div>
          </div>
        </div>
      `;
    } else if (sysSubTab === "gpu") {
      const engines = data?.gpu_engines ?? [];
      const vramUsed = data?.gpu_vram_used_mb;
      const vramTotal = data?.gpu_vram_total_mb;
      const sharedUsed = data?.gpu_shared_used_mb;
      const sharedTotal = data?.gpu_shared_total_mb;
      const vramPct =
        vramUsed != null && vramTotal != null && vramTotal > 0 ? (vramUsed / vramTotal) * 100 : 0;
      const sharedPct =
        sharedUsed != null && sharedTotal != null && sharedTotal > 0
          ? (sharedUsed / sharedTotal) * 100
          : 0;
      detailHtml = `
        <div class="sys-detail-body">
          <div class="sys-left-hero">
            <div class="bat-ring-wrap" style="width:62px;height:62px">
              ${buildRingSvg(gpu ?? 0, 62, 6, SYS_COLOR.gpu, true)}
              <div class="bat-ring-center">
                <strong class="np-mono" style="font-size:13.5px">${gpu !== null ? `${gpu.toFixed(0)}%` : "—"}</strong>
                <span class="muted" style="font-size:8px">GPU</span>
              </div>
            </div>
            <div class="sys-hero-rows">
              <div class="sys-hero-row"><span class="muted">温度</span><strong class="np-mono">${data?.gpu_temp_c != null ? `${data.gpu_temp_c.toFixed(0)}°C` : "—"}</strong></div>
              <div class="sys-hero-row"><span class="muted">专用显存</span><strong class="np-mono">${vramUsed != null ? formatMbShort(vramUsed) : "—"}</strong></div>
              <div class="sys-hero-row"><span class="muted">共享显存</span><strong class="np-mono">${sharedUsed != null ? formatMbShort(sharedUsed) : "—"}</strong></div>
              <div class="sys-hero-row"><span class="muted">1分峰值</span><strong class="np-mono">${gpu !== null ? `${gpuPeak.toFixed(0)}%` : "—"}</strong></div>
            </div>
          </div>
          <div class="sys-right-col">
            <div class="sys-sec-head"><span class="muted" style="font-weight:700">最近 60 秒占用</span><span class="muted np-mono">${escapeHtml(shortGpuName(data?.gpu_name ?? "") || "未知显卡")}</span></div>
            <div class="np-well" style="padding:3px 5px;border-radius:3px">${buildTrendSvg(gpuHist, 100, 240, 26, SYS_COLOR.gpu)}</div>
            <div class="sys-sec-head"><span class="muted" style="font-weight:700">显卡引擎</span><span class="muted np-mono">${engines.length} 项</span></div>
            <div class="proc-scroll" style="gap:3px">
              ${
                engines.length === 0
                  ? `<div class="muted" style="padding:2px 0">驱动未上报引擎细分</div>`
                  : engines
                      .slice(0, 4)
                      .map(
                        (e) => `<div style="display:grid;grid-template-columns:54px 1fr 34px;align-items:center;gap:5px;font-size:9px">
                          <span class="muted" style="white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${escapeHtml(e.name)}</span>
                          <div class="sys-seg-bar" style="height:7px"><div class="sys-seg-slice" style="width:${Math.min(100, e.percent).toFixed(1)}%;background:${SYS_COLOR.gpu}"></div></div>
                          <strong class="np-mono" style="text-align:right">${e.percent.toFixed(0)}%</strong>
                        </div>`
                      )
                      .join("")
              }
            </div>
            <div style="display:flex;flex-direction:column;gap:2.5px;flex-shrink:0">
              <div style="display:grid;grid-template-columns:54px 1fr 66px;align-items:center;gap:5px;font-size:8.5px">
                <span class="muted">专用显存</span>
                <div class="sys-seg-bar" style="height:6px"><div class="sys-seg-slice" style="width:${vramPct.toFixed(1)}%;background:${SYS_COLOR.gpu}"></div></div>
                <span class="np-mono" style="text-align:right">${vramUsed != null && vramTotal != null ? `${formatMbShort(vramUsed)}/${formatMbShort(vramTotal)}` : "—"}</span>
              </div>
              <div style="display:grid;grid-template-columns:54px 1fr 66px;align-items:center;gap:5px;font-size:8.5px">
                <span class="muted">共享显存</span>
                <div class="sys-seg-bar" style="height:6px"><div class="sys-seg-slice" style="width:${sharedPct.toFixed(1)}%;background:${SYS_COLOR.gpu};opacity:0.72"></div></div>
                <span class="np-mono" style="text-align:right">${sharedUsed != null && sharedTotal != null ? `${formatMbShort(sharedUsed)}/${formatMbShort(sharedTotal)}` : "—"}</span>
              </div>
            </div>
          </div>
        </div>
      `;
    } else if (sysSubTab === "mem") {
      const totalMb = Math.max(1, data?.memory_total_mb ?? 1);
      const usedMb = data?.memory_used_mb ?? 0;
      const appsMb = data?.mem_apps_mb ?? usedMb;
      const kernelMb = data?.mem_kernel_mb ?? 0;
      const cacheMb = data?.mem_cache_mb ?? 0;
      const freeMb = data?.mem_free_mb ?? Math.max(0, totalMb - usedMb);
      const availMb = Math.max(0, totalMb - usedMb);
      const appsPct = (appsMb / totalMb) * 100;
      const kernelPct = (kernelMb / totalMb) * 100;
      const cachePct = (cacheMb / totalMb) * 100;
      const freePct = Math.max(0, 100 - appsPct - kernelPct - cachePct);
      const maxMem = Math.max(128, topMem[0]?.memory_mb ?? 128);

      detailHtml = `
        <div class="sys-detail-body">
          <div class="sys-left-hero">
            <div class="bat-ring-wrap" style="width:62px;height:62px">
              ${buildRingSvg(memPct, 62, 6, highMem ? "var(--np-warn)" : SYS_COLOR.mem, true)}
              <div class="bat-ring-center">
                <strong class="np-mono" style="font-size:13.5px">${memPct.toFixed(0)}%</strong>
                <span class="muted" style="font-size:8px">已用</span>
              </div>
            </div>
            <div class="sys-hero-rows">
              <div class="sys-hero-row"><span class="muted">已用</span><strong class="np-mono">${memUsedG}G</strong></div>
              <div class="sys-hero-row"><span class="muted">可用</span><strong class="np-mono">${formatMbShort(availMb)}</strong></div>
              <div class="sys-hero-row"><span class="muted">缓存</span><strong class="np-mono">${formatMbShort(cacheMb)}</strong></div>
              <div class="sys-hero-row"><span class="muted">总量</span><strong class="np-mono">${memTotalG}G</strong></div>
            </div>
          </div>
          <div class="sys-right-col">
            <div class="sys-sec-head"><span class="muted" style="font-weight:700">内存构成</span><span id="mem-hover-note" class="muted np-mono">可用 ${formatMbShort(availMb)}</span></div>
            <div id="mem-seg-bar" class="sys-seg-bar" style="height:11px">
              <div class="sys-seg-slice" style="width:${appsPct.toFixed(2)}%;background:${SYS_COLOR.mem}" title="程序 ${formatMbShort(appsMb)}"></div>
              <div class="sys-seg-slice" style="width:${kernelPct.toFixed(2)}%;background:${SYS_COLOR.kernel}" title="内核 ${formatMbShort(kernelMb)}"></div>
              <div class="sys-seg-slice" style="width:${cachePct.toFixed(2)}%;background:${SYS_COLOR.cache}" title="缓存 ${formatMbShort(cacheMb)}"></div>
              <div class="sys-seg-slice" style="width:${freePct.toFixed(2)}%;background:${SYS_COLOR.free}" title="空闲 ${formatMbShort(freeMb)}"></div>
              <div id="mem-proc-highlight" class="sys-seg-highlight"></div>
            </div>
            <div class="sys-legend-row">
              <span class="sys-legend-item"><span class="sys-legend-dot" style="background:${SYS_COLOR.mem}"></span><span class="muted">程序</span><strong class="np-mono">${formatMbShort(appsMb)}</strong></span>
              <span class="sys-legend-item"><span class="sys-legend-dot" style="background:${SYS_COLOR.kernel}"></span><span class="muted">内核</span><strong class="np-mono">${formatMbShort(kernelMb)}</strong></span>
              <span class="sys-legend-item"><span class="sys-legend-dot" style="background:${SYS_COLOR.cache}"></span><span class="muted">缓存</span><strong class="np-mono">${formatMbShort(cacheMb)}</strong></span>
              <span class="sys-legend-item"><span class="sys-legend-dot" style="background:var(--np-ink-muted)"></span><span class="muted">空闲</span><strong class="np-mono">${formatMbShort(freeMb)}</strong></span>
            </div>
            <div class="np-well" style="padding:2px 5px;border-radius:3px">${buildTrendSvg(memHist, 100, 240, 18, highMem ? "var(--np-warn)" : SYS_COLOR.mem)}</div>
            <div class="sys-sec-head"><span class="muted" style="font-weight:700">内存占用 Top 10</span><span class="muted np-mono">${topMem.length} 项</span></div>
            <div class="proc-scroll">${renderProcRows(topMem, "mem", maxMem, 10, SYS_COLOR.mem)}</div>
          </div>
        </div>
      `;
    } else if (sysSubTab === "disk") {
      const activePct = data?.disk_active_percent;
      const diskScale = Math.max(
        1024,
        ...diskReadHist.map((v) => v * 1.15),
        ...diskWriteHist.map((v) => v * 1.15)
      );
      const diskPeak = Math.max(
        dRead + dWrite,
        ...diskReadHist.map((r, i) => r + (diskWriteHist[i] ?? 0))
      );
      const vols = data?.disk_volumes ?? [];
      const maxIo = Math.max(64, topIo[0]?.io_kbps ?? 64);
      detailHtml = `
        <div class="sys-detail-body">
          <div class="sys-left-hero">
            <div class="bat-ring-wrap" style="width:62px;height:62px">
              ${buildRingSvg(activePct ?? 0, 62, 6, SYS_COLOR.disk, true)}
              <div class="bat-ring-center">
                <strong class="np-mono" style="font-size:13.5px">${activePct != null ? `${activePct.toFixed(0)}%` : "—"}</strong>
                <span class="muted" style="font-size:8px">活动</span>
              </div>
            </div>
            <div class="sys-hero-rows">
              <div class="sys-hero-row"><span class="muted">读取</span><strong class="np-mono">${formatKbps(dRead)}</strong></div>
              <div class="sys-hero-row"><span class="muted">写入</span><strong class="np-mono">${formatKbps(dWrite)}</strong></div>
              <div class="sys-hero-row"><span class="muted">合计</span><strong class="np-mono">${formatKbps(dRead + dWrite)}</strong></div>
              <div class="sys-hero-row"><span class="muted">1分峰值</span><strong class="np-mono">${formatKbps(diskPeak)}</strong></div>
            </div>
          </div>
          <div class="sys-right-col">
            <div class="sys-sec-head"><span class="muted" style="font-weight:700">读取 ↑   写入 ↓</span><span class="muted np-mono">刻度 ${formatKbps(diskScale)}</span></div>
            <div class="np-well" style="padding:3px 5px;border-radius:3px">${buildMirrorSvg(diskReadHist, diskWriteHist, diskScale, 240, 32, SYS_COLOR.disk, "rgba(230,126,159,0.68)")}</div>
            <div class="sys-sec-head"><span class="muted" style="font-weight:700">本地分区</span><span class="muted np-mono">${vols.length} 个</span></div>
            <div style="display:flex;flex-direction:column;gap:2.5px;flex-shrink:0">
              ${
                vols.length === 0
                  ? `<div class="muted">暂无分区信息</div>`
                  : vols
                      .slice(0, 3)
                      .map((v) => {
                        const pct = v.total_gb > 0 ? Math.min(100, (v.used_gb / v.total_gb) * 100) : 0;
                        const col = pct >= 90 ? "var(--np-warn)" : SYS_COLOR.disk;
                        return `<div style="display:grid;grid-template-columns:18px 1fr 78px;align-items:center;gap:5px;font-size:8.5px">
                          <strong class="np-mono">${escapeHtml(v.letter)}:</strong>
                          <div class="sys-seg-bar" style="height:6px"><div class="sys-seg-slice" style="width:${pct.toFixed(1)}%;background:${col}"></div></div>
                          <span class="np-mono" style="text-align:right">${v.used_gb.toFixed(0)}/${v.total_gb.toFixed(0)}G</span>
                        </div>`;
                      })
                      .join("")
              }
            </div>
            <div class="sys-sec-head"><span class="muted" style="font-weight:700">读写最多的程序</span><span class="muted np-mono">${topIo.length} 项</span></div>
            <div class="proc-scroll">${renderProcRows(topIo, "io", maxIo, 5, SYS_COLOR.disk)}</div>
          </div>
        </div>
      `;
    } else {
      // Network detail
      const linkBps = data?.net_link_speed_bps ?? null;
      const busyPct =
        linkBps && linkBps > 0
          ? Math.min(100, (Math.max(rx, tx) * 1024 * 8 * 100) / linkBps)
          : null;
      const txBps = Math.max(1000, tx * 1024);
      const logDial = Math.min(100, Math.max(0, (Math.log10(txBps / 1000) / 6) * 100));
      const txFormatted = formatKbps(tx).split(" ");
      const netScale = Math.max(64, ...netRxHist.map((v) => v * 1.15), ...netTxHist.map((v) => v * 1.15));
      const txPeak = Math.max(tx, ...netTxHist);
      const rxBytes = data?.net_total_rx_bytes;
      const txBytes = data?.net_total_tx_bytes;
      const totBytes =
        rxBytes != null && txBytes != null ? rxBytes + txBytes : null;

      detailHtml = `
        <div class="sys-detail-body">
          <div class="sys-left-hero">
            <div class="bat-ring-wrap" style="width:62px;height:62px">
              ${buildRingSvg(logDial, 62, 6, SYS_COLOR.net, true)}
              <div class="bat-ring-center">
                <strong class="np-mono" style="font-size:12px">${txFormatted[0]}</strong>
                <span class="muted" style="font-size:7.5px">${txFormatted[1] ?? ""} 上传</span>
              </div>
            </div>
            <div class="sys-hero-rows">
              <div class="sys-hero-row"><span class="muted">下载</span><strong class="np-mono">${formatKbps(rx)}</strong></div>
              <div class="sys-hero-row"><span class="muted">链路</span><strong class="np-mono">${linkBps ? formatLinkBps(linkBps) : "—"}</strong></div>
              <div class="sys-hero-row"><span class="muted">链路占用</span><strong class="np-mono">${busyPct != null ? `${busyPct.toFixed(0)}%` : "—"}</strong></div>
              <div class="sys-hero-row"><span class="muted">上传峰值</span><strong class="np-mono">${formatKbps(txPeak)}</strong></div>
            </div>
          </div>
          <div class="sys-right-col">
            <div class="sys-sec-head"><span class="muted" style="font-weight:700">上传 ↑   下载 ↓</span><span class="muted np-mono">刻度 ${formatKbps(netScale)}</span></div>
            <div class="np-well" style="padding:4px 6px;border-radius:3px;flex:1;display:flex;align-items:center">${buildMirrorSvg(netTxHist, netRxHist, netScale, 240, 56, "rgba(90,168,245,0.72)", SYS_COLOR.net)}</div>
            <div class="sys-sec-head"><span class="muted" style="font-weight:700">网卡启用以来累计流量</span></div>
            <div style="display:flex;flex-direction:column;gap:3px;flex-shrink:0">
              <div class="proc-row"><span class="proc-left"><span class="sys-legend-dot" style="background:rgba(90,168,245,0.75)"></span><span>已发送</span></span><span class="proc-val">${txBytes != null ? formatBytes(txBytes) : "—"}</span></div>
              <div class="proc-row"><span class="proc-left"><span class="sys-legend-dot" style="background:${SYS_COLOR.net}"></span><span>已接收</span></span><span class="proc-val">${rxBytes != null ? formatBytes(rxBytes) : "—"}</span></div>
              <div class="proc-row"><span class="proc-left"><span class="sys-legend-dot" style="background:var(--np-ink-muted)"></span><span>合计</span></span><span class="proc-val">${totBytes != null ? formatBytes(totBytes) : "—"}</span></div>
            </div>
          </div>
        </div>
      `;
    }

    card.innerHTML = `${tabStripHtml}${detailHtml}`;
  }

  // Restore scroll position in .proc-scroll if staying on same tab
  if (prevScroll > 0) {
    const scrollEl = card.querySelector<HTMLElement>(".proc-scroll");
    if (scrollEl) scrollEl.scrollTop = prevScroll;
  }

  card.querySelectorAll<HTMLButtonElement>("[data-sys-tab]").forEach((b) => {
    b.addEventListener("click", () => {
      const next = b.dataset.sysTab as "overview" | "cpu" | "gpu" | "mem" | "disk" | "net";
      if (next) {
        sysSubTab = next;
        renderSysinfoCard(card, mod, true);
        syncOpenPanelSize();
      }
    });
  });

  card.querySelectorAll<HTMLElement>("[data-sys-jump]").forEach((el) => {
    el.addEventListener("click", () => {
      const next = el.dataset.sysJump as "cpu" | "gpu" | "mem" | "disk" | "net";
      if (next) {
        sysSubTab = next;
        renderSysinfoCard(card, mod, true);
        syncOpenPanelSize();
      }
    });
  });

  // Memory process hover -> highlight corresponding slice inside Apps segment
  if (sysSubTab === "mem" && data) {
    const totalMb = Math.max(1, data.memory_total_mb);
    const appsLimitPct = ((data.mem_apps_mb ?? data.memory_used_mb) / totalMb) * 100;
    const availMb = Math.max(0, data.memory_total_mb - data.memory_used_mb);
    const hl = card.querySelector<HTMLElement>("#mem-proc-highlight");
    const note = card.querySelector<HTMLElement>("#mem-hover-note");
    if (hl && note) {
      card.querySelectorAll<HTMLElement>("[data-mem-proc-idx]").forEach((row) => {
        row.addEventListener("mouseenter", () => {
          const idx = Number(row.dataset.memProcIdx);
          const proc = topMem[idx];
          if (!proc) return;
          const beforeMb = topMem.slice(0, idx).reduce((acc, p) => acc + p.memory_mb, 0);
          const leftPct = Math.min(appsLimitPct, (beforeMb / totalMb) * 100);
          const widthPct = Math.max(
            0.8,
            Math.min(appsLimitPct - leftPct, (proc.memory_mb / totalMb) * 100)
          );
          hl.style.left = `${leftPct.toFixed(2)}%`;
          hl.style.width = `${widthPct.toFixed(2)}%`;
          hl.style.opacity = "1";
          note.textContent = `${proc.name} ${formatMbShort(proc.memory_mb)}`;
        });
        row.addEventListener("mouseleave", () => {
          hl.style.opacity = "0";
          note.textContent = `可用 ${formatMbShort(availMb)}`;
        });
      });
    }
  }
}

/* ================================================================
   2. WIRELESS BATTERY CARD (Compact Grid + Rings Overview & Detail)
   ================================================================ */

function renderBatteryCard(card: HTMLElement, mod: ModuleStatus, fullPage: boolean) {
  const data = getModuleData<WirelessBatteryPayload>(mod);
  const devices = data?.devices ?? [];

  if (!fullPage) {
    card.classList.add("compact-card");
    const rows =
      devices.length === 0
        ? `<div class="muted">暂无无线电量设备</div>`
        : `<div class="dev-list">${devices
            .slice(0, 2)
            .map((d) => {
              const col = deviceBatteryColor(d);
              return `<div class="dev-row">
                <span style="display:inline-flex;align-items:center;gap:5px;min-width:0">${icon(deviceIconName(d.kind), 11)}<span class="dev-name">${escapeHtml(d.name)}</span></span>
                <span class="np-mono" style="font-size:10.5px;font-weight:700;color:${col}">${d.charging ? "⚡" : ""}${d.percent}%</span>
              </div>`;
            })
            .join("")}${devices.length > 2 ? `<div class="muted" style="text-align:right">还有 +${devices.length - 2} 台设备</div>` : ""}</div>`;
    card.innerHTML = `
      ${compactTitleBar(mod, "battery", "无线设备", `<span class="np-tag">${devices.length} 台</span>`)}
      ${rows}
    `;
    bindCompactExpand(card);
    return;
  }

  if (devices.length === 0) {
    card.innerHTML = `
      <div class="card-title">
        <span class="card-title-left">${icon("battery", 13)} <span>无线设备电量</span> <span class="card-code">PWR-02</span></span>
        <div style="display:flex;align-items:center;gap:4px">
          <button id="bat-refresh" class="np-btn mini" title="立即扫描">${icon("refresh", 11)}</button>
          <button id="bat-open-cfg" class="np-btn mini" title="常驻设置">${icon("settings", 11)}</button>
        </div>
      </div>
      <div class="muted np-well" style="flex:1;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:4px;border-radius:4px">
        ${icon("battery", 22)}
        <span>暂未发现蓝牙 / BLE / 无线电量设备</span>
        <span style="font-size:9.5px">支持蓝牙、罗技 HID++、雷蛇、Xbox/PS 手柄等设备</span>
      </div>
    `;
    card.querySelector("#bat-refresh")?.addEventListener("click", () => {
      void invoke("wireless_battery_refresh").catch(() => {});
    });
    card.querySelector("#bat-open-cfg")?.addEventListener("click", () => {
      void invoke("open_onboarding", { section: "wireless-battery" }).catch(() => {});
    });
    return;
  }

  const selected: WirelessBatteryDevice | null =
    devices.length === 1
      ? devices[0]
      : batterySelectedId
        ? devices.find((d) => d.id === batterySelectedId) ?? null
        : null;

  const pinnedIds = getPinnedBatteryIds();

  if (selected) {
    const col = deviceBatteryColor(selected);
    const est =
      selected.estimated_minutes_left != null
        ? `约可用 ${formatDurationShort(selected.estimated_minutes_left)}`
        : selected.charging
          ? "正在充电中"
          : "正在统计放电曲线";

    card.innerHTML = `
      <div class="card-title">
        <span class="card-title-left">
          ${devices.length > 1 ? `<button id="bat-back" class="np-btn mini" style="padding:1.5px 6px">‹ 全部设备</button>` : icon("battery", 13)}
          <span>${devices.length > 1 ? "" : "设备电量详情"}</span>
        </span>
        <div style="display:flex;align-items:center;gap:4px">
          <button id="bat-open-cfg" class="np-btn mini" title="常驻样式与位置设置">${icon("settings", 11)}</button>
        </div>
      </div>
      <div class="bat-detail-split">
        <div style="display:flex;flex-direction:column;align-items:center;gap:5px">
          <div class="bat-ring-wrap" style="width:82px;height:82px">
            ${buildRingSvg(selected.percent, 82, 7.5, col)}
            <div class="bat-ring-center">
              ${icon(deviceIconName(selected.kind), 18)}
              <strong class="np-mono" style="font-size:15px;margin-top:2px;color:${col}">${selected.percent}%</strong>
            </div>
          </div>
        </div>
        <div style="display:flex;flex-direction:column;gap:6px;min-width:0">
          <div>
            <div style="font-size:13px;font-weight:700;color:var(--np-ink-strong);white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${escapeHtml(selected.name)}</div>
            <div class="muted">${escapeHtml(selected.source)} · ${selected.charging ? "⚡ 充电中 · " : ""}${est}</div>
          </div>
          <div class="np-well" style="padding:6px 8px;border-radius:4px">
            <div class="row-between muted" style="margin-bottom:3px"><span>近期电量曲线</span><span>${selected.history?.length ?? 0} 个采样点</span></div>
            ${
              selected.history && selected.history.length >= 2
                ? buildSparklineSvg(selected.history, 260, 34)
                : `<div class="muted" style="padding:6px 0">持续连接后将绘制放电曲线</div>`
            }
          </div>
        </div>
      </div>
    `;
    card.querySelector("#bat-back")?.addEventListener("click", () => {
      batterySelectedId = null;
      renderBatteryCard(card, mod, true);
    });
    card.querySelector("#bat-open-cfg")?.addEventListener("click", () => {
      void invoke("open_onboarding", { section: "wireless-battery" }).catch(() => {});
    });
    return;
  }

  // Multi-device rings grid (4 per page)
  const pageSize = 4;
  const totalPages = Math.max(1, Math.ceil(devices.length / pageSize));
  if (batteryPage >= totalPages) batteryPage = totalPages - 1;
  const slice = devices.slice(batteryPage * pageSize, batteryPage * pageSize + pageSize);

  card.innerHTML = `
    <div class="card-title">
      <span class="card-title-left">${icon("battery", 13)} <span>无线设备电量</span> <span class="card-code">PWR-02</span></span>
      <div style="display:flex;align-items:center;gap:4px">
        ${
          totalPages > 1
            ? `<button id="bat-prev" class="np-btn mini">‹</button>
               <span class="muted np-mono">${batteryPage + 1}/${totalPages}</span>
               <button id="bat-next" class="np-btn mini">›</button>`
            : `<span class="np-tag">${devices.length} 台</span>`
        }
        <button id="bat-refresh" class="np-btn mini" title="立即扫描">${icon("refresh", 11)}</button>
        <button id="bat-open-cfg" class="np-btn mini" title="常驻设置">${icon("settings", 11)}</button>
      </div>
    </div>
    <div class="bat-rings-grid">
      ${slice
        .map((d) => {
          const col = deviceBatteryColor(d);
          const isPinned = pinnedIds.includes(d.id);
          return `
            <div class="bat-ring-tile" data-bat-select="${escapeHtml(d.id)}" title="${escapeHtml(d.name)} · ${escapeHtml(d.source)} · 点击查看电量曲线">
              <div class="bat-ring-wrap">
                ${buildRingSvg(d.percent, 52, 4.5, col)}
                <div class="bat-ring-center">
                  ${icon(deviceIconName(d.kind), 15)}
                </div>
              </div>
              <div class="np-mono" style="font-size:11.5px;font-weight:700;color:${col}">${d.charging ? "⚡" : ""}${d.percent}%${isPinned ? " · 📌" : ""}</div>
              <div style="font-size:10px;font-weight:600;max-width:84px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${escapeHtml(d.name)}</div>
            </div>
          `;
        })
        .join("")}
    </div>
  `;

  card.querySelector("#bat-refresh")?.addEventListener("click", () => {
    void invoke("wireless_battery_refresh").catch(() => {});
  });
  card.querySelector("#bat-open-cfg")?.addEventListener("click", () => {
    void invoke("open_onboarding", { section: "wireless-battery" }).catch(() => {});
  });

  card.querySelector("#bat-prev")?.addEventListener("click", () => {
    batteryPage = (batteryPage - 1 + totalPages) % totalPages;
    renderBatteryCard(card, mod, true);
  });
  card.querySelector("#bat-next")?.addEventListener("click", () => {
    batteryPage = (batteryPage + 1) % totalPages;
    renderBatteryCard(card, mod, true);
  });
  card.querySelectorAll<HTMLElement>("[data-bat-select]").forEach((tile) => {
    tile.addEventListener("click", () => {
      batterySelectedId = tile.dataset.batSelect ?? null;
      renderBatteryCard(card, mod, true);
    });
  });
}

/* ================================================================
   3. WEATHER CARD (Compact Grid + 7-Day Band / 12h Hourly / 24h Daylight Arc)
   ================================================================ */

function parseMinutesHHMM(hhmm: string | null | undefined, fallback: number): number {
  if (!hhmm) return fallback;
  const parts = hhmm.split(":");
  if (parts.length !== 2) return fallback;
  const h = Number(parts[0]);
  const m = Number(parts[1]);
  if (Number.isNaN(h) || Number.isNaN(m)) return fallback;
  return h * 60 + m;
}

function windArrow(degrees: number): string {
  const dirs = ["↓", "↙", "←", "↖", "↑", "↗", "→", "↘"];
  return dirs[Math.floor((degrees * 2 + 45) / 90) % 8];
}

function kmhToBeaufort(kmh: number): number {
  const limits = [1, 5, 11, 19, 28, 38, 49, 61, 74, 88, 102, 117];
  for (let i = 0; i < limits.length; i++) {
    if (kmh <= limits[i]) return i;
  }
  return 12;
}

function buildForecastCurveSvg(days: WeatherPayload["forecast"]): string {
  const slice = days.slice(0, 7);
  if (slice.length < 2) return "";
  const w = 420;
  const h = 28;
  const allT = slice.flatMap((d) => [d.high_c, d.low_c]);
  const minT = Math.min(...allT);
  const maxT = Math.max(...allT);
  const span = Math.max(1, maxT - minT);

  const coord = (val: number, i: number) => {
    const x = ((i + 0.5) / slice.length) * w;
    const y = h - 4 - ((val - minT) / span) * (h - 8);
    return [x, y] as const;
  };

  const hiPts = slice.map((d, i) => coord(d.high_c, i));
  const loPts = slice.map((d, i) => coord(d.low_c, i));
  const polyHi = hiPts.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(" ");
  const polyLo = loPts.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(" ");
  const bandPts = [
    ...hiPts.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`),
    ...[...loPts].reverse().map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`),
  ].join(" ");

  const hiDots = hiPts
    .map(([x, y], i) => `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${i === 0 ? 2.6 : 1.9}" fill="#FFC448" />`)
    .join("");
  const loDots = loPts
    .map(([x, y], i) => `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${i === 0 ? 2.6 : 1.9}" fill="#60AAFF" />`)
    .join("");

  return `<svg width="100%" height="${h}" viewBox="0 0 ${w} ${h}" preserveAspectRatio="none" style="display:block">
    <defs>
      <linearGradient id="wxBandGrad" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0%" stop-color="#FFC448" stop-opacity="0.28" />
        <stop offset="100%" stop-color="#60AAFF" stop-opacity="0.22" />
      </linearGradient>
    </defs>
    <polygon points="${bandPts}" fill="url(#wxBandGrad)" />
    <polyline fill="none" stroke="#FFC448" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" points="${polyHi}" />
    <polyline fill="none" stroke="#60AAFF" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" points="${polyLo}" />
    ${hiDots}
    ${loDots}
  </svg>`;
}

function buildHourlyCurveSvg(hours: WeatherHourDto[]): string {
  const slice = hours.slice(0, 12);
  if (slice.length === 0) return "";
  const w = 420;
  const h = 38;
  const temps = slice.map((x) => x.temp_c);
  const minT = Math.min(...temps);
  const maxT = Math.max(...temps);
  const span = Math.max(1, maxT - minT);

  const coord = (t: number, i: number) => {
    const x = ((i + 0.5) / slice.length) * w;
    const y = h - 5 - ((t - minT) / span) * (h - 20);
    return [x, y] as const;
  };

  const pts = slice.map((item, i) => coord(item.temp_c, i));
  const curvePts: (readonly [number, number])[] = [];
  for (let i = 0; i < pts.length - 1; i++) {
    const [x0, y0] = pts[i];
    const [x1, y1] = pts[i + 1];
    for (let s = 0; s < 6; s++) {
      const f = s / 6;
      const smooth = f * f * (3 - 2 * f);
      curvePts.push([x0 + (x1 - x0) * f, y0 + (y1 - y0) * smooth]);
    }
  }
  curvePts.push(pts[pts.length - 1]);

  const polyLine = curvePts.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(" ");
  const firstX = curvePts[0][0].toFixed(1);
  const lastX = curvePts[curvePts.length - 1][0].toFixed(1);
  const areaPts = `${firstX},${h} ${polyLine} ${lastX},${h}`;

  const labelsAndDots = pts
    .map(([x, y], i) => {
      const lbl = fmtTemp(slice[i].temp_c, false);
      const dot =
        i === 0
          ? `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="4.2" fill="#FFC448" opacity="0.32" /><circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="2.2" fill="#FFFFFF" stroke="#FFC448" stroke-width="1.2" />`
          : `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="1.7" fill="#FFC448" />`;
      return `<text x="${x.toFixed(1)}" y="${(y - 5).toFixed(1)}" text-anchor="middle" font-size="8.5" font-weight="700" fill="var(--np-ink-strong)" font-family="var(--font-mono)">${escapeHtml(lbl)}</text>${dot}`;
    })
    .join("");

  return `<svg width="100%" height="${h}" viewBox="0 0 ${w} ${h}" style="display:block;overflow:visible">
    <defs>
      <linearGradient id="wxHourGrad" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0%" stop-color="#FFC448" stop-opacity="0.22" />
        <stop offset="100%" stop-color="#FFC448" stop-opacity="0" />
      </linearGradient>
    </defs>
    <polygon points="${areaPts}" fill="url(#wxHourGrad)" />
    <polyline fill="none" stroke="#FFC448" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" points="${polyLine}" />
    ${labelsAndDots}
  </svg>`;
}

function describeUsAqi(aqi: number): { label: string; color: string; bg: string } {
  if (aqi <= 50) return { label: "优", color: "#34D399", bg: "rgba(52, 211, 153, 0.16)" };
  if (aqi <= 100) return { label: "良", color: "#FBBF24", bg: "rgba(251, 191, 36, 0.16)" };
  if (aqi <= 150) return { label: "敏感", color: "#FB923C", bg: "rgba(251, 146, 60, 0.18)" };
  if (aqi <= 200) return { label: "不健康", color: "#F87171", bg: "rgba(248, 113, 113, 0.18)" };
  if (aqi <= 300) return { label: "重度", color: "#C084FC", bg: "rgba(192, 132, 252, 0.18)" };
  return { label: "危险", color: "#BE123C", bg: "rgba(190, 18, 60, 0.22)" };
}

function renderWeatherCard(card: HTMLElement, mod: ModuleStatus, fullPage: boolean) {
  const data = getModuleData<WeatherPayload>(mod);

  if (!fullPage) {
    card.classList.add("compact-card");
    const wxIcon = data ? weatherIconName(data.weather_code, data.is_day) : "sun";
    const compactAqi = data?.us_aqi != null ? describeUsAqi(data.us_aqi) : null;
    card.innerHTML = `
      ${compactTitleBar(mod, wxIcon, data?.city || "实时天气", `<span class="np-tag">${data ? fmtTemp(data.temp_c) : "--"}</span>`)}
      ${
        data
          ? `<div class="row-between">
              <strong class="np-mono" style="font-size:15px">${fmtTemp(data.temp_c)} <span style="font-family:var(--font-body);font-size:10.5px;font-weight:600;color:var(--np-ink-subtle)">${escapeHtml(data.condition)}</span></strong>
              <span class="muted np-mono" style="display:inline-flex;align-items:center;gap:4px">
                ${compactAqi ? `<span style="padding:0 4px;border-radius:3px;font-size:9px;font-weight:700;color:${compactAqi.color};background:${compactAqi.bg}">AQI ${data.us_aqi}</span>` : ""}
                <span>湿度 ${data.humidity}%</span>
              </span>
            </div>`
          : `<div class="muted">正在获取天气…</div>`
      }
    `;
    bindCompactExpand(card);
    return;
  }

  const existingInput = card.querySelector<HTMLInputElement>("#weather-city-input");
  if (weatherPickerOpen && existingInput && document.activeElement === existingInput) {
    return;
  }

  if (data?.city) {
    recordSavedCity(data.city);
  }

  const wxIcon = data ? weatherIconName(data.weather_code, data.is_day) : "sun";
  const inCooldown = Date.now() < weatherCooldownUntil;

  const headerHtml = `
    <div class="card-title">
      <span class="card-title-left">
        ${weatherSunView ? `<button id="wx-back" class="np-btn mini" style="padding:1.5px 6px">‹ 返回天气</button>` : `${icon(wxIcon, 13)} <span>实时天气</span>`}
      </span>
      <div style="display:flex;gap:4px;align-items:center">
        <button id="btn-wx-picker" class="np-btn mini" title="切换城市或自动定位">${escapeHtml(data?.city || "定位中")}${weatherLoading ? "…" : ""} ▾</button>
        <button id="btn-weather-refresh" class="np-btn mini" ${inCooldown ? "disabled" : ""} title="${weatherLoading ? "正在刷新天气…" : inCooldown ? "请稍候再刷新" : "刷新天气"}">${icon("refresh", 11)}</button>
      </div>
    </div>
  `;

  const pickerHtml = weatherPickerOpen
    ? `<div class="wx-picker-popover">
        <div style="display:flex;gap:4px">
          <input id="weather-city-input" class="np-input mini-input" style="flex:1;min-width:0" placeholder="输入城市名回车" value="" />
          <button id="btn-wx-apply" class="np-btn mini is-primary">确定</button>
        </div>
        <button id="btn-wx-auto" class="wx-city-chip"><span>📍 自动 IP 定位</span><span class="muted">AUTO</span></button>
        ${getSavedCities()
          .map(
            (c) =>
              `<button class="wx-city-chip" data-wx-pick="${escapeHtml(c)}"><span>${escapeHtml(c)}</span><span class="muted">切换</span></button>`
          )
          .join("")}
      </div>`
    : "";

  let bodyHtml = "";
  if (!data) {
    bodyHtml = `<div class="muted np-well" style="flex:1;display:flex;align-items:center;justify-content:center;border-radius:4px">正在获取实时气象数据…</div>`;
  } else if (weatherSunView) {
    const riseMins = parseMinutesHHMM(data.sunrise, 6 * 60 + 15);
    const setMins = parseMinutesHHMM(data.sunset, 18 * 60 + 25);
    const noonMins = Math.round((riseMins + setMins) / 2);
    const noonHhmm = `${String(Math.floor(noonMins / 60)).padStart(2, "0")}:${String(noonMins % 60).padStart(2, "0")}`;
    const now = new Date();
    const nowMins = now.getHours() * 60 + now.getMinutes();
    const daySpan = Math.max(60, setMins - riseMins);
    const nightSpan = Math.max(0, 1440 - daySpan);
    const sunProg = Math.max(0, Math.min(1, (nowMins - riseMins) / daySpan));
    const isDayNow = nowMins >= riseMins && nowMins < setMins;
    const isBeforeRise = nowMins < riseMins;
    const arcX = 16 + sunProg * 158;
    const arcY = 58 - Math.sin(sunProg * Math.PI) * 44;
    const dayRatioStart = ((riseMins / 1440) * 100).toFixed(1);
    const dayRatioEnd = ((setMins / 1440) * 100).toFixed(1);
    const nowPct = ((nowMins / 1440) * 100).toFixed(1);
    const hhmmNow = `${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`;

    let sunStatusHtml = "";
    if (isBeforeRise) {
      const rem = riseMins - nowMins;
      sunStatusHtml = `
        <div class="muted" style="font-size:10px">距离日出</div>
        <div class="card-metric" style="font-size:24px;line-height:1.1">${String(Math.floor(rem / 60)).padStart(2, "0")}:${String(rem % 60).padStart(2, "0")}</div>
        <div class="wx-sun-pill">☀ 日出 ${escapeHtml(data.sunrise || "06:15")}</div>
        <div class="muted" style="font-size:9px">白昼尚未开始</div>
      `;
    } else if (isDayNow) {
      const rem = setMins - nowMins;
      sunStatusHtml = `
        <div class="muted" style="font-size:10px">距离日落</div>
        <div class="card-metric" style="font-size:24px;line-height:1.1">${String(Math.floor(rem / 60)).padStart(2, "0")}:${String(rem % 60).padStart(2, "0")}</div>
        <div class="wx-sun-pill">☀ 日落 ${escapeHtml(data.sunset || "18:25")}</div>
        <div class="muted" style="font-size:9px">日照已过 ${Math.round(sunProg * 100)}%</div>
      `;
    } else {
      sunStatusHtml = `
        <div class="muted" style="font-size:10px">今日已日落</div>
        <div class="card-metric" style="font-size:24px;line-height:1.1">${escapeHtml(data.sunset || "18:25")}</div>
        <div class="muted" style="font-size:9.5px">白昼已经结束 · 日照 100%</div>
      `;
    }

    bodyHtml = `
      <div style="flex:1;display:flex;flex-direction:column;justify-content:space-between;gap:5px">
        <div class="wx-sun-split">
          <div style="display:flex;flex-direction:column;gap:4px">
            ${sunStatusHtml}
          </div>
          <div class="np-well" style="padding:4px 8px;border-radius:5px;display:flex;flex-direction:column;align-items:center">
            <svg width="190" height="64" viewBox="0 0 190 64">
              <line x1="10" y1="58" x2="180" y2="58" stroke="var(--np-border)" stroke-dasharray="3 3" />
              <path d="M 16 58 Q 95 -28 174 58" fill="none" stroke="rgba(255,196,72,0.35)" stroke-width="1.5" stroke-dasharray="3 3" />
              ${
                isDayNow
                  ? `<path d="M 16 58 Q 95 -28 174 58" fill="none" stroke="#FFC448" stroke-width="2" stroke-dasharray="${(sunProg * 210).toFixed(1)} 300" />
                     <circle cx="${arcX.toFixed(1)}" cy="${arcY.toFixed(1)}" r="8" fill="#FFC448" opacity="0.24" />
                     <circle cx="${arcX.toFixed(1)}" cy="${arcY.toFixed(1)}" r="4.5" fill="#FFC448" />`
                  : `<circle cx="95" cy="24" r="6" fill="#96A0FF" opacity="0.25" />
                     <circle cx="95" cy="24" r="3.8" fill="#F6ECC4" />`
              }
            </svg>
            <div class="row-between" style="width:100%;font-size:9px">
              <span><span class="muted">日出</span> <strong class="np-mono">${escapeHtml(data.sunrise || "06:15")}</strong></span>
              <span><span class="muted">中点</span> <strong class="np-mono">${noonHhmm}</strong></span>
              <span><span class="muted">日落</span> <strong class="np-mono">${escapeHtml(data.sunset || "18:25")}</strong></span>
            </div>
          </div>
        </div>
        <div>
          <div class="row-between muted" style="font-size:9.5px;margin-bottom:2px">
            <span>白昼 ${Math.floor(daySpan / 60)}小时${String(daySpan % 60).padStart(2, "0")}分</span>
            <span>夜晚 ${Math.floor(nightSpan / 60)}小时${String(nightSpan % 60).padStart(2, "0")}分</span>
          </div>
          <div style="position:relative;height:7px;border-radius:999px;border:1px solid var(--np-border);background:linear-gradient(90deg, #26325c 0%, #26325c ${dayRatioStart}%, #ff8c54 ${dayRatioStart}%, #ffe078 50%, #ff805c ${dayRatioEnd}%, #26325c ${dayRatioEnd}%, #26325c 100%)">
            <span style="position:absolute;left:${nowPct}%;top:-2.5px;width:6px;height:10px;margin-left:-3px;border-radius:3px;background:#fff;border:1.5px solid #20232a"></span>
          </div>
          <div class="row-between muted np-mono" style="margin-top:2px;font-size:9px">
            <span>0:00</span>
            <span style="color:var(--np-ink-strong)">现在 ${hhmmNow}</span>
            <span>24:00</span>
          </div>
        </div>
      </div>
    `;
  } else {
    const today = data.forecast[0];
    const hours = (data.hourly ?? []).slice(0, 12);
    const days = data.forecast.slice(0, 7);

    const forecastSectionHtml =
      weatherForecastMode === "hourly"
        ? `<div class="wx-forecast-wrap">
            <div class="wx-forecast-head">
              <span style="font-weight:700;color:var(--np-ink-strong)">未来 12 小时 <span class="muted np-mono" style="font-weight:500">${data.sunrise ? `· 日出 ${escapeHtml(data.sunrise)}` : ""}${data.sunset ? ` 日落 ${escapeHtml(data.sunset)}` : ""}</span></span>
              <button id="btn-wx-mode" class="wx-mode-btn">七日预报 ›</button>
            </div>
            ${
              hours.length >= 2
                ? `<div class="wx-hourly-grid">${hours
                    .map((h, i) => {
                      const lbl = i === 0 ? "现在" : h.hour === 0 ? "明0时" : `${h.hour}时`;
                      const bft = kmhToBeaufort(h.wind_kmh);
                      const arrow = windArrow(h.wind_dir_deg);
                      const tip = `${String(h.hour).padStart(2, "0")}:00 · ${fmtTemp(h.temp_c)} · 降水 ${h.rain_prob}% · 风力 ${arrow} ${bft}级`;
                      return `<div class="wx-hourly-cell" title="${escapeHtml(tip)}">
                        <span style="font-weight:${i === 0 ? 700 : 500};color:${i === 0 ? "var(--np-ink-strong)" : "var(--np-ink-muted)"}">${lbl}</span>
                        ${icon(weatherIconName(h.weather_code, h.is_day), 10)}
                      </div>`;
                    })
                    .join("")}</div>
                  ${buildHourlyCurveSvg(hours)}
                  <div class="wx-hourly-grid">${hours
                    .map((h) => {
                      const wet = h.rain_prob >= 50;
                      const bft = kmhToBeaufort(h.wind_kmh);
                      const arrow = windArrow(h.wind_dir_deg);
                      return `<div class="wx-hourly-cell">
                        <span class="np-mono" style="color:${wet ? "#60AAFF" : "var(--np-ink-muted)"};font-weight:${wet ? 700 : 500}">${h.rain_prob}%</span>
                        <span class="muted" style="font-size:7.5px">${arrow}${bft}级</span>
                      </div>`;
                    })
                    .join("")}</div>`
                : `<div class="muted" style="text-align:center;padding:18px 0">逐小时预报待更新，请点击右上角刷新</div>`
            }
          </div>`
        : days.length > 0
          ? `<div class="wx-forecast-wrap">
              <div class="wx-forecast-head">
                <span style="font-weight:700;color:var(--np-ink-strong)">七日预报</span>
                <button id="btn-wx-mode" class="wx-mode-btn">未来 12 小时 ›</button>
              </div>
              <div class="wx-7-grid">${days
                .map((d, idx) => {
                  const mmdd = d.date.length >= 10 ? d.date.slice(5, 10).replace("-", "/") : "--/--";
                  return `<div class="wx-7-col${idx === 0 ? " today" : ""}" title="${escapeHtml(`${d.label} ${mmdd} · ${d.condition} · ${fmtTemp(d.low_c, false)} ~ ${fmtTemp(d.high_c, false)} · 降水 ${d.rain_prob}%`)}">
                    <span style="font-size:9px;font-weight:${idx === 0 ? 700 : 500};color:${idx === 0 ? "var(--np-ink-strong)" : "var(--np-ink-subtle)"}">${escapeHtml(d.label)}</span>
                    <span class="muted np-mono" style="font-size:7.5px">${mmdd}</span>
                    ${icon(weatherIconName(d.weather_code, true), 11)}
                    <span class="np-mono" style="font-size:7.5px;min-height:9px;color:#60AAFF;font-weight:700">${d.rain_prob >= 20 ? `${d.rain_prob}%` : ""}</span>
                    <span class="np-mono" style="font-size:9.5px;font-weight:700;color:var(--np-ink-strong)">${fmtTemp(d.high_c, false)}</span>
                  </div>`;
                })
                .join("")}</div>
              ${buildForecastCurveSvg(days)}
              <div class="wx-7-bot">${days
                .map(
                  (d) =>
                    `<span class="muted np-mono" style="font-size:9px">${fmtTemp(d.low_c, false)}</span>`
                )
                .join("")}</div>
            </div>`
          : "";

    const aqiVal = data.us_aqi ?? null;
    const pm25Val = data.pm2_5 ?? null;
    const aqiMeta = aqiVal != null ? describeUsAqi(aqiVal) : null;
    const aqiPct = aqiVal != null ? Math.min(100, Math.max(0, (aqiVal / 300) * 100)) : null;

    bodyHtml = `
      <div class="wx-hero-band">
        <div class="wx-hero-left">
          <div style="color:var(--np-accent);flex-shrink:0">${icon(wxIcon, 36)}</div>
          <div style="min-width:0">
            <div class="card-metric" style="font-size:25px;line-height:1.05">${fmtTemp(data.temp_c, false)} <span style="font-family:var(--font-body);font-size:11.5px;font-weight:700;color:var(--np-ink-subtle)">${escapeHtml(data.condition)}</span></div>
            <div class="muted np-mono" style="margin-top:3px;font-size:10px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis" title="${escapeHtml(data.error || "")}">
              ${today ? `${fmtTemp(today.high_c, false)} / ${fmtTemp(today.low_c, false)} · ` : ""}体感 ${fmtTemp(data.feels_like_c, false)}${weatherLoading ? " · 更新中…" : data.error ? (data.error.includes("未找到城市") ? " · 未找到该城市" : " · 缓存") : ""}
            </div>
          </div>
        </div>
        <div class="wx-aqi-card" title="空气质量来源 WAQI / AQICN 实时监测站（US AQI）">
          <div class="wx-aqi-top">
            <span class="muted np-mono" style="font-weight:700">US AQI</span>
            <span class="wx-aqi-pill" style="color:${aqiMeta ? aqiMeta.color : "var(--np-ink-muted)"};background:${aqiMeta ? aqiMeta.bg : "var(--np-bg-well)"}">${aqiMeta ? aqiMeta.label : "待更新"}</span>
          </div>
          <div class="wx-aqi-main">
            <strong class="np-mono" style="font-size:17px;line-height:1;color:${aqiMeta ? aqiMeta.color : "var(--np-ink-strong)"}">${aqiVal != null ? aqiVal : "--"}</strong>
            <span class="muted np-mono" style="font-size:9.5px;white-space:nowrap">PM2.5 ${pm25Val != null ? `${pm25Val.toFixed(1)}` : "--"}<span style="font-size:8px;opacity:0.75"> μg/m³</span></span>
          </div>
          <div class="wx-aqi-bar">
            ${aqiPct != null ? `<span class="wx-aqi-dot" style="left:${aqiPct.toFixed(1)}%"></span>` : ""}
          </div>
        </div>
      </div>
      <div class="wx-env-strip">
        <div class="wx-env-pill"><span class="muted">湿度</span><strong class="np-mono">${data.humidity}%</strong></div>
        <div class="wx-env-pill"><span class="muted">风速</span><strong class="np-mono">${Math.round(data.wind_kmh)} km/h</strong></div>
        <div id="wx-sun-entry" class="wx-env-pill sun-entry" title="点击查看 24 小时日照昼夜轨迹">
          <span style="color:var(--np-warn);font-weight:700">☀ ${escapeHtml(data.sunrise || "06:15")}</span>
          <strong class="np-mono" style="font-size:9.5px">${escapeHtml(data.sunset || "18:25")} ›</strong>
        </div>
      </div>
      ${forecastSectionHtml}
    `;
  }

  card.innerHTML = `${headerHtml}${pickerHtml}${bodyHtml}`;

  card.querySelector("#wx-back")?.addEventListener("click", () => {
    weatherSunView = false;
    renderWeatherCard(card, mod, true);
  });
  card.querySelector("#btn-wx-mode")?.addEventListener("click", () => {
    weatherForecastMode = weatherForecastMode === "daily" ? "hourly" : "daily";
    renderWeatherCard(card, mod, true);
  });
  card.querySelector("#wx-sun-entry")?.addEventListener("click", () => {
    weatherSunView = true;
    weatherPickerOpen = false;
    renderWeatherCard(card, mod, true);
  });
  const triggerWeatherCooldown = () => {
    weatherLoading = true;
    weatherCooldownUntil = Date.now() + 8000;
    if (weatherCooldownTimer !== null) {
      window.clearTimeout(weatherCooldownTimer);
    }
    weatherCooldownTimer = window.setTimeout(() => {
      weatherCooldownTimer = null;
      weatherLoading = false;
      renderCards("weather");
    }, 8100);
  };

  card.querySelector("#btn-wx-picker")?.addEventListener("click", () => {
    weatherPickerOpen = !weatherPickerOpen;
    if (!weatherPickerOpen) {
      card.querySelector<HTMLInputElement>("#weather-city-input")?.blur();
      void invoke("set_island_input_active", { active: false });
    }
    renderWeatherCard(card, mod, true);
    if (weatherPickerOpen) {
      void invoke("set_island_input_active", { active: true });
      window.setTimeout(() => {
        const inp = card.querySelector<HTMLInputElement>("#weather-city-input");
        inp?.focus();
      }, 0);
    }
  });
  card.querySelector("#btn-weather-refresh")?.addEventListener("click", () => {
    triggerWeatherCooldown();
    void invoke("weather_refresh").catch(() => {
      weatherLoading = false;
    });
    renderWeatherCard(card, mod, true);
  });

  const cityInput = card.querySelector<HTMLInputElement>("#weather-city-input");
  const submitCity = (val: string) => {
    weatherPickerOpen = false;
    cityInput?.blur();
    void invoke("set_island_input_active", { active: false });
    triggerWeatherCooldown();
    void invoke("weather_set_city", { city: val.trim() }).catch(() => {
      weatherLoading = false;
    });
    renderWeatherCard(card, mod, true);
  };
  cityInput?.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      submitCity(cityInput.value);
    } else if (e.key === "Escape") {
      weatherPickerOpen = false;
      cityInput.blur();
      void invoke("set_island_input_active", { active: false });
      renderWeatherCard(card, mod, true);
    }
  });
  card.querySelector("#btn-wx-apply")?.addEventListener("click", () => {
    submitCity(cityInput?.value || "");
  });
  card.querySelector("#btn-wx-auto")?.addEventListener("click", () => {
    submitCity("");
  });
  card.querySelectorAll<HTMLButtonElement>("[data-wx-pick]").forEach((btn) => {
    btn.addEventListener("click", () => {
      submitCity(btn.dataset.wxPick || "");
    });
  });
}

/* ================================================================
   5. POMODORO FOCUS CARD (Dedicated Focus & Break Timer)
   ================================================================ */

function renderPomodoroCard(card: HTMLElement, mod: ModuleStatus, fullPage: boolean) {
  const data = getModuleData<PomodoroFocusPayload>(mod);
  const phaseLabel =
    data?.phase === "focus" ? "FOCUS" : data?.phase === "break" ? "BREAK" : "IDLE";
  const remaining = data?.remaining_secs ?? 25 * 60;
  const total = Math.max(1, data?.total_secs ?? 25 * 60);
  const pct = Math.min(100, Math.max(0, ((total - remaining) / total) * 100));

  if (!fullPage) {
    card.classList.add("compact-card");
    card.innerHTML = `
      ${compactTitleBar(mod, "timer", "番茄专注", `<span class="np-tag${data?.running ? " is-live" : ""}">${phaseLabel}</span>`)}
      <div class="row-between">
        <div class="card-metric" style="font-size:16px">${formatClock(remaining)}</div>
        <button id="btn-pomo-toggle" class="np-btn mini is-primary">${data?.running ? "暂停" : "开始"}</button>
      </div>
      <div class="row-between muted np-mono" style="font-size:9.5px">
        <span>今日完成 ${data?.completed_today ?? 0} 轮</span>
        <span>累计 ${data?.focus_minutes_today ?? 0} 分钟</span>
      </div>
    `;
    bindCompactExpand(card);
    card.querySelector("#btn-pomo-toggle")?.addEventListener("click", () => {
      void invoke("pomodoro_action", { action: data?.running ? "pause" : "start" });
    });
    return;
  }

  const headerHtml = `
    <div class="card-title">
      <span class="card-title-left">${icon("timer", 13)} <span>番茄专注</span></span>
      <span class="np-tag${data?.running ? " is-live" : ""}">${phaseLabel}</span>
    </div>
  `;

  const bannerHtml = data?.active_reminder
    ? `<div class="reminder-banner">
        <span style="display:inline-flex;align-items:center;gap:4px">${icon("alert", 11)} ${escapeHtml(data.active_reminder)}</span>
        <button id="btn-pomo-ack" class="np-btn mini">知道了</button>
      </div>`
    : "";

  const ringColor = data?.phase === "break" ? "var(--np-accent-2)" : "var(--np-accent)";
  const bodyHtml = `
    <div class="pomo-split">
      <div style="display:flex;flex-direction:column;align-items:center">
        <div class="bat-ring-wrap" style="width:84px;height:84px">
          ${buildRingSvg(pct, 84, 7, ringColor)}
          <div class="bat-ring-center">
            ${icon(data?.phase === "break" ? "spark" : "timer", 20)}
            <span class="muted np-mono" style="font-size:9px;margin-top:2px">${phaseLabel}</span>
          </div>
        </div>
      </div>
      <div style="display:flex;flex-direction:column;justify-content:space-between;gap:6px">
        <div>
          <div class="card-metric" style="font-size:26px;line-height:1">${formatClock(remaining)}</div>
          <div class="muted np-mono" style="margin-top:3px">今日完成 ${data?.completed_today ?? 0} 轮 · 专注 ${data?.focus_minutes_today ?? 0} 分钟</div>
        </div>
        <div style="display:flex;gap:5px;flex-wrap:wrap">
          <button id="btn-pomo-toggle" class="np-btn mini is-primary">${data?.running ? "⏸ 暂停" : "▶ 开始"}</button>
          <button id="btn-pomo-break" class="np-btn mini${data?.phase === "break" ? " is-active" : ""}">${data?.phase === "break" ? "切回专注" : "休息"}</button>
          <button id="btn-pomo-reset" class="np-btn mini" title="重置">${icon("refresh", 11)}</button>
        </div>
      </div>
    </div>
  `;

  card.innerHTML = `${headerHtml}${bannerHtml}${bodyHtml}`;

  card.querySelector("#btn-pomo-ack")?.addEventListener("click", () => {
    void invoke("pomodoro_action", { action: "ack_reminder" });
  });
  card.querySelector("#btn-pomo-toggle")?.addEventListener("click", () => {
    void invoke("pomodoro_action", { action: data?.running ? "pause" : "start" });
  });
  card.querySelector("#btn-pomo-break")?.addEventListener("click", () => {
    void invoke("pomodoro_action", {
      action: data?.phase === "break" ? "switch_focus" : "switch_break",
    });
  });
  card.querySelector("#btn-pomo-reset")?.addEventListener("click", () => {
    void invoke("pomodoro_action", { action: "reset" });
  });
}

/* ================================================================
   5b. HEALTH REMINDER CARD (Compact Grid + 2-Tab Water/Sit)
   ================================================================ */

function renderHealthCard(card: HTMLElement, mod: ModuleStatus, fullPage: boolean) {
  const data = getModuleData<HealthReminderPayload>(mod);

  if (!fullPage) {
    card.classList.add("compact-card");
    const ml = data?.water_ml_today ?? 0;
    const goal = Math.max(500, data?.water_goal_ml ?? 2000);
    const waterChip =
      data?.water_pending && data.water_remind_enabled !== false
        ? "💧待喝水"
        : `💧${(ml / 1000).toFixed(1)}/${(goal / 1000).toFixed(1)}L`;
    const sitChip =
      data?.sedentary_pending && data.sedentary_remind_enabled !== false
        ? "🪑待活动"
        : `🪑${Math.ceil((data?.sedentary_next_in_secs ?? 3600) / 60)}m`;
    card.innerHTML = `
      ${compactTitleBar(mod, "droplet", "健康提醒", `<span class="np-tag${data?.water_pending || data?.sedentary_pending ? " is-live" : ""}">${Math.min(100, Math.round((ml / goal) * 100))}%</span>`)}
      <div class="row-between">
        <div class="card-metric" style="font-size:14px">${waterChip}</div>
        <button id="btn-health-quick-drink" class="np-btn mini is-primary">+${data?.water_serving_ml ?? 250}ml</button>
      </div>
      <div class="row-between muted np-mono" style="font-size:9.5px">
        <span>${sitChip}</span>
        <span>${data?.in_lunch_quiet ? "午休免打扰" : data?.in_remind_window === false ? "时段外" : "定时守护中"}</span>
      </div>
    `;
    bindCompactExpand(card);
    card.querySelector("#btn-health-quick-drink")?.addEventListener("click", () => {
      capMascot.react("happy");
      headerMascot.react("happy");
      void invoke("health_action", { action: "drink_water" });
    });
    return;
  }

  const headerHtml = `
    <div class="card-title">
      <div class="seg-pills">
        <button class="seg-pill${healthSubTab === "water" ? " is-active" : ""}" data-health-tab="water">${icon("droplet", 11)} 喝水提醒</button>
        <button class="seg-pill${healthSubTab === "sedentary" ? " is-active" : ""}" data-health-tab="sedentary">${icon("chair", 11)} 久坐提醒</button>
      </div>
      <span class="np-tag${data?.water_pending || data?.sedentary_pending ? " is-live" : ""}">${data?.in_lunch_quiet ? "午休中" : data?.in_remind_window === false ? "时段外" : "守护中"}</span>
    </div>
  `;

  let bodyHtml = "";
  if (healthSubTab === "water") {
    const ml = data?.water_ml_today ?? 0;
    const goal = Math.max(500, data?.water_goal_ml ?? 2000);
    const wPct = Math.min(100, Math.round((ml / goal) * 100));
    const nextMins = Math.ceil((data?.water_next_in_secs ?? 2700) / 60);
    const hourly = data?.water_hourly_ml ?? new Array(12).fill(0);
    const maxBar = Math.max(250, ...hourly);
    const waterPending = Boolean(data?.water_pending && data.water_remind_enabled !== false);

    const rightViz =
      waterChartMode === "ring"
        ? `<div class="bat-ring-wrap" style="width:78px;height:78px">
            ${buildRingSvg(wPct, 78, 6.5, "var(--np-accent)", true)}
            <div class="bat-ring-center">
              <strong class="np-mono" style="font-size:14px">${wPct}%</strong>
              <span class="muted" style="font-size:8.5px">目标</span>
            </div>
          </div>
          <span class="muted" style="font-size:9px;margin-top:2px">点击看分时图</span>`
        : `<div class="muted" style="font-size:9.5px;align-self:flex-start">今日分时饮水</div>
           <div class="water-bars">${hourly
             .map((v) => `<div class="water-bar" style="height:${Math.max(4, (v / maxBar) * 100).toFixed(0)}%" title="${v} ml"></div>`)
             .join("")}</div>
           <span class="muted" style="font-size:8.5px">点击切回圆环</span>`;

    const waterTail = waterPending
      ? `今天 · ${wPct}% · 待确认`
      : ml >= goal
        ? `今天 · ${wPct}% · 已达标`
        : data?.water_remind_enabled === false
          ? `今天 · ${wPct}% · 提醒已关闭`
          : data?.in_lunch_quiet
            ? `今天 · ${wPct}% · 午休中`
            : data?.in_remind_window === false
              ? `今天 · ${wPct}% · 时段外`
              : `今天 · ${wPct}% · 下次 ${formatDurationShort(nextMins)}后`;

    const waterHeroHtml = waterPending
      ? `<div class="card-metric" style="font-size:20px;color:#38BDF8">待喝水</div>
         <div class="muted">${waterTail}</div>`
      : `<div class="card-metric" style="font-size:20px">${(ml / 1000).toFixed(2)} <span class="muted np-mono">/ ${(goal / 1000).toFixed(1)} L</span></div>
         <div class="muted">${waterTail}</div>`;

    bodyHtml = `
      <div class="health-split">
        <div style="display:flex;flex-direction:column;gap:6px">
          <div>
            ${waterHeroHtml}
          </div>
          <div class="np-gauge"><div class="np-gauge-fill" style="width:${wPct}%"></div></div>
          <div style="display:flex;gap:5px;align-items:center;flex-wrap:wrap">
            <button id="btn-water-drink" class="np-btn mini is-primary">${icon("droplet", 11)} 喝一口 +${data?.water_serving_ml ?? 250}ml</button>
            <button id="btn-water-undo" class="np-btn mini" ${ml === 0 ? "disabled" : ""}>${icon("undo", 11)} 撤销</button>
          </div>
        </div>
        <div id="water-viz-toggle" class="health-viz-box" title="点击切换圆环 / 分时柱状图">
          <div class="viz-dots">
            <span class="${waterChartMode === "ring" ? "on" : ""}"></span>
            <span class="${waterChartMode === "chart" ? "on" : ""}"></span>
          </div>
          ${rightViz}
        </div>
      </div>
    `;
  } else {
    const intervalSecs = Math.max(60, (data?.sedentary_interval_minutes ?? 60) * 60);
    const nextIn = data?.sedentary_next_in_secs ?? intervalSecs;
    const elapsed = data?.sedentary_elapsed_secs ?? Math.max(0, intervalSecs - nextIn);
    const sitOn = data?.sedentary_remind_enabled !== false;
    const sitPending = Boolean(data?.sedentary_pending && sitOn);
    const sPct = sitPending ? 100 : Math.min(100, Math.round((elapsed / intervalSecs) * 100));
    const nextMins = Math.ceil(nextIn / 60);
    const elapsedMins = Math.floor(elapsed / 60);

    const sitCount = data?.stand_up_count_today ?? 0;
    const sitSub = sitPending
      ? `点此或右侧小气泡记录起身 · 今日已起身 ${sitCount} 次`
      : !sitOn
        ? `久坐提醒已关闭 · 今日已起身 ${sitCount} 次`
        : data?.in_lunch_quiet
          ? `午休中不提醒 · 今日已起身 ${sitCount} 次`
          : data?.in_remind_window === false
            ? `${String(data.remind_start_hour).padStart(2, "0")}:00–${String(data.remind_end_hour).padStart(2, "0")}:00 外不提醒 · 今日 ${sitCount} 次`
            : `已连续坐 ${elapsedMins} 分钟 · 今日已起身 ${sitCount} 次`;

    const sitHeroHtml = sitPending
      ? `<div class="card-metric" style="font-size:19px;color:#4ADE80">待活动</div>
         <div class="muted">${sitSub}</div>`
      : `<div class="card-metric" style="font-size:19px">${sitOn ? `还有 ${nextMins} 分钟提醒` : "已关闭"}</div>
         <div class="muted">${sitSub}</div>`;

    bodyHtml = `
      <div class="health-split">
        <div style="display:flex;flex-direction:column;gap:6px">
          <div>
            ${sitHeroHtml}
          </div>
          <div class="np-gauge"><div class="np-gauge-fill${sPct > 85 ? " is-warn" : ""}" style="width:${sPct}%"></div></div>
          <div>
            <button id="btn-sit-stand" class="np-btn mini is-primary">${icon("chair", 11)} 起身活动了（重置计时）</button>
          </div>
        </div>
        <div class="health-viz-box" style="cursor:default">
          <div class="bat-ring-wrap" style="width:78px;height:78px">
            ${buildRingSvg(sPct, 78, 6.5, sPct > 85 ? "var(--np-warn)" : "var(--np-accent-2)", true)}
            <div class="bat-ring-center">
              ${icon("chair", 16)}
              <span class="np-mono" style="font-size:10px;font-weight:700;margin-top:2px">${sPct}%</span>
            </div>
          </div>
        </div>
      </div>
    `;
  }

  card.innerHTML = `${headerHtml}${bodyHtml}`;

  card.querySelectorAll<HTMLButtonElement>("[data-health-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const next = btn.dataset.healthTab as "water" | "sedentary";
      if (next) {
        healthSubTab = next;
        renderHealthCard(card, mod, true);
      }
    });
  });
  card.querySelector("#btn-water-drink")?.addEventListener("click", () => {
    capMascot.react("happy");
    headerMascot.react("happy");
    void invoke("health_action", { action: "drink_water" });
  });
  card.querySelector("#btn-water-undo")?.addEventListener("click", () => {
    void invoke("health_action", { action: "undo_water" });
  });
  card.querySelector("#water-viz-toggle")?.addEventListener("click", () => {
    waterChartMode = waterChartMode === "ring" ? "chart" : "ring";
    renderHealthCard(card, mod, true);
  });
  card.querySelector("#btn-sit-stand")?.addEventListener("click", () => {
    capMascot.react("happy");
    headerMascot.react("happy");
    void invoke("health_action", { action: "stand_up" });
  });
}

/* ================================================================
   6. CLIPBOARD & SHELF CARD (Compact Grid + 5-Col Shelf & 2-Step Confirm)
   ================================================================ */

function renderClipboardShelfCard(card: HTMLElement, mod: ModuleStatus, fullPage: boolean) {
  const data = getModuleData<ClipboardShelfPayload>(mod);
  const clips = data?.clips ?? [];
  const shelf = data?.shelf ?? [];

  if (!fullPage) {
    card.classList.add("compact-card");
    const itemsHtml =
      clips.length === 0
        ? `<div class="muted">暂无剪贴板记录 · 拖入文件可暂存</div>`
        : `<div class="dev-list">${clips
            .slice(0, 3)
            .map(
              (c) => `<div class="clip-row" data-clip-copy="${c.id}" title="点击复制">
                ${icon(c.kind === "image" ? "image" : "fileText", 11)}
                <div class="clip-preview">${escapeHtml(c.preview)}</div>
              </div>`
            )
            .join("")}</div>`;
    card.innerHTML = `
      ${compactTitleBar(mod, "clipboard", "剪贴板与暂存架", `<span class="np-tag">${clips.length} / ${shelf.length}</span>`)}
      ${itemsHtml}
    `;
    bindCompactExpand(card);
    card.querySelectorAll<HTMLElement>("[data-clip-copy]").forEach((row) => {
      row.addEventListener("click", () => {
        const id = Number(row.dataset.clipCopy);
        void invoke("clipboard_copy_item", { id }).then(() => {
          capMascot.react("happy");
          headerMascot.react("happy");
        });
      });
    });
    return;
  }

  const existingSearch = card.querySelector<HTMLInputElement>("#clip-search-input");
  const keepFocus = existingSearch && document.activeElement === existingSearch;
  const selStart = existingSearch?.selectionStart ?? null;
  const searchVal = existingSearch ? existingSearch.value : data?.search_query ?? "";

  const now = Date.now();
  const shelfConfirming = now < confirmClearShelfUntil;
  const clipsConfirming = now < confirmClearClipsUntil;
  const splitMode: ClipboardShelfLayout =
    state?.config.general.clipboard_shelf_layout ?? "vertical";

  const headerHtml = `
    <div class="card-title">
      <span class="card-title-left">
        ${icon("clipboard", 13)} <span>剪贴板与暂存架</span>
      </span>
      <div style="display:flex;gap:4px;align-items:center">
        ${clipToast ? `<span class="np-tag is-live">${escapeHtml(clipToast)}</span>` : ""}
        <input id="clip-search-input" class="np-input mini-input" style="width:126px" placeholder="搜索剪贴历史…" value="${escapeHtml(searchVal)}" />
      </div>
    </div>
  `;

  const isImageFile = (p: string) => /\.(png|jpe?g|webp|bmp|tiff?|gif|heic)$/i.test(p);
  const isPdfFile = (p: string) => /\.pdf$/i.test(p);
  const shelfFiles = shelf.filter((s) => !s.is_dir).map((s) => s.path);
  const shelfImages = shelfFiles.filter(isImageFile);

  const shelfBodyHtml =
    shelf.length === 0
      ? `<div class="shelf-drop-compact">
          ${icon("folder", 14)}
          <span>拖入文件到此暂存（仅记路径不复制）</span>
        </div>`
      : `<div class="shelf-grid-compact">${shelf
          .map(
            (s) => {
              const smartTag = !s.is_dir
                ? isPdfFile(s.path)
                  ? "摘要"
                  : isImageFile(s.path)
                    ? "OCR"
                    : ""
                : "";
              return `
            <div class="shelf-card${selectedShelfIds.has(s.id) ? " is-selected" : ""}" data-shelf-id="${s.id}" data-shelf-open="${escapeHtml(s.path)}" data-shelf-is-dir="${s.is_dir ? "1" : "0"}" title="${escapeHtml(s.path)}（Ctrl+点击多选，拖动主体复制拖出）">
              <span class="shelf-drag-handle" data-shelf-drag-handle="${s.id}" title="按住拖动排序（Esc 取消）">${icon("grip", 9)}</span>
              <span style="color:var(--np-accent)">${icon(s.is_dir ? "folder" : "file", 15)}</span>
              <div class="shelf-card-name">${escapeHtml(s.name)}</div>
              <div class="muted" style="font-size:8px">${s.is_dir ? "文件夹" : formatBytes(s.size_bytes)}</div>
              <div class="shelf-card-actions">
                ${smartTag ? `<button class="shelf-act-btn" data-shelf-smart="${escapeHtml(s.path)}" data-shelf-smart-name="${escapeHtml(s.name)}" title="本机${smartTag}">${smartTag}</button>` : ""}
                <button class="shelf-act-btn" data-shelf-reveal="${escapeHtml(s.path)}" title="在文件夹中显示">${icon("externalLink", 8)}</button>
                <button class="shelf-act-btn" data-shelf-copy="${escapeHtml(s.path)}" title="复制路径">${icon("copy", 8)}</button>
                <button class="shelf-act-btn" data-shelf-del="${s.id}" title="移除">${icon("close", 8)}</button>
              </div>
            </div>
          `;
            }
          )
          .join("")}</div>`;

  const clipsBodyHtml =
    clips.length === 0
      ? `<div class="muted np-well" style="flex:1;display:flex;align-items:center;justify-content:center;border-radius:4px">暂无剪贴板记录 — 复制文字或截图将自动保存</div>`
      : `<div class="clip-list">${clips
          .slice(0, 25)
          .map(
            (c) => `
            <div class="clip-row" data-clip-copy="${c.id}" title="${escapeHtml(c.text_content?.slice(0, 300) || c.preview)}">
              ${
                c.kind === "image" && c.image_data_url
                  ? `<img class="clip-thumb" src="${c.image_data_url}" alt="img" />`
                  : `<span style="color:var(--np-ink-muted);display:inline-flex">${icon(c.kind === "image" ? "image" : "fileText", 13)}</span>`
              }
              <div class="clip-preview">${escapeHtml(c.preview)}</div>
              <span class="muted np-mono" style="font-size:8.5px;flex-shrink:0">${formatRelativeTime(c.updated_at_ms)}</span>
              <div style="display:flex;gap:3px">
                ${c.kind === "image" ? `<button class="np-btn mini" data-clip-ocr="${c.id}" title="本机 OCR 提取文字" style="font-size:8.5px;padding:1px 4px">OCR</button>` : ""}
                <button class="np-btn mini${c.pinned ? " is-active" : ""}" data-clip-pin="${c.id}" title="${c.pinned ? "取消置顶" : "置顶"}">${icon("pin", 10)}</button>
                <button class="np-btn mini" data-clip-del="${c.id}" title="删除">${icon("close", 10)}</button>
              </div>
            </div>
          `
          )
          .join("")}</div>`;

  const shelfToolsHtml =
    shelfFiles.length > 0
      ? `<div style="display:flex;gap:3px;align-items:center;flex-wrap:wrap">
          ${shelfToolBusy ? `<span class="muted" style="font-size:9px">处理中…</span>` : `
          <button class="np-btn mini" data-shelf-tool="zip" style="padding:1px 5px;font-size:9px" title="打包所有暂存文件到下载/汉堡导出">ZIP</button>
          ${shelfImages.length >= 1 ? `<button class="np-btn mini" data-shelf-tool="compress" style="padding:1px 5px;font-size:9px" title="转为高压缩 JPG">压缩</button><button class="np-btn mini" data-shelf-tool="half" style="padding:1px 5px;font-size:9px" title="尺寸缩小 50%">缩小</button>` : ""}
          ${shelfImages.length >= 2 ? `<button class="np-btn mini" data-shelf-tool="join" style="padding:1px 5px;font-size:9px" title="多图纵向拼接长图">拼长图</button>` : ""}
          `}
        </div>`
      : "";

  const smartPreviewHtml = shelfSmartResult
    ? `<div class="np-well" style="margin-top:6px;padding:6px 8px;border-radius:6px;display:flex;flex-direction:column;gap:4px">
        <div style="display:flex;align-items:center;justify-content:space-between;gap:6px">
          <span style="font-size:10px;font-weight:600;color:var(--np-accent)">
            ${shelfSmartResult.kind === "pdf_summary" ? `PDF 摘要${shelfSmartResult.pages ? ` (${shelfSmartResult.pages}页)` : ""}` : "OCR 识别结果"}${shelfSmartResult.sourceName ? ` · ${escapeHtml(shelfSmartResult.sourceName)}` : ""}
          </span>
          <div style="display:flex;gap:4px">
            <button id="btn-smart-copy" class="np-btn mini" style="padding:1px 6px;font-size:9px">复制</button>
            <button id="btn-smart-close" class="np-btn mini" style="padding:1px 5px;font-size:9px">${icon("close", 9)}</button>
          </div>
        </div>
        <div style="font-size:10px;line-height:1.4;max-height:74px;overflow-y:auto;white-space:pre-wrap;word-break:break-word;user-select:text">${escapeHtml(shelfSmartResult.text)}</div>
      </div>`
    : "";

  const bodyHtml = `
    <div class="clip-shelf-split is-${splitMode}">
      <div class="shelf-pane">
        <div class="pane-head">
          <span>${icon("folder", 10)} 暂存架 (${shelf.length})</span>
          <div style="display:flex;gap:4px;align-items:center">
            ${shelfToolsHtml}
            ${shelf.length > 0 ? `<button id="btn-clear-shelf" class="np-btn mini${shelfConfirming ? " is-danger" : ""}" style="padding:1px 5px;font-size:9px">${shelfConfirming ? "确认清空?" : "清空"}</button>` : ""}
          </div>
        </div>
        ${shelfBodyHtml}
      </div>
      <div class="clip-pane">
        <div class="pane-head">
          <span>${icon("clipboard", 10)} 剪贴板 (${clips.length})</span>
          ${clips.length > 0 ? `<button id="btn-clear-clips" class="np-btn mini${clipsConfirming ? " is-danger" : ""}" style="padding:1px 5px;font-size:9px">${clipsConfirming ? "确认清空?" : "清空"}</button>` : ""}
        </div>
        ${clipsBodyHtml}
      </div>
    </div>
    ${smartPreviewHtml}
  `;

  card.innerHTML = `${headerHtml}${bodyHtml}`;

  const searchInput = card.querySelector<HTMLInputElement>("#clip-search-input");
  if (keepFocus && searchInput) {
    searchInput.focus();
    if (selStart !== null) {
      searchInput.setSelectionRange(selStart, selStart);
    }
  }
  searchInput?.addEventListener("input", () => {
    void invoke("clipboard_search", { query: searchInput.value });
  });

  card.querySelector("#btn-clear-clips")?.addEventListener("click", () => {
    if (Date.now() < confirmClearClipsUntil) {
      confirmClearClipsUntil = 0;
      void invoke("clipboard_clear_recent");
    } else {
      confirmClearClipsUntil = Date.now() + 3000;
      renderClipboardShelfCard(card, mod, true);
      window.setTimeout(() => {
        if (Date.now() >= confirmClearClipsUntil && confirmClearClipsUntil > 0) {
          confirmClearClipsUntil = 0;
          renderClipboardShelfCard(card, mod, true);
        }
      }, 3100);
    }
  });

  card.querySelector("#btn-clear-shelf")?.addEventListener("click", () => {
    if (Date.now() < confirmClearShelfUntil) {
      confirmClearShelfUntil = 0;
      void invoke("shelf_clear_all");
    } else {
      confirmClearShelfUntil = Date.now() + 3000;
      renderClipboardShelfCard(card, mod, true);
      window.setTimeout(() => {
        if (Date.now() >= confirmClearShelfUntil && confirmClearShelfUntil > 0) {
          confirmClearShelfUntil = 0;
          renderClipboardShelfCard(card, mod, true);
        }
      }, 3100);
    }
  });

  card.querySelectorAll<HTMLElement>("[data-clip-copy]").forEach((row) => {
    row.addEventListener("click", (e) => {
      if ((e.target as HTMLElement).closest("button")) return;
      const id = Number(row.dataset.clipCopy);
      void invoke("clipboard_copy_item", { id }).then(() => {
        capMascot.react("happy");
        headerMascot.react("happy");
        clipToast = "COPIED";
        renderClipboardShelfCard(card, mod, true);
        window.setTimeout(() => {
          clipToast = "";
          renderClipboardShelfCard(card, mod, true);
        }, 1200);
      });
    });
  });

  card.querySelectorAll<HTMLButtonElement>("[data-clip-pin]").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      void invoke("clipboard_toggle_pin", { id: Number(btn.dataset.clipPin) });
    });
  });

  card.querySelectorAll<HTMLButtonElement>("[data-clip-del]").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      void invoke("clipboard_delete_item", { id: Number(btn.dataset.clipDel) });
    });
  });

  // Prune stale selected IDs when shelf updates.
  const validShelfIds = new Set(shelf.map((s) => s.id));
  for (const id of Array.from(selectedShelfIds)) {
    if (!validShelfIds.has(id)) selectedShelfIds.delete(id);
  }

  let suppressShelfClick = false;
  card.querySelectorAll<HTMLElement>("[data-shelf-open]").forEach((tile) => {
    tile.addEventListener("click", (e) => {
      if ((e.target as HTMLElement).closest("button, .shelf-drag-handle")) return;
      if (suppressShelfClick) {
        suppressShelfClick = false;
        return;
      }
      const sid = Number(tile.dataset.shelfId);
      if ((e.ctrlKey || e.metaKey || e.shiftKey) && Number.isFinite(sid)) {
        e.stopPropagation();
        if (selectedShelfIds.has(sid)) selectedShelfIds.delete(sid);
        else selectedShelfIds.add(sid);
        tile.classList.toggle("is-selected", selectedShelfIds.has(sid));
        return;
      }
      const path = tile.dataset.shelfOpen;
      if (path) void invoke("shelf_open_item", { path });
    });

    // Drag card body (>6px) to copy-drag selected files (in shelf order) or single file to external apps.
    tile.addEventListener("pointerdown", (startEv) => {
      if (startEv.button !== 0) return;
      if ((startEv.target as HTMLElement).closest("button, .shelf-drag-handle")) return;
      const sid = Number(tile.dataset.shelfId);
      const startX = startEv.clientX;
      const startY = startEv.clientY;
      let launched = false;

      const stopListen = () => {
        window.removeEventListener("pointermove", onBodyMove);
        window.removeEventListener("pointerup", stopListen);
        window.removeEventListener("pointercancel", stopListen);
      };

      const onBodyMove = (mv: PointerEvent) => {
        if (launched) return;
        if (Math.hypot(mv.clientX - startX, mv.clientY - startY) < 6) return;
        launched = true;
        suppressShelfClick = true;
        stopListen();
        const orderedCards = Array.from(
          card.querySelectorAll<HTMLElement>(".shelf-card[data-shelf-id]")
        );
        const dragPaths =
          selectedShelfIds.has(sid) && selectedShelfIds.size > 0
            ? orderedCards
                .filter((el) => selectedShelfIds.has(Number(el.dataset.shelfId)))
                .map((el) => el.dataset.shelfOpen || "")
                .filter(Boolean)
            : [tile.dataset.shelfOpen || ""].filter(Boolean);
        if (dragPaths.length > 0) {
          void invoke("shelf_start_drag", { paths: dragPaths });
        }
      };

      window.addEventListener("pointermove", onBodyMove);
      window.addEventListener("pointerup", stopListen);
      window.addEventListener("pointercancel", stopListen);
    });
  });

  // Pointer drag-to-reorder on shelf card handles (nearest-card snapping, edge scroll, Esc/blur cancel)
  const shelfGrid = card.querySelector<HTMLElement>(".shelf-grid-compact");
  if (shelfGrid) {
    shelfGrid.querySelectorAll<HTMLElement>("[data-shelf-drag-handle]").forEach((handle) => {
      handle.addEventListener("pointerdown", (startEv) => {
        if (startEv.button !== 0) return;
        startEv.preventDefault();
        startEv.stopPropagation();
        const srcCard = handle.closest<HTMLElement>(".shelf-card[data-shelf-id]");
        if (!srcCard) return;
        const srcId = Number(srcCard.dataset.shelfId);
        if (!Number.isFinite(srcId)) return;

        let targetCard: HTMLElement | null = null;
        let autoScrollRaf = 0;
        let lastClientX = startEv.clientX;
        let lastClientY = startEv.clientY;
        srcCard.classList.add("is-dragging");

        const clearTarget = () => {
          if (targetCard) {
            targetCard.classList.remove("is-drop-target");
            targetCard = null;
          }
        };

        const pickNearestCard = (x: number, y: number): HTMLElement | null => {
          const el = document.elementFromPoint(x, y);
          const direct = el?.closest<HTMLElement>(".shelf-card[data-shelf-id]") ?? null;
          if (direct && shelfGrid.contains(direct)) {
            return direct === srcCard ? null : direct;
          }
          const gridRect = shelfGrid.getBoundingClientRect();
          if (
            x < gridRect.left - 24 ||
            x > gridRect.right + 24 ||
            y < gridRect.top - 24 ||
            y > gridRect.bottom + 24
          ) {
            return null;
          }
          let best: HTMLElement | null = null;
          let bestDist = Infinity;
          shelfGrid.querySelectorAll<HTMLElement>(".shelf-card[data-shelf-id]").forEach((cand) => {
            if (cand === srcCard) return;
            const r = cand.getBoundingClientRect();
            const dist = Math.hypot(x - (r.left + r.width / 2), y - (r.top + r.height / 2));
            if (dist < bestDist) {
              bestDist = dist;
              best = cand;
            }
          });
          return best;
        };

        const runEdgeScroll = () => {
          const r = shelfGrid.getBoundingClientRect();
          const edge = 24;
          if (lastClientY < r.top + edge) shelfGrid.scrollTop -= 6;
          else if (lastClientY > r.bottom - edge) shelfGrid.scrollTop += 6;
          if (lastClientX < r.left + edge) shelfGrid.scrollLeft -= 6;
          else if (lastClientX > r.right - edge) shelfGrid.scrollLeft += 6;
          autoScrollRaf = requestAnimationFrame(runEdgeScroll);
        };
        autoScrollRaf = requestAnimationFrame(runEdgeScroll);

        const cleanup = () => {
          cancelAnimationFrame(autoScrollRaf);
          srcCard.classList.remove("is-dragging");
          clearTarget();
          window.removeEventListener("pointermove", onMove);
          window.removeEventListener("pointerup", onUp);
          window.removeEventListener("pointercancel", onCancel);
          window.removeEventListener("keydown", onKey);
          window.removeEventListener("blur", onCancel);
        };

        const onMove = (mv: PointerEvent) => {
          lastClientX = mv.clientX;
          lastClientY = mv.clientY;
          const candidate = pickNearestCard(mv.clientX, mv.clientY);
          if (candidate === targetCard) return;
          clearTarget();
          if (candidate) {
            targetCard = candidate;
            targetCard.classList.add("is-drop-target");
          }
        };

        const onCancel = () => {
          cleanup();
        };

        const onKey = (ke: KeyboardEvent) => {
          if (ke.key === "Escape") {
            cleanup();
          }
        };

        const onUp = (up: PointerEvent) => {
          const gridRect = shelfGrid.getBoundingClientRect();
          const insideGrid =
            up.clientX >= gridRect.left - 24 &&
            up.clientX <= gridRect.right + 24 &&
            up.clientY >= gridRect.top - 24 &&
            up.clientY <= gridRect.bottom + 24;
          const destCard = targetCard ?? (insideGrid ? pickNearestCard(up.clientX, up.clientY) : null);
          cleanup();
          if (!insideGrid || !destCard) return;
          const cardsArr = Array.from(shelfGrid.querySelectorAll<HTMLElement>(".shelf-card[data-shelf-id]"));
          const ids = cardsArr.map((el) => Number(el.dataset.shelfId)).filter((n) => Number.isFinite(n));
          const fromIdx = ids.indexOf(srcId);
          const toId = Number(destCard.dataset.shelfId);
          const toIdx = ids.indexOf(toId);
          if (fromIdx < 0 || toIdx < 0 || fromIdx === toIdx) return;
          ids.splice(fromIdx, 1);
          ids.splice(toIdx, 0, srcId);
          void invoke("shelf_reorder", { ids });
        };

        window.addEventListener("pointermove", onMove);
        window.addEventListener("pointerup", onUp);
        window.addEventListener("pointercancel", onCancel);
        window.addEventListener("keydown", onKey);
        window.addEventListener("blur", onCancel);
      });
    });
  }

  card.querySelectorAll<HTMLButtonElement>("[data-shelf-reveal]").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      const path = btn.dataset.shelfReveal;
      if (path) void invoke("shelf_reveal_item", { path });
    });
  });

  card.querySelectorAll<HTMLButtonElement>("[data-shelf-copy]").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      const path = btn.dataset.shelfCopy;
      if (path) {
        void navigator.clipboard.writeText(path).then(() => {
          clipToast = "PATH COPIED";
          renderClipboardShelfCard(card, mod, true);
          window.setTimeout(() => {
            clipToast = "";
            renderClipboardShelfCard(card, mod, true);
          }, 1200);
        });
      }
    });
  });

  card.querySelectorAll<HTMLButtonElement>("[data-shelf-del]").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      void invoke("shelf_remove_item", { id: Number(btn.dataset.shelfDel) });
    });
  });

  const showClipToast = (msg: string) => {
    clipToast = msg;
    renderClipboardShelfCard(card, mod, true);
    window.setTimeout(() => {
      if (clipToast === msg) {
        clipToast = "";
        renderClipboardShelfCard(card, mod, true);
      }
    }, 2000);
  };

  card.querySelectorAll<HTMLButtonElement>("[data-clip-ocr]").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      const id = Number(btn.dataset.clipOcr);
      shelfToolBusy = true;
      renderClipboardShelfCard(card, mod, true);
      void invoke<{ kind: string; text: string; lines: string[]; pages?: number | null }>(
        "clipboard_ocr_item",
        { id }
      )
        .then((res) => {
          shelfToolBusy = false;
          shelfSmartResult = { ...res, sourceName: "剪贴板截图" };
          capMascot.react("happy");
          headerMascot.react("happy");
          showClipToast("OCR 已复制");
        })
        .catch((err) => {
          shelfToolBusy = false;
          showClipToast(String(err).slice(0, 24));
        });
    });
  });

  card.querySelectorAll<HTMLButtonElement>("[data-shelf-smart]").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      const path = btn.dataset.shelfSmart;
      const sourceName = btn.dataset.shelfSmartName ?? "";
      if (!path) return;
      shelfToolBusy = true;
      renderClipboardShelfCard(card, mod, true);
      void invoke<{ kind: string; text: string; lines: string[]; pages?: number | null }>(
        "shelf_smart_read",
        { path, copyToClipboard: false }
      )
        .then((res) => {
          shelfToolBusy = false;
          shelfSmartResult = { ...res, sourceName };
          capMascot.react("happy");
          headerMascot.react("happy");
          renderClipboardShelfCard(card, mod, true);
        })
        .catch((err) => {
          shelfToolBusy = false;
          showClipToast(String(err).slice(0, 24));
        });
    });
  });

  card.querySelectorAll<HTMLButtonElement>("[data-shelf-tool]").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      const op = btn.dataset.shelfTool;
      if (!op) return;
      const paths = op === "zip" ? shelfFiles : shelfImages;
      if (paths.length === 0) return;
      shelfToolBusy = true;
      renderClipboardShelfCard(card, mod, true);
      void invoke<string[]>("shelf_batch_tool", { op, paths })
        .then((out) => {
          shelfToolBusy = false;
          capMascot.react("happy");
          headerMascot.react("happy");
          showClipToast(`已导出 ${out.length} 个文件`);
        })
        .catch((err) => {
          shelfToolBusy = false;
          showClipToast(String(err).slice(0, 24));
        });
    });
  });

  card.querySelector("#btn-smart-copy")?.addEventListener("click", () => {
    if (!shelfSmartResult?.text) return;
    void navigator.clipboard.writeText(shelfSmartResult.text).then(() => {
      showClipToast("RESULT COPIED");
    });
  });

  card.querySelector("#btn-smart-close")?.addEventListener("click", () => {
    shelfSmartResult = null;
    renderClipboardShelfCard(card, mod, true);
  });
}

/* ================================================================
   8. AI QUOTA CARD (Daozai Parity: 18 Providers + Capsule Rings)
   ================================================================ */

function formatAiResetTime(tsSec?: number | null): string {
  if (!tsSec || tsSec <= 0) return "重置时间未知";
  const nowSec = Math.floor(Date.now() / 1000);
  if (tsSec <= nowSec) return "等待刷新";
  const d = new Date(tsSec * 1000);
  const now = new Date();
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  if (
    d.getFullYear() === now.getFullYear() &&
    d.getMonth() === now.getMonth() &&
    d.getDate() === now.getDate()
  ) {
    return `今天 ${hh}:${mm} 重置`;
  }
  if (d.getFullYear() === now.getFullYear()) {
    return `${d.getMonth() + 1}月${d.getDate()}日 ${hh}:${mm} 重置`;
  }
  return `${d.getFullYear()}/${d.getMonth() + 1}/${d.getDate()} ${hh}:${mm} 重置`;
}

function formatAiShortNum(n: number, decimals?: number | null): string {
  if (!Number.isFinite(n)) return "--";
  if (typeof decimals === "number" && decimals >= 0 && decimals <= 4) {
    return n.toFixed(decimals);
  }
  if (Math.abs(n) >= 10000) return `${(n / 1000).toFixed(1)}k`;
  if (Math.abs(n) >= 1000) return `${(n / 1000).toFixed(2)}k`;
  if (Math.abs(n) >= 100) return n.toFixed(0);
  if (Math.abs(n) >= 10) return n.toFixed(1);
  return n.toFixed(2);
}

function currencySymbol(unit: string): string {
  const u = unit.toUpperCase();
  if (u === "CNY" || u === "RMB") return "¥";
  if (u === "USD") return "$";
  return "";
}

interface AiQuotaPace {
  label: "极快" | "偏快" | "正常" | "宽裕";
  cls: "is-fast" | "is-warn" | "is-normal" | "is-ample";
  tip: string;
}

function calcAiQuotaPace(w: AiQuotaWindowDto): AiQuotaPace | null {
  const totalSec = w.seconds ?? 0;
  const resetSec = w.reset ?? 0;
  if (totalSec <= 0 || resetSec <= 0) return null;

  const nowSec = Math.floor(Date.now() / 1000);
  const leftSec = resetSec - nowSec;
  if (leftSec <= 0) return null;

  const clampedLeft = Math.min(totalSec, leftSec);
  const elapsedRatio = (totalSec - clampedLeft) / totalSec;
  const remainingPct = Math.max(0, Math.min(100, w.remaining));
  const usedRatio = (100 - remainingPct) / 100;
  const expectedRemainingPct = (clampedLeft / totalSec) * 100;

  if (remainingPct <= 0) {
    return {
      label: "极快",
      cls: "is-fast",
      tip: `本周期额度已耗尽，距重置还有 ${formatDurationShort(Math.ceil(leftSec / 60))}`,
    };
  }

  if (usedRatio <= 0.01) {
    return {
      label: "宽裕",
      cls: "is-ample",
      tip: `时间已过 ${Math.round(elapsedRatio * 100)}%，额度仅消耗 ${Math.round(usedRatio * 100)}%`,
    };
  }

  // 窗口刚开启前 5% 用 0.05 作为平滑分母，避免刚重置几分钟就因极小波动误报极快
  const effectiveElapsed = Math.max(elapsedRatio, 0.05);
  const pace = usedRatio / effectiveElapsed;
  const deltaPct = remainingPct - expectedRemainingPct;
  const tip = `消耗速率 ${pace.toFixed(1)}x（时间已过 ${Math.round(elapsedRatio * 100)}%，已用 ${Math.round(usedRatio * 100)}%）`;

  if (pace >= 1.5 || (deltaPct <= -25 && pace >= 1.25)) {
    return { label: "极快", cls: "is-fast", tip };
  }
  if (pace >= 1.18 || (deltaPct <= -12 && pace >= 1.08)) {
    return { label: "偏快", cls: "is-warn", tip };
  }
  if (pace >= 0.72) {
    return { label: "正常", cls: "is-normal", tip };
  }
  return { label: "宽裕", cls: "is-ample", tip };
}

function renderAiPaceTag(w: AiQuotaWindowDto): string {
  const pace = calcAiQuotaPace(w);
  if (!pace) return "";
  return `<span class="ai-pace-tag ${pace.cls}" title="${escapeHtml(pace.tip)}">${pace.label}</span>`;
}

function pickRingWindows(acc: AiQuotaAccountDto): AiQuotaWindowDto[] {
  const snap = acc.snapshot;
  if (!snap) return [];
  const list = [...(snap.windows ?? [])];
  if (list.length === 0) return [];
  if (acc.provider === "antigravity" || acc.provider === "doubao" || list.length > 2) {
    list.sort((a, b) => a.remaining - b.remaining);
    return list.slice(0, 2);
  }
  list.sort((a, b) => (a.seconds ?? 9e9) - (b.seconds ?? 9e9));
  return list.slice(0, 2);
}

function buildAiConcentricRingSvg(
  windows: AiQuotaWindowDto[],
  size: number,
  color: string,
  centerHtml: string,
  stroke = 3.5
): string {
  const cx = size / 2;
  const cy = size / 2;
  const w0 = windows[0];
  const w1 = windows[1];
  const r0 = (size - stroke * 1.6) / 2;
  const c0 = 2 * Math.PI * r0;
  const pct0 = w0 ? Math.max(0, Math.min(100, w0.remaining)) : 0;
  const fill0 = (pct0 / 100) * c0;

  let innerSvg = "";
  if (w1) {
    const r1 = r0 - stroke * 1.7;
    const c1 = 2 * Math.PI * r1;
    const pct1 = Math.max(0, Math.min(100, w1.remaining));
    const fill1 = (pct1 / 100) * c1;
    const col1 = `color-mix(in srgb, ${color} 58%, #ffffff)`;
    innerSvg = `
      <circle cx="${cx}" cy="${cy}" r="${r1}" fill="none" stroke="var(--np-gauge-track)" stroke-width="${(stroke * 0.85).toFixed(2)}" />
      <circle cx="${cx}" cy="${cy}" r="${r1}" fill="none" stroke="${col1}" stroke-width="${(stroke * 0.85).toFixed(2)}"
        stroke-dasharray="${fill1.toFixed(2)} ${c1.toFixed(2)}" stroke-linecap="round" transform="rotate(-90 ${cx} ${cy})" />
    `;
  }

  return `<div class="ai-ring-box" style="width:${size}px;height:${size}px">
    <svg width="${size}" height="${size}" viewBox="0 0 ${size} ${size}" style="display:block">
      <circle cx="${cx}" cy="${cy}" r="${r0}" fill="none" stroke="var(--np-gauge-track)" stroke-width="${stroke}" />
      <circle cx="${cx}" cy="${cy}" r="${r0}" fill="none" stroke="${color}" stroke-width="${stroke}"
        stroke-dasharray="${fill0.toFixed(2)} ${c0.toFixed(2)}" stroke-linecap="round" transform="rotate(-90 ${cx} ${cy})" />
      ${innerSvg}
    </svg>
    <div class="ai-ring-center">${centerHtml}</div>
  </div>`;
}

function buildAiSummaryValue(
  acc: AiQuotaAccountDto,
  decimals?: number | null
): { text: string; isBalance: boolean } {
  const meta = getAiProviderMeta(acc.provider);
  const snap = acc.snapshot;
  if (!snap) return { text: acc.refreshing ? "…" : "--", isBalance: meta.isBalance };
  if (snap.wallet?.balances?.length) {
    const b = snap.wallet.balances[0];
    return { text: `${currencySymbol(b.currency)}${formatAiShortNum(b.total, decimals)}`, isBalance: true };
  }
  if (snap.credits) {
    return { text: formatAiShortNum(snap.credits.remaining, decimals), isBalance: true };
  }
  if (snap.relay?.amounts?.length) {
    const a = snap.relay.amounts[0];
    if (a.unlimited) return { text: "∞", isBalance: true };
    if (a.remaining !== null && a.remaining !== undefined) {
      const sym = currencySymbol(a.unit);
      return { text: `${sym}${formatAiShortNum(a.remaining, decimals)}`, isBalance: true };
    }
  }
  if (snap.windows?.length) {
    const w = pickRingWindows(acc)[0];
    if (w?.amount) {
      return { text: `${Math.round(w.amount.remaining)}`, isBalance: false };
    }
    return { text: `${Math.round(w.remaining)}%`, isBalance: false };
  }
  return { text: "--", isBalance: meta.isBalance };
}

function buildAiCapsuleItemHtml(
  acc: AiQuotaAccountDto,
  isSide: boolean,
  decimals?: number | null
): string {
  const meta = getAiProviderMeta(acc.provider);
  const col = aiAccentColor(acc.provider, acc.accent);
  const stale = acc.status === "error" || acc.status === "needs_auth" || Boolean(acc.snapshot?.stale);
  const dot = stale ? `<span class="cap-ai-stale-dot"></span>` : "";
  const sum = buildAiSummaryValue(acc, decimals);
  const tip = `${meta.name} · ${acc.alias}\n${sum.text}${acc.error ? `\n${acc.error}` : ""}`;

  if (sum.isBalance || (!acc.snapshot?.windows?.length && meta.isBalance)) {
    return `<span class="cap-ai-item" data-cap-ai-acc="${escapeHtml(acc.id)}" title="${escapeHtml(tip)}">
      <span class="cap-ai-bal" style="border-color:${col}55">
        <span style="color:${col};display:inline-flex">${aiProviderIcon(acc.provider, acc.relay_icon, 10)}</span>
        <span>${escapeHtml(isSide ? sum.text.slice(0, 4) : sum.text)}</span>
      </span>${dot}
    </span>`;
  }

  const wins = pickRingWindows(acc);
  const ringSvg = buildAiConcentricRingSvg(
    wins,
    isSide ? 20 : 22,
    col,
    `<span class="cap-ai-ring-ic" style="color:${col}">${aiProviderIcon(acc.provider, acc.relay_icon, 10)}</span>`,
    2.2
  );
  const kiroExtra =
    acc.provider === "kiro" && !isSide && wins[0]?.amount
      ? `<span style="font-size:9.5px;font-weight:700;color:var(--np-ink-strong)">${Math.round(wins[0].amount.remaining)}</span>`
      : "";
  return `<span class="cap-ai-item" data-cap-ai-acc="${escapeHtml(acc.id)}" title="${escapeHtml(tip)}">
    <span class="cap-ai-ring-box" style="width:${isSide ? 20 : 22}px;height:${isSide ? 20 : 22}px">${ringSvg}</span>${kiroExtra}${dot}
  </span>`;
}

function renderAiQuotaCard(card: HTMLElement, mod: ModuleStatus, fullPage: boolean) {
  const payload = getModuleData<AiQuotaPayload>(mod);
  const accounts = payload?.accounts ?? [];
  const enabledAccs = accounts.filter((a) => a.enabled);
  const list = enabledAccs.length > 0 ? enabledAccs : accounts;
  const activeAcc =
    list.find((a) => a.id === payload?.selected_id) ?? list[0] ?? null;

  if (!fullPage) {
    if (!activeAcc) {
      card.innerHTML = `
        ${compactTitleBar(mod, "spark", "AI 额度", `<span class="muted">未配置</span>`)}
        <div class="muted" style="padding:6px 0">前往设置添加 AI 账号或一键识别本机凭证</div>
      `;
      bindCompactExpand(card);
      return;
    }
    const meta = getAiProviderMeta(activeAcc.provider);
    const col = aiAccentColor(activeAcc.provider, activeAcc.accent);
    const sum = buildAiSummaryValue(activeAcc, payload?.balance_decimals);
    const wins = pickRingWindows(activeAcc);
    const winHtml =
      wins.length > 0
        ? wins
            .map(
              (w) => `<div class="row-between" style="font-size:10px">
                <span class="muted">${escapeHtml(w.label)}</span>
                <strong class="np-mono">${w.amount ? `${Math.round(w.amount.remaining)}/${Math.round(w.amount.limit)}` : `${Math.round(w.remaining)}%`}</strong>
              </div>`
            )
            .join("")
        : `<div class="row-between" style="font-size:10px"><span class="muted">${escapeHtml(activeAcc.snapshot?.plan || meta.name)}</span><strong class="np-mono">${escapeHtml(sum.text)}</strong></div>`;

    card.innerHTML = `
      ${compactTitleBar(mod, "spark", "AI 额度", `<span class="np-mono" style="color:${col};font-weight:700">${escapeHtml(sum.text)}</span>`)}
      <div style="display:flex;align-items:center;gap:6px;margin-bottom:2px">
        <span style="color:${col};display:inline-flex">${aiProviderIcon(activeAcc.provider, activeAcc.relay_icon, 13)}</span>
        <span style="font-size:11px;font-weight:700;color:var(--np-ink-strong);overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${escapeHtml(activeAcc.alias)}</span>
      </div>
      <div style="display:flex;flex-direction:column;gap:2px">${winHtml}</div>
    `;
    bindCompactExpand(card);
    return;
  }

  // Full page mode
  if (list.length === 0) {
    card.innerHTML = `
      <div class="card-title">
        <span class="card-title-left">${icon("spark", 13)} <span>AI 额度监控</span><span class="card-code">SYS-AI</span></span>
      </div>
      <div class="empty-state" style="padding:14px">
        <div class="muted">尚未添加任何 AI 账号（支持本机 Codex / Claude / Kimi / Kiro / Antigravity / DeepSeek / 中转站等）</div>
        <button id="btn-ai-open-settings" class="np-btn is-primary">${icon("settings", 12)} 前往配置 AI 账号</button>
      </div>
    `;
    card.querySelector("#btn-ai-open-settings")?.addEventListener("click", () => {
      pinnedOpen = false;
      updateHeaderButtonIcons();
      void invoke("open_onboarding", { step: 2, section: "ai-quota" });
    });
    return;
  }

  const acc = activeAcc!;
  const meta = getAiProviderMeta(acc.provider);
  const col = aiAccentColor(acc.provider, acc.accent);
  const snap = acc.snapshot;
  const tabsHtml = list
    .slice(0, 8)
    .map((a) => {
      const ac = aiAccentColor(a.provider, a.accent);
      const active = a.id === acc.id;
      return `<button class="ai-acc-tab${active ? " is-active" : ""}" data-ai-sel="${escapeHtml(a.id)}" style="--ai-col:${ac}">
        <span style="color:${ac};display:inline-flex">${aiProviderIcon(a.provider, a.relay_icon, 11)}</span>
        <span>${escapeHtml(a.alias)}</span>
      </button>`;
    })
    .join("");

  let bodyHtml = "";
  if (!snap) {
    bodyHtml = `
      <div class="ai-main-body" style="justify-content:center;flex-direction:column;gap:6px">
        <div style="color:${col}">${aiProviderIcon(acc.provider, acc.relay_icon, 26)}</div>
        <div style="font-weight:700;font-size:12px">${escapeHtml(meta.name)} · ${escapeHtml(acc.alias)}</div>
        <div class="muted">${acc.refreshing ? "正在拉取最新额度…" : escapeHtml(acc.error || "等待刷新")}</div>
      </div>
    `;
  } else if (snap.wallet) {
    const primary = snap.wallet.balances[0];
    const secondary = snap.wallet.balances[1];
    bodyHtml = `
      <div class="ai-main-body${aiDetailExpanded ? " is-detail-open" : ""}">
        <div class="ai-ring-col">
          <div style="width:56px;height:56px;border-radius:14px;background:${col}18;border:1px solid ${col}44;display:flex;align-items:center;justify-content:center;color:${col}">
            ${aiProviderIcon(acc.provider, acc.relay_icon, 28)}
          </div>
          <span class="ai-ring-urgent">${snap.wallet.available ? "账户可用" : "余额受限"}</span>
        </div>
        <div class="ai-info-col">
          <div class="row-between">
            <span style="font-size:11px;font-weight:700;color:var(--np-ink-subtle)">${escapeHtml(meta.name)} · 可用余额</span>
            ${secondary ? `<span class="np-mono muted">${currencySymbol(secondary.currency)}${secondary.total.toFixed(2)} ${escapeHtml(secondary.currency)}</span>` : ""}
          </div>
          <div class="ai-bal-hero">${primary ? `${currencySymbol(primary.currency)}${primary.total.toFixed(2)}` : "--"} <span class="muted" style="font-size:11px">${escapeHtml(primary?.currency ?? "")}</span></div>
          <div class="ai-bal-subgrid">
            <div class="ai-bal-box"><span class="muted">充值余额</span><strong class="np-mono">${primary ? primary.topped_up.toFixed(2) : "--"}</strong></div>
            <div class="ai-bal-box"><span class="muted">赠送余额</span><strong class="np-mono">${primary ? primary.granted.toFixed(2) : "--"}</strong></div>
          </div>
        </div>
      </div>
    `;
  } else if (snap.credits) {
    const pkgs = snap.credits.packages ?? [];
    bodyHtml = `
      <div class="ai-main-body${aiDetailExpanded ? " is-detail-open" : ""}">
        <div class="ai-ring-col">
          <div style="width:56px;height:56px;border-radius:14px;background:${col}18;border:1px solid ${col}44;display:flex;align-items:center;justify-content:center;color:${col}">
            ${aiProviderIcon(acc.provider, acc.relay_icon, 28)}
          </div>
          <span class="ai-ring-urgent">${escapeHtml(snap.plan)}</span>
        </div>
        <div class="ai-info-col">
          <span style="font-size:11px;font-weight:700;color:var(--np-ink-subtle)">${escapeHtml(meta.name)} · 可用积分</span>
          <div class="ai-bal-hero">${formatAiShortNum(snap.credits.remaining)} <span class="muted" style="font-size:11px">Credits</span></div>
          <div style="display:flex;flex-direction:column;gap:3px">
            ${
              pkgs.length > 0
                ? pkgs
                    .slice(0, 2)
                    .map(
                      ([name, cap]) => `<div class="ai-win-row"><span class="ai-win-lbl">${escapeHtml(name)}</span><span class="ai-win-val">${formatAiShortNum(cap)}</span></div>`
                    )
                    .join("")
                : `<div class="muted">暂无分项积分包明细</div>`
            }
          </div>
        </div>
      </div>
    `;
  } else if (snap.relay && snap.windows.length === 0) {
    const amts = snap.relay.amounts ?? [];
    const primary = amts[0];
    const balDec = payload?.balance_decimals;
    const heroText = primary
      ? primary.unlimited
        ? "无限配额"
        : primary.remaining !== null && primary.remaining !== undefined
          ? `${currencySymbol(primary.unit)}${formatAiShortNum(primary.remaining, balDec)} ${currencySymbol(primary.unit) ? "" : primary.unit}`
          : "--"
      : "--";
    bodyHtml = `
      <div class="ai-main-body${aiDetailExpanded ? " is-detail-open" : ""}">
        <div class="ai-ring-col">
          <div style="width:56px;height:56px;border-radius:14px;background:${col}18;border:1px solid ${col}44;display:flex;align-items:center;justify-content:center;color:${col}">
            ${aiProviderIcon(acc.provider, acc.relay_icon, 28)}
          </div>
          <span class="ai-ring-urgent">${escapeHtml(snap.relay.source)}</span>
        </div>
        <div class="ai-info-col">
          <div class="row-between">
            <span style="font-size:11px;font-weight:700;color:var(--np-ink-subtle)">${escapeHtml(meta.name)} · ${escapeHtml(acc.alias)}</span>
            ${snap.relay.expires_at ? `<span class="muted">${escapeHtml(formatAiResetTime(snap.relay.expires_at).replace(" 重置", " 到期"))}</span>` : ""}
          </div>
          <div class="ai-bal-hero">${escapeHtml(heroText)}</div>
          <div style="display:flex;flex-direction:column;gap:3px">
            ${amts
              .slice(0, 2)
              .map((a) => {
                const valText = a.unlimited
                  ? "∞"
                  : a.total
                    ? `${formatAiShortNum(a.remaining ?? 0)} / ${formatAiShortNum(a.total)}`
                    : a.used !== null && a.used !== undefined
                      ? `已用 ${formatAiShortNum(a.used)}`
                      : formatAiShortNum(a.remaining ?? 0);
                return `<div class="ai-win-row"><span class="ai-win-lbl">${escapeHtml(a.label || a.unit)}</span><span class="ai-win-val">${escapeHtml(valText)}</span></div>`;
              })
              .join("")}
          </div>
        </div>
      </div>
    `;
  } else {
    // Ring Providers (Standard & Multi-window)
    const ringWins = pickRingWindows(acc);
    const allWins = [...(snap.windows ?? []), ...(snap.extra ?? [])];
    const hasExtra = allWins.length > 2 || (snap.kiro_pools?.length ?? 0) > 0 || Boolean(snap.antigravity);
    const singleMode = ringWins.length === 1 && acc.provider !== "kiro";
    const centerHtml = singleMode
      ? `<span class="ai-ring-pct">${Math.round(ringWins[0].remaining)}%</span>`
      : `<span style="color:${col};display:inline-flex">${aiProviderIcon(acc.provider, acc.relay_icon, 24)}</span>`;
    const urgentWin = ringWins[0];
    const urgentText = urgentWin
      ? urgentWin.remaining <= 0
        ? `${urgentWin.label}已用尽`
        : `${urgentWin.label} ${Math.round(urgentWin.remaining)}%`
      : snap.antigravity?.unavailable
        ? "额度暂不可用"
        : snap.plan;

    const rowsHtml = (snap.windows ?? [])
      .slice(0, 3)
      .map((w, idx) => {
        const dotCol = idx === 0 ? col : `color-mix(in srgb, ${col} 58%, #ffffff)`;
        const rightVal = w.amount
          ? `${Math.round(w.amount.remaining)} / ${Math.round(w.amount.limit)}`
          : `${Math.round(w.remaining)}%`;
        return `
          <div class="ai-win-row">
            <div class="ai-win-left">
              <span class="ai-win-dot" style="background:${dotCol}"></span>
              <div style="min-width:0">
                <div class="ai-win-lbl"><span>${escapeHtml(w.label)}</span>${renderAiPaceTag(w)}</div>
                <div class="ai-win-reset">${escapeHtml(formatAiResetTime(w.reset))}</div>
              </div>
            </div>
            <span class="ai-win-val">${escapeHtml(rightVal)}</span>
          </div>
        `;
      })
      .join("");

    const detailRows = aiDetailExpanded
      ? `<div class="ai-extra-drawer">
          ${allWins
            .map(
              (w) => `<div class="row-between"><span style="display:inline-flex;align-items:center;gap:4px">${escapeHtml(w.label)}${renderAiPaceTag(w)}</span><strong class="np-mono">${w.amount ? `${Math.round(w.amount.remaining)}/${Math.round(w.amount.limit)}` : `${Math.round(w.remaining)}%`} · ${escapeHtml(formatAiResetTime(w.reset))}</strong></div>`
            )
            .join("")}
          ${(snap.kiro_pools ?? [])
            .map(
              (p) => `<div class="row-between"><span>${escapeHtml(p.name)}</span><strong class="np-mono">${Math.round(p.remaining)} / ${Math.round(p.limit)}</strong></div>`
            )
            .join("")}
          ${
            snap.antigravity?.credits !== undefined && snap.antigravity?.credits !== null
              ? `<div class="row-between"><span>Antigravity Credits</span><strong class="np-mono">${formatAiShortNum(snap.antigravity.credits)}</strong></div>`
              : ""
          }
        </div>`
      : "";

    bodyHtml = `
      <div class="ai-main-body${aiDetailExpanded ? " is-detail-open" : ""}">
        <div class="ai-ring-col">
          ${buildAiConcentricRingSvg(ringWins, 72, col, centerHtml, 5.2)}
          <span class="ai-ring-urgent" title="${escapeHtml(urgentText)}">${escapeHtml(urgentText)}</span>
        </div>
        <div class="ai-info-col">
          <div class="row-between">
            <span style="font-size:11px;font-weight:700;color:var(--np-ink-strong)">${escapeHtml(meta.name)} · <span style="color:${col}">${escapeHtml(snap.plan || meta.name)}</span></span>
            ${hasExtra ? `<button id="btn-ai-detail-toggle" class="np-btn mini" style="padding:1px 6px">${aiDetailExpanded ? "收起" : "明细 ›"}</button>` : ""}
          </div>
          ${rowsHtml || `<div class="muted">${escapeHtml(acc.error || "暂无窗口配额数据")}</div>`}
          ${detailRows}
        </div>
      </div>
    `;
  }

  const atStr = snap?.at
    ? new Date(snap.at * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })
    : "--:--";
  const isStale = acc.status === "error" || acc.status === "needs_auth" || Boolean(snap?.stale);
  const footerText =
    acc.provider === "claude"
      ? `本地记录 · ${atStr}`
      : isStale
        ? `上次记录 · ${atStr}${acc.error ? ` · ${acc.error}` : ""}`
        : `${atStr} 更新`;

  card.innerHTML = `
    <div class="card-title" style="padding-bottom:4px">
      <span class="card-title-left">${icon("spark", 13)} <span>AI 额度</span><span class="card-code">SYS-AI</span></span>
      <div style="display:flex;align-items:center;gap:4px">
        <button id="btn-ai-refresh" class="np-btn mini" ${acc.refreshing ? "disabled" : ""}>${icon("refresh", 11)} ${acc.refreshing ? "更新中" : "刷新"}</button>
        <button id="btn-ai-cfg" class="np-btn mini" title="管理 AI 账号">${icon("settings", 11)}</button>
      </div>
    </div>
    <div class="ai-acc-tabs">${tabsHtml}</div>
    ${bodyHtml}
    <div class="ai-footer-bar${isStale ? " is-stale" : ""}" title="${escapeHtml(acc.error || "")}">
      <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${escapeHtml(footerText)}</span>
      <span>${acc.pinned ? "常驻胶囊" : "仅面板"}</span>
    </div>
  `;

  card.querySelectorAll<HTMLButtonElement>("[data-ai-sel]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const id = btn.dataset.aiSel;
      if (id) {
        aiDetailExpanded = false;
        syncOpenPanelSize();
        void invoke("ai_quota_select_account", { id });
      }
    });
  });
  card.querySelector("#btn-ai-refresh")?.addEventListener("click", () => {
    void invoke("ai_quota_refresh", { accountId: acc.id });
  });
  card.querySelector("#btn-ai-cfg")?.addEventListener("click", () => {
    pinnedOpen = false;
    updateHeaderButtonIcons();
    void invoke("open_onboarding", { step: 2, section: "ai-quota" });
  });
  card.querySelector("#btn-ai-detail-toggle")?.addEventListener("click", () => {
    aiDetailExpanded = !aiDetailExpanded;
    renderAiQuotaCard(card, mod, true);
    syncOpenPanelSize();
  });
}

function agentShortLabel(agent: string): string {
  switch (agent) {
    case "claude_code":
      return "CC";
    case "codex":
      return "CDX";
    case "agy":
      return "AGY";
    case "opencode":
      return "OC";
    case "workbuddy":
      return "WB";
    case "codebuddy":
      return "CB";
    case "deepseek_harness":
      return "DSH";
    case "cursor":
      return "CUR";
    case "gemini_cli":
      return "GEM";
    case "qwen_code":
      return "QWN";
    case "trae":
      return "TRE";
    default:
      return "AI";
  }
}

function agentDisplayLabel(agent: string): string {
  switch (agent) {
    case "claude_code":
      return "Claude Code";
    case "codex":
      return "Codex";
    case "agy":
      return "agy";
    case "opencode":
      return "OpenCode";
    case "workbuddy":
      return "WorkBuddy";
    case "codebuddy":
      return "CodeBuddy";
    case "deepseek_harness":
      return "DeepSeek Harness";
    case "cursor":
      return "Cursor";
    case "gemini_cli":
      return "Gemini CLI";
    case "qwen_code":
      return "Qwen Code";
    case "trae":
      return "Trae";
    default:
      return "Agent";
  }
}

function agentPhaseLabel(phase: string): string {
  switch (phase) {
    case "thinking":
      return "思考中";
    case "searching":
      return "检索中";
    case "tool_running":
      return "工具执行";
    case "waiting_approval":
      return "待审批";
    case "completed":
      return "已完成";
    case "error":
      return "异常";
    default:
      return "空闲";
  }
}

function agentCwdBasename(cwd?: string): string {
  if (!cwd) return "";
  const parts = cwd.split(/[\\/]+/).filter(Boolean);
  return parts[parts.length - 1] ?? "";
}

function renderAiAgentHudCard(card: HTMLElement, mod: ModuleStatus, _fullPage: boolean) {
  const data = (state?.module_data["ai-agent-hud"] ?? mod.last_data) as AiAgentHudPayload | undefined;
  if (morphPhase === "open" || morphPhase === "opening") {
    acknowledgeCurrentAgentAlerts(data);
  }
  const approvals = data?.pending_approvals ?? [];
  const sessions = data?.sessions ?? [];
  const integrations = data?.integrations ?? [];
  const portText = data?.server_running ? `127.0.0.1:${data.server_port}` : "未监听";
  const activeCount = sessions.filter(
    (s) =>
      s.phase === "thinking" ||
      s.phase === "searching" ||
      s.phase === "tool_running" ||
      s.phase === "waiting_approval"
  ).length;
  const titleCounts = new Map<string, number>();
  for (const s of sessions) {
    const key = `${s.agent}::${s.title}`;
    titleCounts.set(key, (titleCounts.get(key) ?? 0) + 1);
  }

  const approvalsHtml =
    approvals.length > 0
      ? `<div style="display:flex;flex-direction:column;gap:6px;margin-bottom:8px">
          ${approvals
            .map((a) => {
              const matchedSess = sessions.find((s) => s.session_id === a.session_id);
              const winName = agentCwdBasename(a.cwd) || matchedSess?.title || "";
              const kindLabel = isAgentChoiceTool(a.tool_name) ? "等待选择" : "等待确认";
              return `
              <div data-agent-focus="${escapeHtml(a.session_id)}" title="点击直接打开对应窗口" style="border:1.5px solid var(--np-warn-border);background:var(--np-surface);border-radius:10px;padding:8px 10px;display:flex;flex-direction:column;gap:5px;cursor:pointer">
                <div style="display:flex;align-items:center;justify-content:space-between;gap:8px">
                  <span class="np-mono" style="font-size:11px;font-weight:700;color:var(--np-warn);min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${escapeHtml(agentDisplayLabel(a.agent))}${winName ? ` · ${escapeHtml(winName)}` : ""} · ${escapeHtml(a.tool_name)}</span>
                  <span class="np-mono muted" style="font-size:10px;flex-shrink:0">${kindLabel}</span>
                </div>
                <div class="np-mono" style="font-size:11px;word-break:break-all;color:var(--np-ink)">${escapeHtml(a.summary)}</div>
                <div style="display:flex;justify-content:flex-end">
                  <button type="button" class="np-btn mini is-primary" data-agent-focus="${escapeHtml(a.session_id)}">打开窗口</button>
                </div>
              </div>`;
            })
            .join("")}
        </div>`
      : "";

  const sessionsHtml =
    sessions.length > 0
      ? `<div style="display:flex;flex-direction:column;gap:6px;max-height:190px;overflow-y:auto">
          ${sessions
            .map((s) => {
              const isActive =
                s.phase === "thinking" ||
                s.phase === "searching" ||
                s.phase === "tool_running" ||
                s.phase === "waiting_approval";
              const isWaiting = s.phase === "waiting_approval";
              const recent = (s.recent_tools ?? []).slice(0, 4);
              const dup = (titleCounts.get(`${s.agent}::${s.title}`) ?? 0) > 1;
              const shortSid = s.session_id.slice(-4);
              const displayTitle = dup ? `${s.title} #${shortSid}` : s.title;
              const phaseText = isWaiting
                ? isAgentChoiceTool(s.active_tool)
                  ? "待选择"
                  : "待确认"
                : agentPhaseLabel(s.phase);
              const phaseColor =
                isWaiting || s.phase === "error"
                  ? "var(--np-warn)"
                  : s.phase === "completed"
                    ? "var(--np-ok, #22c55e)"
                    : isActive
                      ? "var(--np-accent)"
                      : "var(--np-ink-subtle)";
              const borderStyle = isWaiting
                ? "1.5px solid var(--np-warn-border)"
                : "1px solid var(--np-border)";
              return `
                <div data-agent-focus="${escapeHtml(s.session_id)}" title="${escapeHtml(`点击打开对应窗口 · ${s.cwd || s.session_id}`)}" style="border:${borderStyle};background:var(--np-surface);border-radius:10px;padding:8px 10px;display:flex;flex-direction:column;gap:4px;cursor:pointer">
                  <div style="display:flex;align-items:center;justify-content:space-between;gap:8px">
                    <div style="display:flex;align-items:center;gap:6px;min-width:0">
                      <span class="np-mono" style="font-size:10px;font-weight:700;padding:1px 6px;border-radius:999px;background:var(--np-accent-soft);color:var(--np-accent)">${escapeHtml(agentDisplayLabel(s.agent))}</span>
                      <span style="font-size:12px;font-weight:700;overflow:hidden;text-overflow:ellipsis;white-space:nowrap" title="${escapeHtml(s.cwd || s.session_id)}">${escapeHtml(displayTitle)}</span>
                    </div>
                    <div style="display:flex;align-items:center;gap:6px;flex-shrink:0">
                      <span class="np-mono" style="font-size:10px;font-weight:${isWaiting ? 700 : 600};color:${phaseColor}">${escapeHtml(phaseText)}</span>
                      ${isWaiting ? `<button type="button" class="np-btn mini is-primary" data-agent-focus="${escapeHtml(s.session_id)}" style="padding:1px 6px;height:18px;line-height:1">打开窗口</button>` : ""}
                      <button type="button" class="np-btn mini" data-agent-dismiss="${escapeHtml(s.session_id)}" title="移除此窗口会话" style="padding:0 5px;min-width:18px;height:18px;line-height:1">×</button>
                    </div>
                  </div>
                  ${
                    s.active_tool
                      ? `<div class="np-mono" style="font-size:11px;color:var(--np-ink);white-space:nowrap;overflow:hidden;text-overflow:ellipsis">⚙ ${escapeHtml(s.active_tool)}${s.active_tool_summary ? ` · ${escapeHtml(s.active_tool_summary)}` : ""}</div>`
                      : s.current_thought
                        ? `<div class="muted" style="font-size:11px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${escapeHtml(s.current_thought)}</div>`
                        : ""
                  }
                  ${
                    recent.length > 0
                      ? `<div style="display:flex;flex-wrap:wrap;gap:4px;margin-top:2px">
                          ${recent
                            .map(
                              (t) =>
                                `<span class="np-mono" style="font-size:9.5px;padding:1px 5px;border-radius:4px;border:1px solid var(--np-border);color:var(--np-ink-subtle)">${escapeHtml(t.tool_name)}</span>`
                            )
                            .join("")}
                        </div>`
                      : ""
                  }
                </div>`;
            })
            .join("")}
        </div>`
      : `<div style="border:1px dashed var(--np-border);border-radius:10px;padding:10px;display:flex;flex-direction:column;gap:8px">
          <div class="muted" style="font-size:11px">暂无活动会话。接入以下任意 Agent 的钩子后，思考、工具调用与待确认/完成提醒会自动同步到此处与汉堡气泡：</div>
          <div style="display:grid;grid-template-columns:1fr 1fr;gap:6px;max-height:132px;overflow-y:auto;padding-right:2px">
            ${integrations
              .map((item) => {
                const verified =
                  item.agent === "claude_code" || item.agent === "opencode" || item.agent === "agy";
                return `
                  <div style="display:flex;align-items:center;justify-content:space-between;gap:6px;padding:5px 8px;border:1px solid var(--np-border);border-radius:8px;background:var(--np-surface)">
                    <div style="min-width:0">
                      <div style="display:flex;align-items:center;gap:4px;min-width:0">
                        <span style="font-size:11px;font-weight:700;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${escapeHtml(item.label)}</span>
                        ${verified ? "" : `<span class="np-mono" style="flex-shrink:0;font-size:9px;padding:0 4px;border-radius:4px;border:1px solid var(--np-warn-border, var(--np-border));color:var(--np-warn, var(--np-ink-subtle))">实验性</span>`}
                      </div>
                      <div class="np-mono muted" style="font-size:9.5px">${item.hook_installed ? "已接管" : item.detected ? "已检测到" : "未检测到"}</div>
                    </div>
                    <button type="button" class="np-btn mini${item.hook_installed ? "" : " is-primary"}" data-agent-hook-toggle="${escapeHtml(item.agent)}" data-installed="${item.hook_installed ? "1" : "0"}">${item.hook_installed ? "已接入" : "接入"}</button>
                  </div>`;
              })
              .join("")}
          </div>
          <div style="display:flex;justify-content:flex-end">
            <button type="button" id="btn-agent-sim" class="np-btn mini">模拟待确认提醒</button>
          </div>
        </div>`;

  card.innerHTML = `
    <div class="card-head">
      <div class="card-title"><span class="np-icon">${icon("terminal", 14)}</span>AI Agent 过程与联动</div>
      <div style="display:flex;align-items:center;gap:6px">
        ${sessions.length > 0 ? `<span class="np-mono muted" style="font-size:10px">${activeCount} 活跃 / ${sessions.length} 窗口</span>` : ""}
        <span class="np-mono muted" style="font-size:10px">${escapeHtml(portText)}</span>
        <button type="button" id="btn-agent-clear" class="np-btn mini" title="清空会话记录">清空</button>
        <button type="button" id="btn-agent-cfg" class="np-btn mini" title="配置 Agent 钩子">钩子</button>
      </div>
    </div>
    ${approvalsHtml}
    ${sessionsHtml}
  `;

  card.querySelectorAll<HTMLElement>("[data-agent-focus]").forEach((el) => {
    el.addEventListener("click", (e) => {
      const targetBtn = (e.target as HTMLElement | null)?.closest("button");
      if (targetBtn && !targetBtn.hasAttribute("data-agent-focus")) {
        return;
      }
      e.stopPropagation();
      const sid = el.dataset.agentFocus;
      if (sid) {
        void invoke("ai_agent_hud_action", { action: "focus_session", payload: { session_id: sid } });
      }
    });
  });
  card.querySelectorAll<HTMLButtonElement>("[data-agent-dismiss]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const sid = btn.dataset.agentDismiss;
      if (sid) {
        void invoke("ai_agent_hud_action", { action: "dismiss_session", payload: { session_id: sid } });
      }
    });
  });
  card.querySelectorAll<HTMLButtonElement>("[data-agent-hook-toggle]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const agent = btn.dataset.agentHookToggle;
      const installed = btn.dataset.installed === "1";
      if (agent) {
        void invoke("ai_agent_hud_action", {
          action: installed ? "uninstall_hook" : "install_hook",
          payload: { agent },
        });
      }
    });
  });
  card.querySelector("#btn-agent-sim")?.addEventListener("click", () => {
    void invoke("ai_agent_hud_action", {
      action: "simulate",
      payload: { kind: "approval", agent: "claude_code" },
    });
  });
  card.querySelector("#btn-agent-clear")?.addEventListener("click", () => {
    void invoke("ai_agent_hud_action", { action: "clear_sessions", payload: {} });
  });
  card.querySelector("#btn-agent-cfg")?.addEventListener("click", () => {
    pinnedOpen = false;
    updateHeaderButtonIcons();
    void invoke("open_onboarding", { step: 2, section: "ai-agent-hud" });
  });
}

/* ================================================================
   CARD ROUTING & PAGER FOOTER
   ================================================================ */

function ensureCardContainers(enabledModules: ModuleStatus[]) {
  const key = enabledModules.map((m) => m.manifest.id).join(",");
  if (key === lastRenderedModuleIds && enabledModules.length > 0) {
    return;
  }
  lastRenderedModuleIds = key;

  if (enabledModules.length === 0) {
    cardsEl.innerHTML = `
      <div class="empty-state">
        <svg width="42" height="42" viewBox="0 0 120 120" fill="none" stroke="currentColor" stroke-width="2.5" opacity="0.28" aria-hidden="true">
          <circle cx="60" cy="60" r="38" stroke-dasharray="6 5"/>
          <ellipse cx="60" cy="60" rx="52" ry="18" transform="rotate(-18 60 60)"/>
          <circle cx="60" cy="60" r="8"/>
        </svg>
        <div class="np-stencil" style="color:var(--np-ink-subtle)">SUBSYSTEMS // STANDBY</div>
        <div>当前没有启用任何功能模块（关闭的模块零后台占用）</div>
        <button id="btn-open-store" class="np-btn is-primary">${icon("settings", 13)} 去开启功能模块</button>
      </div>
    `;
    document.getElementById("btn-open-store")?.addEventListener("click", () => {
      pinnedOpen = false;
      updateHeaderButtonIcons();
      void invoke("open_onboarding", { step: 2, section: "modules" });
    });
    return;
  }

  cardsEl.innerHTML = "";
  for (const mod of enabledModules) {
    const card = document.createElement("div");
    card.className = "card";
    card.dataset.moduleId = mod.manifest.id;
    cardsEl.appendChild(card);
  }
}

function currentLayoutMode(): IslandLayoutMode {
  const raw = state?.config.general.island_layout;
  if (
    raw === "grid" ||
    raw === "bento" ||
    raw === "sidebar" ||
    raw === "stack" ||
    raw === "tabs"
  ) {
    return raw;
  }
  return "single";
}

function getEnabledModules(): ModuleStatus[] {
  if (!state) return [];
  const order = state.config.general.page_order ?? [];
  const enabled = state.modules.filter(
    (m) => !m.manifest.coming_soon && m.enabled && m.manifest.id !== "input-status"
  );
  if (order.length === 0) return enabled;
  const rank = new Map(order.map((id, i) => [id, i]));
  return [...enabled].sort((a, b) => (rank.get(a.manifest.id) ?? 99) - (rank.get(b.manifest.id) ?? 99));
}

function moduleTabIcon(moduleId: string): IconName {
  switch (moduleId) {
    case "sysinfo":
      return "cpu";
    case "wireless-battery":
      return "battery";
    case "weather":
      return "sun";
    case "pomodoro-focus":
      return "timer";
    case "health-reminder":
      return "droplet";
    case "clipboard-shelf":
      return "clipboard";
    case "ai-quota":
      return "spark";
    case "ai-agent-hud":
      return "terminal";
    case "live-pay":
      return "wallet";
    case "word-cards":
      return "book";
    case "media-smtc":
      return "lyrics";
    default:
      return "spark";
  }
}

type MiniMascotExpr =
  | "awake"
  | "happy"
  | "heart"
  | "wink"
  | "glance"
  | "sleep"
  | "celebrate"
  | "encourage";

const LP_WORK_EXPRS: MiniMascotExpr[] = ["awake", "happy", "heart", "wink", "glance"];

function buildMiniMascotSvg(
  expr: MiniMascotExpr,
  opts?: { tilted?: boolean; withFlag?: boolean; sparkle?: boolean; accentColor?: string }
): string {
  const propColor = opts?.accentColor || "var(--np-accent)";
  const til = opts?.tilted ? ' transform="rotate(-12 16 15)"' : "";
  let eyes = "";
  let extra = "";

  switch (expr) {
    case "happy":
    case "celebrate":
      eyes = `
        <path d="M9.5 14.5l2.3-2.3 2.3 2.3M17.5 14l2.3-2.3 2.3 2.3" stroke="var(--np-ink-strong)" stroke-width="1.7" fill="none" stroke-linecap="round" stroke-linejoin="round"/>
      `;
      extra += `<circle cx="7.6" cy="16.4" r="1.6" fill="var(--np-warn)" opacity="0.45"/><circle cx="24.2" cy="15.8" r="1.6" fill="var(--np-warn)" opacity="0.45"/>`;
      break;
    case "heart":
      eyes = `
        <path d="M11.6 15.8l-1.9-1.9a1.25 1.25 0 0 1 1.9-1.6 1.25 1.25 0 0 1 1.9 1.6z M19.6 15.3l-1.9-1.9a1.25 1.25 0 0 1 1.9-1.6 1.25 1.25 0 0 1 1.9 1.6z" fill="#FF5C8D"/>
      `;
      break;
    case "wink":
      eyes = `
        <rect x="10.2" y="11.2" width="2.8" height="5.2" rx="1.4" fill="var(--np-ink-strong)"/>
        <path d="M17.6 13.8q2.2-1.8 4.4 0" stroke="var(--np-ink-strong)" stroke-width="1.7" fill="none" stroke-linecap="round"/>
      `;
      break;
    case "glance":
      eyes = `
        <rect x="11.6" y="11.3" width="2.8" height="5" rx="1.4" fill="var(--np-ink-strong)"/>
        <rect x="19" y="11" width="2.8" height="5" rx="1.4" fill="var(--np-ink-strong)"/>
      `;
      break;
    case "sleep":
      eyes = `
        <path d="M9.8 14.2q2.1 1.3 4.2 0M17.8 13.8q2.1 1.3 4.2 0" stroke="var(--np-ink-strong)" stroke-width="1.65" fill="none" stroke-linecap="round"/>
      `;
      break;
    case "encourage":
      eyes = `
        <path d="M9.8 14.8l2-2.2 2 2.2" stroke="var(--np-ink-strong)" stroke-width="1.65" fill="none" stroke-linecap="round"/>
        <rect x="17.8" y="11.6" width="2.8" height="4.8" rx="1.4" fill="var(--np-ink-strong)"/>
        <circle cx="24" cy="15.8" r="1.5" fill="var(--np-warn)" opacity="0.45"/>
      `;
      break;
    default:
      eyes = `
        <rect x="10.2" y="11.2" width="2.8" height="5.2" rx="1.4" fill="var(--np-ink-strong)"/>
        <rect x="17.8" y="10.8" width="2.8" height="5.2" rx="1.4" fill="var(--np-ink-strong)"/>
      `;
      break;
  }

  const sparkle = opts?.sparkle
    ? `<path d="M27.5 1.2 Q28.1 3.3 30.2 3.9 Q28.1 4.5 27.5 6.6 Q26.9 4.5 24.8 3.9 Q26.9 3.3 27.5 1.2Z" fill="${propColor}"/>`
    : "";
  const flag = opts?.withFlag
    ? `<path d="M28.5 21V5.5" stroke="var(--np-ink-strong)" stroke-width="1.5" stroke-linecap="round"/><path d="M28.5 5.5L33 7.5L28.5 9.6Z" fill="${propColor}"/>`
    : "";

  return `<svg width="34" height="26" viewBox="0 0 34 26" aria-hidden="true">
    <g${til}>
      <rect x="2" y="5.5" width="27" height="17.5" rx="8.5" fill="var(--np-bg-well)" stroke="var(--burger-lettuce)" stroke-width="1.45"/>
      ${eyes}
      ${extra}
    </g>
    ${sparkle}
    ${flag}
  </svg>`;
}

function buildLivePayDigitsHtml(amtStr: string, masked: boolean, animateRoll: boolean): string {
  const cleanDigits = amtStr.replace(".", "");
  const prevClean = prevLivePayDigits;
  let digitIdx = 0;

  const renderTile = (ch: string, isAccent: boolean) => {
    const idx = digitIdx++;
    const display = masked ? "*" : ch;
    const changed = animateRoll && !masked && prevClean.length === cleanDigits.length && prevClean[idx] !== ch;
    return `<span class="lp-digit${isAccent ? " is-accent" : ""}" data-lp-didx="${idx}"><span class="lp-digit-val${changed ? " is-roll" : ""}">${display}</span></span>`;
  };

  const [intPart, decPart] = amtStr.split(".");
  if (!masked) {
    prevLivePayDigits = cleanDigits;
  }
  return `
    <span class="lp-yen">¥</span>
    ${intPart.split("").map((ch) => renderTile(ch, false)).join("")}
    <span class="lp-dot">.</span>
    ${renderTile(decPart[0] ?? "0", false)}
    ${renderTile(decPart[1] ?? "0", true)}
  `;
}

function livePayRunnerInnerHtml(lp: LivePayPayload, expr: MiniMascotExpr): string {
  const isBreak = lp.status === "break_unpaid" || lp.status === "break_paid";
  const isWorking = lp.status === "working";
  const isDone = lp.status === "after_work";
  const bodyCls = isWorking ? "is-run" : isBreak ? "is-sleep" : "is-bob";
  const activeExpr: MiniMascotExpr = isBreak ? "sleep" : isDone ? "celebrate" : expr;
  const accent = isBreak ? "var(--np-warn)" : "var(--np-accent)";
  return `
    <span class="lp-pet-shadow"></span>
    <span class="lp-pet-dust d1"></span>
    <span class="lp-pet-dust d2"></span>
    <span class="lp-pet-body ${bodyCls}">
      ${buildMiniMascotSvg(activeExpr, {
        tilted: isWorking,
        withFlag: isDone,
        sparkle: isWorking || isDone,
        accentColor: accent,
      })}
    </span>
    ${isBreak ? `<span class="lp-runner-zz">Zz</span>` : ""}
  `;
}

function renderLivePayCard(card: HTMLElement, mod: ModuleStatus, fullPage: boolean) {
  const lp = getModuleData<LivePayPayload>(mod);
  if (!lp || lp.monthly_salary <= 0) {
    delete card.dataset.lpMode;
    delete card.dataset.lpStatus;
    delete card.dataset.lpMasked;
    delete card.dataset.lpHours;
    card.innerHTML = `
      ${fullPage ? `<div class="card-title"><span class="card-title-left">${icon("wallet", 13)}<span>实时工资</span></span><span class="np-tag">未配置</span></div>` : compactTitleBar(mod, "wallet", "实时工资", `<span class="muted">未配置</span>`)}
      <div class="empty-state" style="padding:14px 12px;margin-top:4px">
        <span>设置月薪与上下班时间后即可实时跳动显示今日收入</span>
        <button id="btn-lp-open-cfg" class="np-btn mini is-primary">前往设置月薪</button>
      </div>
    `;
    card.querySelector("#btn-lp-open-cfg")?.addEventListener("click", (e) => {
      e.stopPropagation();
      void invoke("open_onboarding", { step: 2, section: "live-pay" });
    });
    if (!fullPage) bindCompactExpand(card);
    return;
  }

  const statusLabelMap: Record<string, string> = {
    working: "打怪赚薪中",
    break_unpaid: "休息 · 回血暂停",
    break_paid: "带薪休息中",
    after_work: "通关！今日已到手",
    before_work: "尚未上班",
    day_off: "今天不打怪",
    unconfigured: "未配置",
  };
  const statusLabel = statusLabelMap[lp.status] ?? lp.status;

  if (!fullPage) {
    delete card.dataset.lpMode;
    delete card.dataset.lpStatus;
    delete card.dataset.lpMasked;
    delete card.dataset.lpHours;
    const remTxt = lp.status === "after_work" ? "已通关" : formatHms(lp.remaining_secs);
    card.innerHTML = `
      ${compactTitleBar(mod, "wallet", "实时工资", `<span class="np-mono" style="color:var(--np-accent)">${livePayMasked ? "¥***.**" : `¥${lp.earned_today.toFixed(2)}`}</span>`)}
      <div class="muted" style="display:flex;justify-content:space-between;font-size:10px;margin-top:2px">
        <span>${escapeHtml(statusLabel)}</span>
        <span class="np-mono">${remTxt}</span>
      </div>
    `;
    bindCompactExpand(card);
    return;
  }

  const amtStr = lp.earned_today.toFixed(2);
  const pct = Math.max(0, Math.min(100, lp.shift_progress * 100));
  const isBreak = lp.status === "break_unpaid" || lp.status === "break_paid";
  const isWorking = lp.status === "working";
  const isDone = lp.status === "after_work";
  const isFlowing = isWorking || lp.status === "break_paid";
  const lvText = isDone
    ? `LV.${lp.work_hours_total}`
    : lp.current_work_hour > 0
      ? `LV.${lp.current_work_hour}`
      : "LV.0";
  const footerLeft = isDone
    ? `日薪 ¥${lp.daily_pay.toFixed(2)} · 圆满通关`
    : lp.status === "day_off"
      ? `本月工作日 ${lp.month_work_days} 天`
      : lp.status === "before_work"
        ? `日薪 ¥${lp.daily_pay.toFixed(2)} · 准备开战`
        : `第 ${lp.current_work_hour} 小时 · 本小时 ¥${livePayMasked ? "**" : lp.earned_this_hour.toFixed(2)}`;
  const countdownText = isDone
    ? "已通关"
    : lp.status === "day_off" || lp.status === "before_work"
      ? `距离上班 ${formatHms(lp.remaining_secs)}`
      : `距离通关 ${formatHms(lp.remaining_secs)}`;
  const nowHm = new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });

  const canPatchInPlace =
    card.dataset.lpMode === "full" &&
    card.dataset.lpStatus === lp.status &&
    card.dataset.lpMasked === (livePayMasked ? "1" : "0") &&
    card.dataset.lpHours === String(lp.work_hours_total) &&
    card.querySelector(".lp-wrap") !== null;

  if (canPatchInPlace) {
    const counterEl = card.querySelector<HTMLElement>(".lp-counter");
    if (counterEl) {
      const nextClean = amtStr.replace(".", "");
      if (livePayMasked || nextClean.length !== prevLivePayDigits.length) {
        counterEl.innerHTML = buildLivePayDigitsHtml(amtStr, livePayMasked, true);
      } else {
        const [intPart, decPart] = amtStr.split(".");
        const allChars = [...intPart.split(""), decPart[0] ?? "0", decPart[1] ?? "0"];
        allChars.forEach((ch, idx) => {
          if (prevLivePayDigits[idx] !== ch) {
            const valEl = counterEl.querySelector<HTMLElement>(`[data-lp-didx="${idx}"] .lp-digit-val`);
            if (valEl) {
              valEl.textContent = ch;
              valEl.classList.remove("is-roll");
              void valEl.offsetWidth;
              valEl.classList.add("is-roll");
            }
          }
        });
        prevLivePayDigits = nextClean;
      }
    }
    const runnerEl = card.querySelector<HTMLElement>(".lp-runner");
    if (runnerEl) {
      runnerEl.style.left = `${pct.toFixed(2)}%`;
      if (isWorking) {
        const nextTick = Math.floor(Date.now() / 7000);
        if (nextTick !== livePayExprTick) {
          livePayExprTick = nextTick;
          const expr = LP_WORK_EXPRS[nextTick % LP_WORK_EXPRS.length];
          runnerEl.innerHTML = livePayRunnerInnerHtml(lp, expr);
        }
      }
    }
    const fillEl = card.querySelector<HTMLElement>(".lp-xp-fill");
    if (fillEl) fillEl.style.width = `${pct.toFixed(2)}%`;
    const pctEl = card.querySelector<HTMLElement>(".lp-pct");
    if (pctEl) pctEl.textContent = `${Math.round(pct)}%`;
    const lvEl = card.querySelector<HTMLElement>(".lp-lv");
    if (lvEl) lvEl.textContent = lvText;
    const nowEl = card.querySelector<HTMLElement>(".lp-now-time");
    if (nowEl) nowEl.textContent = nowHm;
    const fLeftEl = card.querySelector<HTMLElement>(".lp-footer-left");
    if (fLeftEl) fLeftEl.textContent = footerLeft;
    const cdEl = card.querySelector<HTMLElement>(".lp-countdown-text");
    if (cdEl) cdEl.textContent = countdownText;
    const rateEl = card.querySelector<HTMLElement>(".lp-rate");
    if (rateEl) rateEl.textContent = livePayMasked ? "+¥***.***/s" : `+¥${lp.per_second.toFixed(4)}/s`;
    card.querySelectorAll<HTMLButtonElement>("[data-lp-pinned]").forEach((b) => {
      b.classList.toggle("is-active", b.dataset.lpPinned === lp.pinned_show);
    });
    return;
  }

  card.dataset.lpMode = "full";
  card.dataset.lpStatus = lp.status;
  card.dataset.lpMasked = livePayMasked ? "1" : "0";
  card.dataset.lpHours = String(lp.work_hours_total);

  const digitsHtml = buildLivePayDigitsHtml(amtStr, livePayMasked, false);
  const hourTicks = Array.from({ length: Math.max(0, lp.work_hours_total - 1) }, (_, idx) => {
    const left = ((idx + 1) / lp.work_hours_total) * 100;
    return `<span class="lp-hour-tick" style="left:${left.toFixed(2)}%"></span>`;
  }).join("");
  const breakSegs = (lp.break_ranges ?? [])
    .map((b) => {
      const left = Math.max(0, Math.min(100, b.start_ratio * 100));
      const width = Math.max(0, Math.min(100 - left, (b.end_ratio - b.start_ratio) * 100));
      return `<span class="lp-break-seg" style="left:${left.toFixed(2)}%;width:${width.toFixed(2)}%"></span>`;
    })
    .join("");
  const breakText =
    lp.breaks && lp.breaks.length > 0
      ? `休息 ${lp.breaks.map((b) => `${b.from}-${b.to}`).slice(0, 1).join("")}${lp.breaks.length > 1 ? ` +${lp.breaks.length - 1}` : ""}`
      : "无午休";

  const todayKey = new Date().toISOString().slice(0, 10);
  const showConfetti = isDone && livePayConfettiDate !== todayKey;
  if (showConfetti) {
    livePayConfettiDate = todayKey;
  }
  const confettiHtml = showConfetti
    ? `<div class="lp-confetti-layer">${[
        ["18%", "-22px", "-28px", "#34D399"],
        ["32%", "-10px", "-34px", "#FFB547"],
        ["48%", "6px", "-36px", "#60A5FA"],
        ["64%", "18px", "-30px", "#F472B6"],
        ["78%", "-16px", "-26px", "#A78BFA"],
        ["86%", "22px", "-24px", "#34D399"],
      ]
        .map(
          ([left, tx, ty, col]) =>
            `<span class="lp-confetti-dot" style="left:${left};background:${col};--tx:${tx};--ty:${ty}"></span>`
        )
        .join("")}</div>`
    : "";

  const expr = LP_WORK_EXPRS[Math.floor(Date.now() / 7000) % LP_WORK_EXPRS.length];

  card.innerHTML = `
    <div class="lp-wrap">
      <div class="card-title">
        <span class="card-title-left">${icon("wallet", 13)}<span>实时工资</span><span class="np-tag${isWorking || isDone ? " is-live" : ""}">${escapeHtml(statusLabel)}</span></span>
        <div class="lp-header-right">
          <span class="np-mono muted lp-rate" style="font-size:10px">${livePayMasked ? "+¥***.***/s" : `+¥${lp.per_second.toFixed(4)}/s`}</span>
          <button id="btn-lp-mask" class="np-btn mini" title="${livePayMasked ? "显示金额" : "隐藏金额"}">${icon("eye", 11)}</button>
          <button id="btn-lp-cfg" class="np-btn mini">排班</button>
        </div>
      </div>

      <div class="lp-counter-stage">
        <div class="lp-counter">${digitsHtml}</div>
        <span class="muted" style="font-size:10px">今天已赚 · 月工作日 ${lp.month_work_days} 天 · 日薪 ¥${livePayMasked ? "***" : lp.daily_pay.toFixed(0)}</span>
        ${confettiHtml}
      </div>

      ${lp.validation_error ? `<div class="reminder-banner"><span>${escapeHtml(lp.validation_error)}</span></div>` : ""}

      <div style="display:flex;flex-direction:column;gap:3px">
        <div class="lp-xp-row">
          <span class="np-tag is-live lp-lv" style="flex-shrink:0">${escapeHtml(lvText)}</span>
          <div class="lp-xp-wrap">
            <div class="lp-runner${isWorking ? " is-running" : ""}" style="left:${pct.toFixed(2)}%">
              ${livePayRunnerInnerHtml(lp, expr)}
            </div>
            <div class="lp-xp-track">
              <div class="lp-xp-fill${isFlowing ? " is-flowing" : ""}${isBreak ? " is-break" : ""}" style="width:${pct.toFixed(2)}%"></div>
              ${breakSegs}
              ${hourTicks}
            </div>
          </div>
          <span class="np-mono lp-pct" style="font-size:9.5px;color:var(--np-accent);font-weight:800;flex-shrink:0;padding-bottom:1px">${Math.round(pct)}%</span>
        </div>
        <div class="lp-timeline">
          <span>${escapeHtml(lp.work_start)}</span>
          <span style="color:${lp.breaks?.length ? "var(--np-warn)" : "var(--np-ink-subtle)"}">${escapeHtml(breakText)}</span>
          <span class="lp-now-time" style="color:var(--np-ink-strong);font-weight:700">${escapeHtml(nowHm)}</span>
          <span>${escapeHtml(lp.work_end)} 通关</span>
        </div>
      </div>

      <div class="lp-footer">
        <span class="muted lp-footer-left" style="min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${escapeHtml(footerLeft)}</span>
        <div style="display:inline-flex;align-items:center;gap:5px;flex-shrink:0">
          <div class="lp-pinned-seg" title="收起态胶囊常驻显示">
            ${(
              [
                ["amount", "金额"],
                ["countdown", "倒计时"],
                ["rotate", "轮换"],
              ] as const
            )
              .map(
                ([k, lbl]) =>
                  `<button type="button" class="lp-pinned-btn${lp.pinned_show === k ? " is-active" : ""}" data-lp-pinned="${k}">${lbl}</button>`
              )
              .join("")}
          </div>
          <span class="lp-countdown-pill">${icon("flag", 11)}<span class="lp-countdown-text">${escapeHtml(countdownText)}</span></span>
        </div>
      </div>
    </div>
  `;

  card.querySelector("#btn-lp-mask")?.addEventListener("click", () => {
    livePayMasked = !livePayMasked;
    try {
      localStorage.setItem("hanbao.livePayMasked", livePayMasked ? "1" : "0");
    } catch {
      // ignore
    }
    renderLivePayCard(card, mod, fullPage);
  });
  card.querySelector("#btn-lp-cfg")?.addEventListener("click", () => {
    void invoke("open_onboarding", { step: 2, section: "live-pay" });
  });
  card.querySelectorAll<HTMLButtonElement>("[data-lp-pinned]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const val = btn.dataset.lpPinned;
      if (!val || val === lp.pinned_show) return;
      void invoke("live_pay_action", { patch: { pinned_show: val } });
    });
  });
}

function triggerWordMascot(
  card: HTMLElement,
  reaction: "happy" | "encourage" | "curious"
) {
  wordMascotReaction = reaction;
  if (wordMascotTimer !== null) {
    window.clearTimeout(wordMascotTimer);
  }
  const btn = card.querySelector<HTMLElement>("#btn-wc-mascot");
  if (btn) {
    const expr: MiniMascotExpr =
      reaction === "happy" ? "celebrate" : reaction === "encourage" ? "encourage" : "wink";
    btn.classList.remove("is-idle", "is-happy", "is-encourage", "is-curious");
    void btn.offsetWidth;
    btn.classList.add(`is-${reaction}`);
    btn.innerHTML = buildMiniMascotSvg(expr, { sparkle: reaction === "happy" });
  }
  wordMascotTimer = window.setTimeout(() => {
    wordMascotTimer = null;
    wordMascotReaction = "idle";
    const curBtn = card.querySelector<HTMLElement>("#btn-wc-mascot");
    if (curBtn) {
      curBtn.classList.remove("is-happy", "is-encourage", "is-curious");
      curBtn.classList.add("is-idle");
      curBtn.innerHTML = buildMiniMascotSvg("awake");
    }
  }, 1150);
}

function buildSpellMask(target: string, hintCount: number): string {
  const chars = Array.from(target.trim());
  return chars
    .map((ch, idx) => {
      if (ch === " " || ch === "-" || ch === "'" || ch === "/") return ch;
      return idx < hintCount ? ch : "_";
    })
    .join(" ");
}

function renderWordCardsCard(card: HTMLElement, mod: ModuleStatus, fullPage: boolean) {
  const wc = getModuleData<WordCardsPayload>(mod);
  if (!wc) {
    card.innerHTML = `${compactTitleBar(mod, "book", "随手背词", "")}<div class="muted">词库加载中…</div>`;
    if (!fullPage) bindCompactExpand(card);
    return;
  }

  const cur = wc.current;
  const wordChanged = Boolean(cur && cur.id !== wordQuizWordId);
  if (wordChanged && cur) {
    if (wordQuizTimer !== null) {
      window.clearTimeout(wordQuizTimer);
      wordQuizTimer = null;
    }
    wordQuizWordId = cur.id;
    wordActionLockedId = null;
    wordQuizWrongIds = new Set<string>();
    wordQuizCorrectPicked = false;
    wordCardRevealed = false;
    wordSpellInput = "";
    wordSpellFeedback = "idle";
    confirmPostponeDueUntil = 0;
  }

  const newToday = wc.new_today ?? wc.learned_today;
  const reviewedToday = wc.reviewed_today ?? 0;

  if (!fullPage) {
    const subTag = cur
      ? `${wc.lang === "ja" ? "JP" : "EN"} · 新${newToday}/${wc.daily_goal}${reviewedToday > 0 ? ` · 复${reviewedToday}` : ""}`
      : "空";
    const wordSub = cur
      ? wc.lang === "ja" && cur.kana && cur.kana !== cur.word && !wc.hide_furigana
        ? `${cur.word} (${cur.kana})`
        : cur.word
      : "";
    card.innerHTML = `
      ${compactTitleBar(mod, "book", "随手背词", `<span class="np-tag">${subTag}</span>`)}
      ${
        cur
          ? `<div style="font-size:13px;font-weight:800;color:var(--np-ink-strong)">${escapeHtml(wordSub)}</div>
             <div class="muted" style="font-size:10px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${escapeHtml(cur.meaning)}</div>`
          : `<div class="muted">当前词书暂无词条</div>`
      }
    `;
    bindCompactExpand(card);
    return;
  }

  // Preserve spell input focus & caret across background updates
  const prevSpellEl = card.querySelector<HTMLInputElement>("#wc-spell-input");
  const hadSpellFocus = Boolean(prevSpellEl && document.activeElement === prevSpellEl);
  const prevSelStart = prevSpellEl?.selectionStart ?? wordSpellInput.length;
  const prevSelEnd = prevSpellEl?.selectionEnd ?? wordSpellInput.length;

  const goalPct = wc.daily_goal > 0 ? Math.min(100, Math.round((newToday / wc.daily_goal) * 100)) : 0;
  const mascotExpr: MiniMascotExpr =
    wordMascotReaction === "happy" || newToday >= wc.daily_goal
      ? "celebrate"
      : wordMascotReaction === "encourage"
        ? "encourage"
        : wordMascotReaction === "curious"
          ? "wink"
          : "awake";

  const langSeg = `
    <div class="theme-seg">
      <button type="button" class="theme-seg-btn${wc.lang === "en" ? " is-active" : ""}" data-wc-lang="en">EN</button>
      <button type="button" class="theme-seg-btn${wc.lang === "ja" ? " is-active" : ""}" data-wc-lang="ja">JP</button>
    </div>
  `;

  const modeSeg = `
    <div class="theme-seg">
      ${(
        [
          ["flashcard", "闪卡"],
          ["quiz", "四选一"],
          ["spell", "拼写"],
        ] as const
      )
        .map(
          ([id, lbl]) =>
            `<button type="button" class="theme-seg-btn${wc.mode === id ? " is-active" : ""}" data-wc-mode="${id}">${lbl}</button>`
        )
        .join("")}
    </div>
  `;

  const activeQueue = wc.study_queue || "mixed";
  const queueSeg = `
    <div class="theme-seg" title="切换出词队列策略">
      ${(
        [
          ["mixed", "混合"],
          ["review", "复习"],
          ["random", "抽查"],
          ["new", "新词"],
        ] as const
      )
        .map(
          ([id, lbl]) =>
            `<button type="button" class="theme-seg-btn${activeQueue === id ? " is-active" : ""}" data-wc-queue="${id}">${lbl}</button>`
        )
        .join("")}
    </div>
  `;

  const quizTypeToggle =
    wc.lang === "ja" && wc.mode === "quiz"
      ? `<div class="theme-seg">
           <button type="button" class="theme-seg-btn${wc.quiz_type === "meaning" ? " is-active" : ""}" data-wc-qtype="meaning">选义</button>
           <button type="button" class="theme-seg-btn${wc.quiz_type === "reading" ? " is-active" : ""}" data-wc-qtype="reading">选音</button>
         </div>`
      : "";

  const accentBadge = wc.lang === "en" ? (wc.voice_accent === "uk" ? "UK" : "US") : "";

  const statusTag = cur
    ? cur.is_due
      ? `<span class="np-tag" style="color:var(--np-warn);border-color:var(--np-warn-border)">到期复习</span>`
      : cur.state === "relearning"
        ? `<span class="np-tag" style="color:var(--np-warn);border-color:var(--np-warn-border)">重学中</span>`
        : cur.state === "learning"
          ? `<span class="np-tag">学习中</span>`
          : cur.state === "review"
            ? cur.stability_days >= 14
              ? `<span class="np-tag is-live">已掌握</span>`
              : `<span class="np-tag is-live">Lv.${cur.level}</span>`
            : `<span class="np-tag">新词</span>`
    : "";

  const masteryDots = cur
    ? `<span class="wc-dots" title="熟练度 Lv.${cur.level}/7">${[1, 2, 3, 4]
        .map((step) => `<span class="wc-dot${cur.level >= step ? " is-on" : ""}"></span>`)
        .join("")}</span>`
    : "";

  const blindToggleBtn =
    wc.lang === "ja" && wc.book !== "kana"
      ? `<button type="button" id="btn-wc-blind" class="wc-blind-btn${wc.hide_furigana ? " is-active" : ""}" title="切换隐藏假名盲测读音">${wc.hide_furigana ? "显假名" : "隐假名"}</button>`
      : "";

  const speakWordValue = (item: NonNullable<typeof cur>): string => {
    if (item.lang === "ja") {
      if (item.book === "kana" && item.kana) {
        return item.kana.split("/")[0].trim();
      }
      return item.kana || item.word;
    }
    return item.word;
  };

  const renderWordTitle = (item: NonNullable<typeof cur>, forceShowFurigana = false): string => {
    if (item.lang === "ja") {
      return renderJapaneseWordHtml(
        item.word,
        item.kana,
        forceShowFurigana ? false : wc.hide_furigana,
        escapeHtml
      );
    }
    return escapeHtml(item.word);
  };

  const exCacheKey = cur ? `${wc.lang}:${cur.word.trim().toLowerCase()}` : "";
  const cachedEx = exCacheKey ? wordExampleCache.get(exCacheKey) : undefined;
  const resolvedExample = cur?.example || cachedEx?.example || "";
  const resolvedExampleCn = cur?.example ? cur.example_cn || "" : cachedEx?.example_cn || "";
  const exampleLoading = Boolean(exCacheKey && !resolvedExample && wordExamplePending.has(exCacheKey));

  const requestExampleIfNeeded = () => {
    if (!cur || resolvedExample || !exCacheKey || wordExampleCache.has(exCacheKey) || wordExamplePending.has(exCacheKey)) {
      return;
    }
    const targetWord = cur.word;
    const targetLang = wc.lang;
    const targetId = cur.id;
    wordExamplePending.add(exCacheKey);
    void invoke<{ example?: string; example_cn?: string }>("word_cards_lookup_example", {
      word: targetWord,
      lang: targetLang,
    })
      .then((res) => {
        wordExampleCache.set(exCacheKey, {
          example: (res?.example ?? "").trim(),
          example_cn: (res?.example_cn ?? "").trim(),
        });
      })
      .catch(() => {
        wordExampleCache.set(exCacheKey, { example: "", example_cn: "" });
      })
      .finally(() => {
        wordExamplePending.delete(exCacheKey);
        if (card.isConnected && wordQuizWordId === targetId) {
          const latestMod = state?.modules.find((m) => m.manifest.id === "word-cards") ?? mod;
          renderWordCardsCard(card, latestMod, fullPage);
        }
      });
  };

  if (cur && ((wc.mode === "flashcard" && wordCardRevealed) || (wc.mode === "quiz" && wordQuizCorrectPicked))) {
    requestExampleIfNeeded();
  }

  let bodyHtml = `<div class="wc-flashbox" style="cursor:default;align-items:center;justify-content:center"><span class="muted">当前词书暂无词条 · 可切换词书或点击右上角「词本」添加</span></div>`;
  let footerHtml = `
    <div style="display:flex;align-items:center;justify-content:space-between;gap:6px;margin-top:auto">
      <button id="btn-wc-prev" class="np-btn mini">上一个</button>
      <button id="btn-wc-next" class="np-btn mini">换一词</button>
    </div>
  `;

  if (cur) {
    if (wc.mode === "quiz" && wc.quiz_options.length > 0) {
      const letters = ["A", "B", "C", "D"];
      const optsHtml = wc.quiz_options
        .map((opt, idx) => {
          const isWrong = wordQuizWrongIds.has(opt.id);
          const isCorrect = wordQuizCorrectPicked && opt.id === cur.id;
          let cls = "wc-quiz-opt";
          if (isCorrect) cls += " is-correct";
          else if (isWrong) cls += " is-wrong";
          return `
            <button type="button" class="${cls}" data-wc-opt="${escapeHtml(opt.id)}" ${isWrong || wordQuizCorrectPicked ? "disabled" : ""}>
              <span class="wc-quiz-badge">${letters[idx] ?? idx + 1}</span>
              <span class="wc-quiz-opt-text">
                <span>${escapeHtml(opt.label)}</span>
                ${opt.sublabel ? `<span class="np-mono muted" style="font-size:9px">${escapeHtml(opt.sublabel)}</span>` : ""}
              </span>
            </button>
          `;
        })
        .join("");

      const promptHideKana = wc.lang === "ja" && (wc.quiz_type === "reading" || wc.hide_furigana);
      const readingSub =
        wc.lang === "ja"
          ? wc.quiz_type === "reading" && !wordQuizCorrectPicked
            ? ""
            : cur.romaji
          : cur.phonetic;

      bodyHtml = `
        <div class="wc-flashbox" style="cursor:default;flex:0 0 auto">
          <div class="wc-word-top">
            <div class="wc-meta-left"></div>
            <button type="button" id="btn-wc-speak" class="wc-tts-btn" title="朗读发音">${icon("volume", 11)}${accentBadge ? `<span>${accentBadge}</span>` : ""}</button>
          </div>
          <div class="wc-word-line">
            <span class="wc-word">${wc.lang === "ja" ? renderJapaneseWordHtml(cur.word, cur.kana, promptHideKana && !wordQuizCorrectPicked, escapeHtml) : escapeHtml(cur.word)}</span>
            ${readingSub ? `<span class="wc-reading">${escapeHtml(readingSub)}</span>` : ""}
          </div>
          ${
            wordQuizCorrectPicked
              ? `<div class="wc-meaning" style="font-size:13px">${escapeHtml(cur.meaning)}</div>
                 ${
                   resolvedExample
                     ? `<div style="display:flex;align-items:flex-start;justify-content:space-between;gap:6px;margin-top:4px;width:100%">
                          <div class="wc-example">${escapeHtml(resolvedExample)}${resolvedExampleCn ? `<br/>${escapeHtml(resolvedExampleCn)}` : ""}</div>
                          <button type="button" id="btn-wc-speak-ex" class="wc-tts-btn" style="width:20px;height:20px;min-width:20px" title="朗读例句">${icon("volume", 10)}</button>
                        </div>`
                     : exampleLoading
                       ? `<div class="muted" style="font-size:10px;margin-top:4px">例句加载中…</div>`
                       : ""
                 }`
              : ""
          }
        </div>
        <div class="wc-quiz-grid">${optsHtml}</div>
      `;
      footerHtml = `
        <div style="display:flex;align-items:center;justify-content:space-between;gap:6px;margin-top:auto">
          <div style="display:flex;gap:4px">
            <button id="btn-wc-prev" class="np-btn mini">上一个</button>
            <button id="btn-wc-next" class="np-btn mini${wordQuizCorrectPicked ? " is-primary" : ""}"${wordQuizCorrectPicked ? ' title="快捷键 Space / Enter"' : ""}>${wordQuizCorrectPicked ? "下一词" : "跳过"}</button>
          </div>
          <button id="btn-wc-forgot" class="np-btn mini">加入错词本</button>
        </div>
      `;
    } else if (wc.mode === "spell") {
      const spellTarget =
        wc.lang === "ja" ? cur.kana || cur.romaji || cur.word : cur.word;
      const mask = buildSpellMask(spellTarget, wc.spell_hint_count);
      const hintLine =
        wc.lang === "ja"
          ? cur.word !== cur.kana && cur.kana
            ? `${cur.word} · ${Array.from(spellTarget).length} 假名`
            : `${Array.from(spellTarget).length} 假名（支持罗马音直输）`
          : `${cur.phonetic ? `${cur.phonetic} · ` : ""}${cur.word.length} 字母`;
      const inputCls = `wc-spell-input${wordSpellFeedback === "wrong" ? " is-wrong" : wordSpellFeedback === "correct" ? " is-correct" : ""}`;

      bodyHtml = `
        <div class="wc-flashbox" style="cursor:default;justify-content:center;gap:12px">
          <div class="wc-word-top">
            <div class="wc-meta-left"></div>
            <button type="button" id="btn-wc-speak" class="wc-tts-btn" title="听音默写">${icon("volume", 11)}${accentBadge ? `<span>${accentBadge}</span>` : ""}</button>
          </div>
          <div class="wc-meaning" style="font-size:16px">${escapeHtml(cur.meaning)}</div>
          <div class="muted" style="font-size:11px">${escapeHtml(hintLine)}</div>
          <div class="wc-spell-mask">${escapeHtml(mask)}</div>
          <div class="wc-spell-row">
            <input id="wc-spell-input" class="${inputCls}" autocomplete="off" spellcheck="false" value="${escapeHtml(wordSpellInput)}" placeholder="${wc.lang === "ja" ? "输入假名或罗马音，回车确认" : "输入英文单词，回车确认"}" />
            <button type="button" id="btn-wc-spell-submit" class="np-btn mini is-primary">确认</button>
          </div>
        </div>
      `;
      footerHtml = `
        <div style="display:flex;align-items:center;justify-content:space-between;gap:6px;margin-top:auto">
          <div style="display:flex;gap:4px">
            <button id="btn-wc-prev" class="np-btn mini">上一个</button>
            <button id="btn-wc-hint" class="np-btn mini">提示字母</button>
          </div>
          <button id="btn-wc-skip-spell" class="np-btn mini">不会跳过</button>
        </div>
      `;
    } else {
      // Flashcard mode
      const subReading =
        wc.lang === "ja"
          ? wc.hide_furigana && !wordCardRevealed
            ? ""
            : cur.romaji
          : cur.phonetic;
      const revealSubKana =
        wc.lang === "ja" && wordCardRevealed && cur.kana && cur.kana !== cur.word
          ? `<span class="np-mono muted" style="font-size:10.5px">${escapeHtml(cur.kana)} ${cur.romaji ? `(${escapeHtml(cur.romaji)})` : ""}</span>`
          : "";

      bodyHtml = `
        <div id="wc-flash-toggle" class="wc-flashbox" title="点击翻面或按空格键显示/隐藏释义">
          <div class="wc-word-top">
            <div class="wc-meta-left"></div>
            <div style="display:inline-flex;align-items:center;gap:5px;flex-shrink:0">
              ${blindToggleBtn}
              <button type="button" id="btn-wc-speak" class="wc-tts-btn" title="朗读发音">${icon("volume", 11)}${accentBadge ? `<span>${accentBadge}</span>` : ""}</button>
            </div>
          </div>
          <div class="wc-word-stage">
            <div class="wc-word-line">
              <span class="wc-word">${renderWordTitle(cur, wordCardRevealed)}</span>
              ${subReading ? `<span class="wc-reading">${escapeHtml(subReading)}</span>` : ""}
            </div>
            ${
              wordCardRevealed
                ? `<div class="wc-reveal">
                     ${revealSubKana}
                     <div class="wc-meaning">${escapeHtml(cur.meaning)}</div>
                     ${
                       resolvedExample
                         ? `<div style="display:flex;align-items:flex-start;justify-content:space-between;gap:6px">
                              <div class="wc-example">${escapeHtml(resolvedExample)}${resolvedExampleCn ? `<br/>${escapeHtml(resolvedExampleCn)}` : ""}</div>
                              <button type="button" id="btn-wc-speak-ex" class="wc-tts-btn" style="width:20px;height:20px;min-width:20px" title="朗读例句">${icon("volume", 10)}</button>
                            </div>`
                         : exampleLoading
                           ? `<div class="muted" style="font-size:10px;margin-top:4px">例句加载中…</div>`
                           : ""
                     }
                   </div>`
                : `<div class="muted" style="font-size:10px;margin-top:4px">点击卡片或按空格翻面 · 1/2/3/4 快速自评</div>`
            }
          </div>
        </div>
      `;
      const prevInt = cur.interval_preview;
      footerHtml = `
        <div class="wc-srs-bar">
          <button id="btn-wc-forgot" class="wc-srs-btn wc-btn-forgot" title="快捷键 1">不认识<span class="wc-srs-sub">${escapeHtml(prevInt?.forgot || "1m")}</span></button>
          <button id="btn-wc-fuzzy" class="wc-srs-btn wc-btn-fuzzy" title="快捷键 2">模糊<span class="wc-srs-sub">${escapeHtml(prevInt?.fuzzy || "6m")}</span></button>
          <button id="btn-wc-know" class="wc-srs-btn wc-btn-know" title="快捷键 3">认识<span class="wc-srs-sub">${escapeHtml(prevInt?.know || "10m")}</span></button>
          <button id="btn-wc-easy" class="wc-srs-btn wc-btn-easy" title="快捷键 4">简单<span class="wc-srs-sub">${escapeHtml(prevInt?.easy || "4天")}</span></button>
          <button id="btn-wc-next" class="np-btn mini" title="换一词">换词</button>
        </div>
      `;
    }
  }

  card.innerHTML = `
    <div class="wc-wrap is-${wc.mode}">
      <div class="card-title">
        <span class="card-title-left">
          ${icon("book", 13)}
          <span>随手背词</span>
          ${wordComboCount >= 2 ? `<span class="wc-combo-badge">连对 ×${wordComboCount}</span>` : ""}
        </span>
        <div class="wc-header-right">
          <span class="wc-meta-left">${statusTag}${masteryDots}</span>
          <button type="button" id="btn-wc-mascot" class="wc-pet-btn is-${wordMascotReaction}" title="点我打个招呼">
            ${buildMiniMascotSvg(mascotExpr, { sparkle: newToday >= wc.daily_goal || wordMascotReaction === "happy" })}
          </button>
          ${langSeg}
          <button id="btn-wc-cfg" class="np-btn mini">词本</button>
        </div>
      </div>
      <div class="wc-controls-row">
        <div style="display:inline-flex;align-items:center;gap:5px">
          ${modeSeg}
          ${quizTypeToggle || queueSeg}
        </div>
        <div style="display:inline-flex;align-items:center;gap:5px">
          <span class="np-mono muted" style="font-size:9.5px">复习 ${reviewedToday} · 待复 ${wc.due_count} · 连续 ${wc.streak_days}天</span>
          ${
            wc.due_count > 0
              ? `<button type="button" id="btn-wc-postpone-due" class="np-btn mini" style="padding:1px 5px;font-size:9px;min-height:18px" title="将当前词书到期待复习词延后一天">${Date.now() < confirmPostponeDueUntil ? "确认延后?" : "跳过待复"}</button>`
              : ""
          }
        </div>
      </div>
      <div class="wc-goal-row">
        <span class="np-mono">新学 ${newToday}/${wc.daily_goal}</span>
        <div class="wc-goal-bar"><div class="wc-goal-fill" style="width:${goalPct}%"></div></div>
        <span class="np-mono">掌握 ${wc.mastered_count}/${wc.total_words}</span>
      </div>
      ${bodyHtml}
      ${footerHtml}
    </div>
  `;

  // Bind common header & controls
  card.querySelector("#btn-wc-mascot")?.addEventListener("click", () => {
    triggerWordMascot(card, "happy");
  });

  const clearPendingQuizTimer = () => {
    if (wordQuizTimer !== null) {
      window.clearTimeout(wordQuizTimer);
      wordQuizTimer = null;
    }
  };

  card.querySelectorAll<HTMLButtonElement>("[data-wc-lang]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const lang = btn.dataset.wcLang;
      if (!lang || lang === wc.lang) return;
      clearPendingQuizTimer();
      wordActionLockedId = null;
      wordCardRevealed = false;
      wordQuizWrongIds.clear();
      wordQuizCorrectPicked = false;
      wordSpellInput = "";
      wordSpellFeedback = "idle";
      void invoke("set_island_input_active", { active: false });
      void invoke("word_cards_action", { action: "set_settings", payload: { lang } });
    });
  });

  card.querySelectorAll<HTMLButtonElement>("[data-wc-book]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const book = btn.dataset.wcBook;
      if (!book || book === wc.book) return;
      clearPendingQuizTimer();
      wordActionLockedId = null;
      wordCardRevealed = false;
      wordQuizWrongIds.clear();
      wordQuizCorrectPicked = false;
      wordSpellInput = "";
      wordSpellFeedback = "idle";
      void invoke("word_cards_action", { action: "set_settings", payload: { book } });
    });
  });

  card.querySelectorAll<HTMLButtonElement>("[data-wc-mode]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const mode = btn.dataset.wcMode;
      if (!mode || mode === wc.mode) return;
      clearPendingQuizTimer();
      wordActionLockedId = null;
      wordCardRevealed = false;
      wordQuizWrongIds.clear();
      wordQuizCorrectPicked = false;
      wordSpellInput = "";
      wordSpellFeedback = "idle";
      if (mode !== "spell") {
        void invoke("set_island_input_active", { active: false });
      }
      void invoke("word_cards_action", { action: "set_settings", payload: { mode } });
    });
  });

  card.querySelectorAll<HTMLButtonElement>("[data-wc-queue]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const q = btn.dataset.wcQueue;
      if (!q || q === activeQueue) return;
      clearPendingQuizTimer();
      void invoke("word_cards_action", { action: "set_settings", payload: { study_queue: q } });
    });
  });

  card.querySelectorAll<HTMLButtonElement>("[data-wc-qtype]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const qtype = btn.dataset.wcQtype;
      if (!qtype || qtype === wc.quiz_type) return;
      clearPendingQuizTimer();
      wordQuizWrongIds.clear();
      wordQuizCorrectPicked = false;
      void invoke("word_cards_action", { action: "set_settings", payload: { quiz_type: qtype } });
    });
  });

  card.querySelector("#btn-wc-blind")?.addEventListener("click", (e) => {
    e.stopPropagation();
    void invoke("word_cards_action", {
      action: "set_settings",
      payload: { hide_furigana: !wc.hide_furigana },
    });
  });

  card.querySelector("#btn-wc-speak")?.addEventListener("click", (e) => {
    e.stopPropagation();
    if (!cur) return;
    triggerWordMascot(card, "curious");
    speakWordText(speakWordValue(cur), wc.lang, wc.voice_accent);
  });

  card.querySelector("#btn-wc-postpone-due")?.addEventListener("click", (e) => {
    e.stopPropagation();
    const nowMs = Date.now();
    if (nowMs < confirmPostponeDueUntil) {
      confirmPostponeDueUntil = 0;
      clearPendingQuizTimer();
      wordActionLockedId = null;
      wordCardRevealed = false;
      wordQuizWrongIds.clear();
      wordQuizCorrectPicked = false;
      wordSpellInput = "";
      wordSpellFeedback = "idle";
      void invoke("word_cards_action", { action: "postpone_due" });
      return;
    }
    confirmPostponeDueUntil = nowMs + 3000;
    renderWordCardsCard(card, mod, fullPage);
    window.setTimeout(() => {
      if (confirmPostponeDueUntil > 0 && Date.now() >= confirmPostponeDueUntil && card.isConnected) {
        confirmPostponeDueUntil = 0;
        const latestMod = state?.modules.find((m) => m.manifest.id === "word-cards") ?? mod;
        renderWordCardsCard(card, latestMod, fullPage);
      }
    }, 3100);
  });

  card.querySelector("#btn-wc-speak-ex")?.addEventListener("click", (e) => {
    e.stopPropagation();
    if (!cur || !resolvedExample) return;
    const exText = resolvedExample.split("/")[0]?.trim() || resolvedExample;
    triggerWordMascot(card, "curious");
    speakWordText(exText, wc.lang, wc.voice_accent);
  });

  card.querySelector("#wc-flash-toggle")?.addEventListener("click", () => {
    wordCardRevealed = !wordCardRevealed;
    if (wordCardRevealed) {
      wordMascotReaction = "curious";
    }
    renderWordCardsCard(card, mod, fullPage);
  });

  card.querySelectorAll<HTMLButtonElement>("[data-wc-opt]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (!cur || wordQuizCorrectPicked || wordActionLockedId === cur.id) return;
      const chosenId = btn.dataset.wcOpt ?? "";
      if (!chosenId || wordQuizWrongIds.has(chosenId)) return;
      const targetId = cur.id;
      const correct = chosenId === targetId;
      if (correct) {
        wordQuizCorrectPicked = true;
        wordComboCount += 1;
        wordMascotReaction = "happy";
        clearPendingQuizTimer();
        renderWordCardsCard(card, mod, fullPage);
      } else {
        wordQuizWrongIds.add(chosenId);
        wordComboCount = 0;
        wordMascotReaction = "encourage";
        renderWordCardsCard(card, mod, fullPage);
        void invoke("word_cards_action", {
          action: "quiz_answer",
          payload: { id: targetId, chosen_id: chosenId },
        });
      }
    });
  });

  // Spell input wiring (respecting Win32 No-Activate focus invariant + IME composition)
  const spellInputEl = card.querySelector<HTMLInputElement>("#wc-spell-input");
  if (spellInputEl) {
    if (hadSpellFocus && !wordChanged) {
      spellInputEl.focus();
      try {
        spellInputEl.setSelectionRange(prevSelStart, prevSelEnd);
      } catch {
        // ignore
      }
    }
    spellInputEl.addEventListener("focus", () => {
      void invoke("set_island_input_active", { active: true });
    });
    spellInputEl.addEventListener("blur", () => {
      window.setTimeout(() => {
        if (!hasActiveTextInput()) {
          void invoke("set_island_input_active", { active: false });
        }
      }, 0);
    });
    spellInputEl.addEventListener("compositionstart", () => {
      wordSpellComposing = true;
    });
    spellInputEl.addEventListener("compositionend", () => {
      wordSpellComposing = false;
      if (wc.lang === "ja") {
        const converted = romajiToHiragana(spellInputEl.value);
        if (converted !== spellInputEl.value) {
          spellInputEl.value = converted;
        }
      }
      wordSpellInput = spellInputEl.value;
      wordSpellFeedback = "idle";
    });
    spellInputEl.addEventListener("input", () => {
      if (!wordSpellComposing && wc.lang === "ja") {
        const pos = spellInputEl.selectionStart ?? spellInputEl.value.length;
        const converted = romajiToHiragana(spellInputEl.value);
        if (converted !== spellInputEl.value) {
          const delta = spellInputEl.value.length - converted.length;
          spellInputEl.value = converted;
          const nextPos = Math.max(0, pos - delta);
          try {
            spellInputEl.setSelectionRange(nextPos, nextPos);
          } catch {
            // ignore
          }
        }
      }
      wordSpellInput = spellInputEl.value;
      wordSpellFeedback = "idle";
      spellInputEl.classList.remove("is-wrong", "is-correct");
    });

    const submitSpell = async () => {
      if (!cur) return;
      const val = spellInputEl.value.trim();
      if (!val) return;
      try {
        const res = (await invoke("word_cards_action", {
          action: "submit_spell",
          payload: { id: cur.id, input: val },
        })) as { correct?: boolean };
        if (res?.correct) {
          wordSpellFeedback = "correct";
          wordSpellInput = "";
          wordComboCount += 1;
          triggerWordMascot(card, "happy");
        } else {
          wordSpellFeedback = "wrong";
          wordComboCount = 0;
          triggerWordMascot(card, "encourage");
          spellInputEl.classList.remove("is-wrong");
          void spellInputEl.offsetWidth;
          spellInputEl.classList.add("is-wrong");
        }
      } catch {
        // ignore
      }
    };

    spellInputEl.addEventListener("keydown", (e) => {
      if (e.key === "Enter" && !wordSpellComposing) {
        e.preventDefault();
        void submitSpell();
      }
    });
    card.querySelector("#btn-wc-spell-submit")?.addEventListener("click", () => {
      void submitSpell();
    });
  }

  card.querySelector("#btn-wc-hint")?.addEventListener("click", () => {
    void invoke("word_cards_action", { action: "spell_hint" });
  });
  card.querySelector("#btn-wc-skip-spell")?.addEventListener("click", () => {
    if (!cur || wordActionLockedId === cur.id) return;
    wordActionLockedId = cur.id;
    clearPendingQuizTimer();
    wordSpellInput = "";
    wordSpellFeedback = "idle";
    wordComboCount = 0;
    triggerWordMascot(card, "encourage");
    void invoke("word_cards_action", { action: "forgot", payload: { id: cur.id } });
  });

  card.querySelector("#btn-wc-prev")?.addEventListener("click", () => {
    clearPendingQuizTimer();
    wordActionLockedId = null;
    wordCardRevealed = false;
    wordQuizWrongIds.clear();
    wordQuizCorrectPicked = false;
    wordSpellInput = "";
    wordSpellFeedback = "idle";
    void invoke("word_cards_action", { action: "prev" });
  });
  card.querySelector("#btn-wc-next")?.addEventListener("click", () => {
    if (wc.mode === "quiz" && wordQuizCorrectPicked && cur) {
      if (wordActionLockedId === cur.id) return;
      wordActionLockedId = cur.id;
      clearPendingQuizTimer();
      void invoke("word_cards_action", {
        action: "quiz_answer",
        payload: { id: cur.id, chosen_id: cur.id },
      });
      return;
    }
    clearPendingQuizTimer();
    wordActionLockedId = null;
    wordCardRevealed = false;
    wordQuizWrongIds.clear();
    wordQuizCorrectPicked = false;
    wordSpellInput = "";
    wordSpellFeedback = "idle";
    void invoke("word_cards_action", { action: "next" });
  });
  card.querySelector("#btn-wc-forgot")?.addEventListener("click", () => {
    if (!cur || wordActionLockedId === cur.id) return;
    wordActionLockedId = cur.id;
    clearPendingQuizTimer();
    wordCardRevealed = false;
    wordQuizWrongIds.clear();
    wordQuizCorrectPicked = false;
    wordComboCount = 0;
    triggerWordMascot(card, "encourage");
    void invoke("word_cards_action", { action: "forgot", payload: { id: cur.id } });
  });
  card.querySelector("#btn-wc-fuzzy")?.addEventListener("click", () => {
    if (!cur || wordActionLockedId === cur.id) return;
    wordActionLockedId = cur.id;
    clearPendingQuizTimer();
    wordCardRevealed = false;
    wordQuizWrongIds.clear();
    wordQuizCorrectPicked = false;
    triggerWordMascot(card, "curious");
    void invoke("word_cards_action", { action: "fuzzy", payload: { id: cur.id } });
  });
  card.querySelector("#btn-wc-know")?.addEventListener("click", () => {
    if (!cur || wordActionLockedId === cur.id) return;
    wordActionLockedId = cur.id;
    clearPendingQuizTimer();
    wordCardRevealed = false;
    wordQuizWrongIds.clear();
    wordQuizCorrectPicked = false;
    wordComboCount += 1;
    triggerWordMascot(card, "happy");
    void invoke("word_cards_action", { action: "know", payload: { id: cur.id } });
  });
  card.querySelector("#btn-wc-easy")?.addEventListener("click", () => {
    if (!cur || wordActionLockedId === cur.id) return;
    wordActionLockedId = cur.id;
    clearPendingQuizTimer();
    wordCardRevealed = false;
    wordQuizWrongIds.clear();
    wordQuizCorrectPicked = false;
    wordComboCount += 1;
    triggerWordMascot(card, "happy");
    void invoke("word_cards_action", { action: "easy", payload: { id: cur.id } });
  });
  card.querySelector("#btn-wc-cfg")?.addEventListener("click", () => {
    void invoke("open_onboarding", { step: 2, section: "word-cards" });
  });
}

let mediaSearchOpen = false;
let mediaSearchLoading = false;
let mediaSearchQuery = "";
let mediaSearchResults: LyricCandidateDto[] = [];
let mediaTranslating = false;
let mediaLastTrackKey = "";
let mediaLastActiveIdx = -2;
let mediaLastCapsuleLineKey = "";
let mediaCopyToast = "";
let mediaCopyToastTimer: number | null = null;
let mediaUserScrollLockUntil = 0;
let mediaUserScrollTop: number | null = null;
let mediaProgrammaticScrollUntil = 0;
let mediaScrollResumeTimer: number | null = null;

function clearMediaUserScrollLock() {
  mediaUserScrollLockUntil = 0;
  mediaUserScrollTop = null;
  if (mediaScrollResumeTimer !== null) {
    window.clearTimeout(mediaScrollResumeTimer);
    mediaScrollResumeTimer = null;
  }
}

function scrollLyricsBoxToActive(box: HTMLElement, smooth: boolean) {
  const activeEl = box.querySelector<HTMLElement>(".media-lyric-line.is-active");
  if (!activeEl) return;
  mediaProgrammaticScrollUntil = performance.now() + (smooth ? 550 : 120);
  if (smooth) {
    activeEl.scrollIntoView({ block: "center", behavior: "smooth" });
  } else {
    const prevBehavior = box.style.scrollBehavior;
    box.style.scrollBehavior = "auto";
    box.scrollTop = Math.max(0, activeEl.offsetTop - (box.clientHeight - activeEl.offsetHeight) / 2);
    box.style.scrollBehavior = prevBehavior;
  }
}

function markUserLyricsScroll(box: HTMLElement) {
  mediaUserScrollLockUntil = performance.now() + 2000;
  mediaUserScrollTop = box.scrollTop;
  if (mediaScrollResumeTimer !== null) {
    window.clearTimeout(mediaScrollResumeTimer);
    mediaScrollResumeTimer = null;
  }
  const m = state?.module_data["media-smtc"] as MediaSmtcPayload | undefined;
  if (m?.playback_status !== "playing") {
    return;
  }
  mediaScrollResumeTimer = window.setTimeout(() => {
    mediaScrollResumeTimer = null;
    mediaUserScrollLockUntil = 0;
    mediaUserScrollTop = null;
    const liveBox = document.querySelector<HTMLElement>(".media-lyrics-box");
    if (liveBox && liveBox.isConnected) {
      scrollLyricsBoxToActive(liveBox, true);
    }
  }, 2000);
}

async function copyTextToClipboard(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fallback below for no-activate WebView2 windows.
  }
  try {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.setAttribute("readonly", "true");
    ta.style.position = "fixed";
    ta.style.left = "-9999px";
    ta.style.top = "0";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand("copy");
    document.body.removeChild(ta);
    return ok;
  } catch {
    return false;
  }
}

function mediaPosSecs(m: MediaSmtcPayload): number {
  let pos = m.position_secs || 0;
  if (m.playback_status === "playing" && m.position_updated_at_ms > 0) {
    pos += Math.max(0, (Date.now() - m.position_updated_at_ms) / 1000);
  }
  pos += (m.offset_ms || 0) / 1000;
  if (m.duration_secs > 1) {
    pos = Math.min(pos, m.duration_secs);
  }
  return Math.max(0, pos);
}

function mediaActiveLineIdx(m: MediaSmtcPayload, posSecs: number): number {
  if (!m.lines || m.lines.length === 0) return -1;
  let lo = 0;
  let hi = m.lines.length - 1;
  let best = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (m.lines[mid].time_secs <= posSecs + 0.08) {
      best = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return best;
}

function formatMediaMmSs(secs: number): string {
  const s = Math.max(0, Math.floor(secs || 0));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}`;
}

function patchMediaSettings(patch: Record<string, unknown>) {
  if (!state) return;
  const cur = (state.config.modules["media-smtc"]?.settings ?? {}) as Record<string, unknown>;
  const next = { ...cur, ...patch };
  if (!state.config.modules["media-smtc"]) {
    state.config.modules["media-smtc"] = { enabled: true, settings: next };
  } else {
    state.config.modules["media-smtc"].settings = next;
  }
  void invoke("set_module_settings", { moduleId: "media-smtc", settings: next });
}

function buildCapsuleLyricRows(
  m: MediaSmtcPayload,
  targetRows: number
): { kind: "roma" | "main" | "trans" | "next" | "sub"; text: string }[] {
  const pos = mediaPosSecs(m);
  const idx = m.lyrics_status === "synced" ? mediaActiveLineIdx(m, pos) : -1;
  const activeLine = idx >= 0 ? m.lines[idx] : null;
  const fallbackTitle = m.artist ? `${m.title} - ${m.artist}` : m.title;
  const main = activeLine?.text?.trim() || fallbackTitle || m.title;
  const roma = m.show_roma ? (activeLine?.roma?.trim() || "") : "";
  const trans = m.show_trans ? (activeLine?.trans?.trim() || "") : "";
  const next1 = idx >= 0 ? (m.lines[idx + 1]?.text?.trim() || "") : "";
  const next2 = idx >= 0 ? (m.lines[idx + 2]?.text?.trim() || "") : "";

  if (targetRows >= 3) {
    if (roma && trans) {
      return [
        { kind: "roma", text: roma },
        { kind: "main", text: main },
        { kind: "trans", text: trans },
      ];
    }
    if (trans && next1) {
      return [
        { kind: "main", text: main },
        { kind: "trans", text: trans },
        { kind: "next", text: next1 },
      ];
    }
    if (roma && next1) {
      return [
        { kind: "roma", text: roma },
        { kind: "main", text: main },
        { kind: "next", text: next1 },
      ];
    }
    if (next1 && next2) {
      return [
        { kind: "main", text: main },
        { kind: "next", text: next1 },
        { kind: "next", text: next2 },
      ];
    }
  }

  if (targetRows >= 2) {
    if (trans) {
      return [
        { kind: "main", text: main },
        { kind: "trans", text: trans },
      ];
    }
    if (roma) {
      return [
        { kind: "roma", text: roma },
        { kind: "main", text: main },
      ];
    }
    if (next1) {
      return [
        { kind: "main", text: main },
        { kind: "next", text: next1 },
      ];
    }
    if (fallbackTitle && fallbackTitle !== main) {
      return [
        { kind: "main", text: main },
        { kind: "sub", text: fallbackTitle },
      ];
    }
  }

  return [{ kind: "main", text: main }];
}

function syncMediaLiveDom() {
  if (!state) return;
  const m = state.module_data["media-smtc"] as MediaSmtcPayload | undefined;
  if (!m || !m.has_session) return;

  const pos = mediaPosSecs(m);
  const activeIdx = m.lyrics_status === "synced" ? mediaActiveLineIdx(m, pos) : -1;

  // Update capsule only when active line changes (zero DOM churn).
  if (morphPhase === "collapsed") {
    const lineKey = `${m.track_key}|${activeIdx}|${m.capsule_lyrics_mode}|${m.capsule_lyrics_enabled}|${m.hide_lyrics_when_paused}|${m.overlay_max_lines}|${m.overlay_enabled}|${m.show_roma}|${m.show_trans}|${m.playback_status}`;
    if (lineKey !== mediaLastCapsuleLineKey) {
      mediaLastCapsuleLineKey = lineKey;
      updateCapsuleClockAndChips();
      syncDynamicCapsuleSize();
    }
  }

  // Update progress & active line in expanded card smoothly without rebuilding DOM.
  if (morphPhase === "open" || morphPhase === "opening") {
    const progFill = document.querySelector<HTMLElement>(".media-prog-fill");
    const posLabel = document.querySelector<HTMLElement>("#media-pos-label");
    if (progFill && m.duration_secs > 1) {
      const pct = Math.max(0, Math.min(100, (pos / m.duration_secs) * 100));
      progFill.style.width = `${pct.toFixed(2)}%`;
    }
    if (posLabel) {
      posLabel.textContent = formatMediaMmSs(pos);
    }
    if (activeIdx !== mediaLastActiveIdx) {
      mediaLastActiveIdx = activeIdx;
      const box = document.querySelector<HTMLElement>(".media-lyrics-box");
      if (box) {
        box.querySelectorAll<HTMLElement>(".media-lyric-line").forEach((el) => {
          const idx = Number(el.dataset.lineIdx);
          const isAct = idx === activeIdx;
          el.classList.toggle("is-active", isAct);
        });
        if (performance.now() >= mediaUserScrollLockUntil) {
          scrollLyricsBoxToActive(box, true);
        }
      }
    }
  }
}

function renderMediaSmtcCard(card: HTMLElement, mod: ModuleStatus, fullPage: boolean) {
  const m = state?.module_data["media-smtc"] as MediaSmtcPayload | undefined;
  if (!m || !m.has_session) {
    delete card.dataset.mediaRenderKey;
    card.innerHTML = `
      <div class="card-head">
        <div class="card-title"><span class="np-icon">${icon("lyrics", 14)}</span><span>媒体与歌词</span></div>
        <button type="button" class="np-btn mini" id="btn-media-cfg">${icon("settings", 12)}</button>
      </div>
      <div class="media-lyric-empty" style="padding:36px 12px">
        <div style="font-weight:700;margin-bottom:4px">暂未检测到音乐播放</div>
        <div>打开 Spotify、网易云、QQ 音乐、汽水、酷狗、酷我、波点、Any Listen 等播放器后自动显示歌词与控制</div>
      </div>
    `;
    card.querySelector("#btn-media-cfg")?.addEventListener("click", () => {
      void invoke("open_onboarding", { step: 2, section: "media-smtc" });
    });
    if (!fullPage) bindCompactExpand(card);
    return;
  }

  if (m.track_key !== mediaLastTrackKey) {
    mediaLastTrackKey = m.track_key;
    mediaLastActiveIdx = -2;
    mediaTranslating = false;
    mediaSearchResults = [];
    clearMediaUserScrollLock();
  }
  if (m.has_trans && mediaTranslating) {
    mediaTranslating = false;
  }

  const renderKey = [
    m.track_key,
    m.title,
    m.artist,
    m.album,
    m.cover_data_url ? m.cover_data_url.length : 0,
    m.source_app,
    m.playback_status,
    m.duration_secs,
    m.offset_ms,
    m.lyrics_status,
    m.lines?.length ?? 0,
    m.show_trans ? 1 : 0,
    m.show_roma ? 1 : 0,
    m.has_trans ? 1 : 0,
    m.has_roma ? 1 : 0,
    m.is_ad_or_podcast ? 1 : 0,
    m.timeline_mode,
    m.capsule_lyrics_mode,
    m.capsule_lyrics_enabled === false ? 0 : 1,
    m.overlay_max_lines,
    m.overlay_enabled ? 1 : 0,
    m.overlay_locked ? 1 : 0,
    mediaSearchOpen ? 1 : 0,
    mediaSearchLoading ? 1 : 0,
    mediaSearchResults.length,
    m.candidates?.length ?? 0,
    mediaTranslating ? 1 : 0,
    mediaCopyToast,
    fullPage ? 1 : 0,
  ].join("\u0001");

  if (card.dataset.mediaRenderKey === renderKey && card.querySelector(".media-card")) {
    syncMediaLiveDom();
    return;
  }
  card.dataset.mediaRenderKey = renderKey;

  const isPlaying = m.playback_status === "playing";
  const pos = mediaPosSecs(m);
  const pct = m.duration_secs > 1 ? Math.max(0, Math.min(100, (pos / m.duration_secs) * 100)) : 0;
  const activeIdx = m.lyrics_status === "synced" ? mediaActiveLineIdx(m, pos) : -1;
  mediaLastActiveIdx = activeIdx;

  const sourceLabel = formatMediaSourceLabel(m.source_app);
  const capMode: "compact" | "wide" =
    m.capsule_lyrics_mode === "wide" || m.capsule_lyrics_mode === "stacked"
      ? "wide"
      : "compact";
  const capModeLabel = capMode === "wide" ? "加宽" : "紧凑";
  const nextCapMode: CapsuleLyricsMode = capMode === "compact" ? "wide" : "compact";
  const maxLines = Math.max(1, Math.min(3, m.overlay_max_lines || 2));
  const nextMaxLines = maxLines === 1 ? 2 : maxLines === 2 ? 3 : 1;
  const capModeDisabled = maxLines >= 2;
  const capLyricsOn = m.capsule_lyrics_enabled !== false;

  const coverHtml = m.cover_data_url
    ? `<img class="media-cover is-clickable" id="media-cover-activate" src="${escResHtml(m.cover_data_url)}" alt="cover" title="点击唤起当前播放器" />`
    : `<div class="media-cover is-clickable" id="media-cover-activate" title="点击唤起当前播放器">${icon("music", 18)}</div>`;

  let lyricsInner = "";
  if (m.is_ad_or_podcast || m.lyrics_status === "skipped") {
    lyricsInner = `<div class="media-lyric-empty">广告或长播客，已跳过歌词检索</div>`;
  } else if (m.lyrics_status === "loading") {
    lyricsInner = `<div class="media-lyric-empty">正在检索歌词…</div>`;
  } else if (!m.lines || m.lines.length === 0) {
    lyricsInner = `<div class="media-lyric-empty">未找到匹配歌词，可点击下方「换词」手动搜索</div>`;
  } else {
    lyricsInner = m.lines
      .map((line, i) => {
        const isAct = i === activeIdx;
        const romaHtml =
          m.show_roma && line.roma ? `<div class="ml-roma">${escResHtml(line.roma)}</div>` : "";
        const transHtml =
          m.show_trans && line.trans ? `<div class="ml-trans">${escResHtml(line.trans)}</div>` : "";
        return `<div class="media-lyric-line${isAct ? " is-active" : ""}" data-line-idx="${i}" data-line-time="${line.time_secs}">
          ${romaHtml}
          <div class="ml-main">${escResHtml(line.text)}</div>
          ${transHtml}
        </div>`;
      })
      .join("");
  }

  const candList = mediaSearchResults.length > 0 ? mediaSearchResults : m.candidates;
  const searchDrawerHtml = mediaSearchOpen
    ? `
      <div class="media-search-drawer">
        <div class="media-search-row">
          <input id="media-search-input" class="np-input" type="text" placeholder="搜索歌名 歌手" value="${escResHtml(mediaSearchQuery || `${m.title} ${m.artist}`.trim())}" style="flex:1;height:24px;font-size:11px" />
          <button type="button" id="btn-media-do-search" class="np-btn mini">${mediaSearchLoading ? "…" : "搜索"}</button>
          <button type="button" id="btn-media-close-search" class="np-btn mini">${icon("close", 11)}</button>
        </div>
        <div class="media-cand-list">
          ${
            candList && candList.length > 0
              ? candList
                  .slice(0, 8)
                  .map(
                    (c, idx) => `
                <button type="button" class="media-cand-item" data-cand-idx="${idx}">
                  <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${escResHtml(c.title)} — ${escResHtml(c.artist)}</span>
                  <span class="media-badge">${escResHtml(c.provider.toUpperCase())}</span>
                </button>`
                  )
                  .join("")
              : `<div class="media-lyric-empty" style="padding:8px">暂无候选结果</div>`
          }
        </div>
      </div>
    `
    : "";

  const offsetText = m.offset_ms ? `${m.offset_ms > 0 ? "+" : ""}${(m.offset_ms / 1000).toFixed(1)}s` : "0s";

  let hintBarHtml = "";
  if (m.lines && m.lines.length > 0 && !m.is_ad_or_podcast && m.lyrics_status !== "loading") {
    const hasKana = m.lines.some((l) => /[\u3040-\u30FF]/.test(l.text));
    const hasHan = m.lines.some((l) => /[\u4E00-\u9FFF]/.test(l.text));
    const hasLatinWord = m.lines.some((l) => /[a-zA-Z]{3,}/.test(l.text));
    const isPureZh = !hasKana && hasHan && !hasLatinWord;
    const hintParts: string[] = [];
    if (m.show_trans && !m.has_trans && !isPureZh) {
      hintParts.push("暂无中文翻译（可点「机翻」或「换词」）");
    }
    if (m.show_roma && !m.has_roma && hasKana) {
      hintParts.push("暂无罗马音（可点「换词」切换其他歌词源）");
    }
    if (hintParts.length > 0) {
      hintBarHtml = `<div class="media-hint-bar"><span>${escResHtml(hintParts.join(" · "))}</span></div>`;
    }
  }

  if (performance.now() < mediaUserScrollLockUntil) {
    const prevBox = card.querySelector<HTMLElement>(".media-lyrics-box");
    if (prevBox) {
      mediaUserScrollTop = prevBox.scrollTop;
    }
  }

  card.innerHTML = `
    <div class="media-card">
      <div class="media-head">
        ${coverHtml}
        <div id="media-meta-copy" class="media-meta is-copyable" title="点击复制歌名与歌手">
          <div class="media-title" title="${escResHtml(m.title)}">${escResHtml(m.title)}</div>
          <div class="media-sub">
            <span style="overflow:hidden;text-overflow:ellipsis">${escResHtml(m.artist || m.album || "未知歌手")}</span>
            <span class="media-badge">${escResHtml(sourceLabel)}</span>
            ${m.timeline_mode === "local_fallback" ? `<span class="media-badge" title="当前播放器未返回实时进度，使用本地计时">本地计时</span>` : ""}
            ${mediaCopyToast ? `<span class="media-badge" style="color:var(--np-accent);border-color:var(--np-accent)">${escResHtml(mediaCopyToast)}</span>` : ""}
          </div>
        </div>
        <div class="media-ctrls">
          <button type="button" class="np-btn mini" id="btn-media-prev" title="上一首">${icon("prev", 12)}</button>
          <button type="button" class="np-btn mini is-primary" id="btn-media-toggle" title="${isPlaying ? "暂停" : "播放"}">${icon(isPlaying ? "pause" : "play", 12)}</button>
          <button type="button" class="np-btn mini" id="btn-media-next" title="下一首">${icon("next", 12)}</button>
        </div>
      </div>

      <div class="media-prog-row">
        <span id="media-pos-label">${formatMediaMmSs(pos)}</span>
        <div class="media-prog-bar" id="media-prog-bar" title="点击跳转进度">
          <div class="media-prog-fill" style="width:${pct.toFixed(2)}%"></div>
        </div>
        <span>${formatMediaMmSs(m.duration_secs)}</span>
      </div>

      ${hintBarHtml}
      <div class="media-lyrics-box">${lyricsInner}</div>

      ${searchDrawerHtml}

      <div class="media-toolbar">
        <div class="media-tool-group">
          <button type="button" class="np-btn mini media-tool-btn${m.show_trans ? " is-on" : ""}" id="btn-media-trans" title="显示/隐藏中文翻译">译</button>
          <button type="button" class="np-btn mini media-tool-btn${m.show_roma ? " is-on" : ""}" id="btn-media-roma" title="显示/隐藏日文罗马音">罗</button>
          ${
            !m.has_trans && m.lines.length > 0 && !m.is_ad_or_podcast
              ? `<button type="button" class="np-btn mini" id="btn-media-mt" title="按需机翻当前曲目并缓存"${mediaTranslating ? " disabled" : ""}>${mediaTranslating ? "翻译中" : "机翻"}</button>`
              : ""
          }
          <button type="button" class="np-btn mini" id="btn-media-off-minus" title="歌词提前 0.5s">-0.5s</button>
          <span style="font-family:var(--font-mono);font-size:9px;color:var(--np-ink-muted);min-width:26px;text-align:center">${offsetText}</span>
          <button type="button" class="np-btn mini" id="btn-media-off-plus" title="歌词延后 0.5s">+0.5s</button>
        </div>
        <div class="media-tool-group">
          <button type="button" class="np-btn mini" id="btn-media-lines" title="切换灵动岛与桌面歌词行数：1行 / 2行 / 3行">${maxLines}行</button>
          <button type="button" class="np-btn mini" id="btn-media-cap-mode" title="${capModeDisabled ? "2/3 行模式自动展开多行歌词，此项仅 1 行模式生效" : "切换胶囊歌词格式：紧凑 / 加宽"}"${capModeDisabled ? ' disabled style="opacity:0.45;cursor:not-allowed"' : ""}>${capModeLabel}</button>
          <button type="button" class="np-btn mini media-tool-btn${mediaSearchOpen ? " is-on" : ""}" id="btn-media-search" title="手动搜索/换词">换词</button>
          <button type="button" class="np-btn mini media-tool-btn${capLyricsOn ? " is-on" : ""}" id="btn-media-cap-toggle" title="${m.overlay_enabled ? "灵动岛歌词开关（桌面歌词开启时自动隐藏）" : "开启/关闭灵动岛胶囊歌词"}">岛词</button>
          <button type="button" class="np-btn mini media-tool-btn${m.overlay_enabled ? " is-on" : ""}" id="btn-media-overlay" title="开启/关闭独立桌面歌词浮窗">桌面词</button>
          ${
            m.overlay_enabled && m.overlay_locked
              ? `<button type="button" class="np-btn mini" id="btn-media-unlock" title="解锁桌面歌词鼠标穿透">解锁</button>`
              : ""
          }
          <button type="button" class="np-btn mini" id="btn-media-cfg" title="设置">${icon("settings", 11)}</button>
        </div>
      </div>
    </div>
  `;

  if (!fullPage) bindCompactExpand(card);

  card.querySelector("#media-cover-activate")?.addEventListener("click", (e) => {
    e.stopPropagation();
    if (m.source_app) {
      void invoke("media_activate_player", { sourceApp: m.source_app });
    }
  });

  card.querySelector("#media-meta-copy")?.addEventListener("click", (e) => {
    e.stopPropagation();
    const text = m.artist ? `${m.title} - ${m.artist}` : m.title;
    void copyTextToClipboard(text).then((ok) => {
      if (!ok) return;
      capMascot.react("happy");
      headerMascot.react("happy");
      mediaCopyToast = "已复制";
      if (mediaCopyToastTimer !== null) {
        window.clearTimeout(mediaCopyToastTimer);
      }
      if (card.isConnected) {
        renderMediaSmtcCard(card, mod, fullPage);
      }
      mediaCopyToastTimer = window.setTimeout(() => {
        mediaCopyToastTimer = null;
        mediaCopyToast = "";
        if (card.isConnected) {
          renderMediaSmtcCard(card, mod, fullPage);
        }
      }, 1200);
    });
  });

  card.querySelector("#btn-media-prev")?.addEventListener("click", () => {
    void invoke("media_control", { action: "previous" });
  });
  card.querySelector("#btn-media-toggle")?.addEventListener("click", () => {
    void invoke("media_control", { action: "play_pause" });
  });
  card.querySelector("#btn-media-next")?.addEventListener("click", () => {
    void invoke("media_control", { action: "next" });
  });
  card.querySelector("#media-prog-bar")?.addEventListener("click", (e) => {
    if (m.duration_secs <= 1) return;
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const frac = Math.max(0, Math.min(1, ((e as MouseEvent).clientX - rect.left) / rect.width));
    void invoke("media_control", { action: "seek", value: frac * m.duration_secs });
  });
  card.querySelectorAll<HTMLElement>(".media-lyric-line").forEach((el) => {
    el.addEventListener("click", () => {
      const t = Number(el.dataset.lineTime);
      if (Number.isFinite(t)) {
        clearMediaUserScrollLock();
        void invoke("media_control", { action: "seek", value: t });
      }
    });
  });
  const lyricsBox = card.querySelector<HTMLElement>(".media-lyrics-box");
  if (lyricsBox) {
    if (performance.now() < mediaUserScrollLockUntil && mediaUserScrollTop !== null) {
      mediaProgrammaticScrollUntil = performance.now() + 120;
      lyricsBox.scrollTop = mediaUserScrollTop;
    } else {
      scrollLyricsBoxToActive(lyricsBox, false);
    }
    const onUserInteract = () => markUserLyricsScroll(lyricsBox);
    lyricsBox.addEventListener("wheel", onUserInteract, { passive: true });
    lyricsBox.addEventListener("touchmove", onUserInteract, { passive: true });
    lyricsBox.addEventListener("pointerdown", onUserInteract);
    lyricsBox.addEventListener(
      "scroll",
      () => {
        if (performance.now() > mediaProgrammaticScrollUntil) {
          markUserLyricsScroll(lyricsBox);
        }
      },
      { passive: true }
    );
  }

  card.querySelector("#btn-media-trans")?.addEventListener("click", () => {
    patchMediaSettings({ show_trans: !m.show_trans });
  });
  card.querySelector("#btn-media-roma")?.addEventListener("click", () => {
    patchMediaSettings({ show_roma: !m.show_roma });
  });
  card.querySelector("#btn-media-mt")?.addEventListener("click", () => {
    mediaTranslating = true;
    renderMediaSmtcCard(card, mod, fullPage);
    void invoke("media_lyrics_translate_current", { trackKey: m.track_key });
  });
  card.querySelector("#btn-media-off-minus")?.addEventListener("click", () => {
    void invoke("media_lyrics_set_offset", { trackKey: m.track_key, offsetMs: (m.offset_ms || 0) - 500 });
  });
  card.querySelector("#btn-media-off-plus")?.addEventListener("click", () => {
    void invoke("media_lyrics_set_offset", { trackKey: m.track_key, offsetMs: (m.offset_ms || 0) + 500 });
  });
  card.querySelector("#btn-media-lines")?.addEventListener("click", () => {
    patchMediaSettings({ overlay_max_lines: nextMaxLines });
  });
  card.querySelector("#btn-media-cap-mode")?.addEventListener("click", () => {
    if (capModeDisabled) return;
    patchMediaSettings({ capsule_lyrics_mode: nextCapMode });
  });
  card.querySelector("#btn-media-cap-toggle")?.addEventListener("click", () => {
    patchMediaSettings({ capsule_lyrics_enabled: !capLyricsOn });
  });
  card.querySelector("#btn-media-overlay")?.addEventListener("click", () => {
    void invoke("lyrics_overlay_set_visible", { visible: !m.overlay_enabled });
  });
  card.querySelector("#btn-media-unlock")?.addEventListener("click", () => {
    void invoke("lyrics_overlay_set_locked", { locked: false });
  });
  card.querySelector("#btn-media-cfg")?.addEventListener("click", () => {
    void invoke("open_onboarding", { step: 2, section: "media-smtc" });
  });
  card.querySelector("#btn-media-search")?.addEventListener("click", () => {
    mediaSearchOpen = !mediaSearchOpen;
    if (!mediaSearchOpen) {
      void invoke("set_island_input_active", { active: false });
    }
    renderMediaSmtcCard(card, mod, fullPage);
    if (mediaSearchOpen) {
      const inp = card.querySelector<HTMLInputElement>("#media-search-input");
      void invoke("set_island_input_active", { active: true });
      inp?.focus();
    }
  });
  const closeSearch = () => {
    mediaSearchOpen = false;
    void invoke("set_island_input_active", { active: false });
    renderMediaSmtcCard(card, mod, fullPage);
  };
  card.querySelector("#btn-media-close-search")?.addEventListener("click", closeSearch);
  const searchInput = card.querySelector<HTMLInputElement>("#media-search-input");
  searchInput?.addEventListener("focus", () => {
    void invoke("set_island_input_active", { active: true });
  });
  searchInput?.addEventListener("blur", () => {
    window.setTimeout(() => {
      if (!hasActiveTextInput()) {
        void invoke("set_island_input_active", { active: false });
      }
    }, 0);
  });
  const runSearch = () => {
    const q = (searchInput?.value ?? "").trim();
    if (!q) return;
    mediaSearchQuery = q;
    mediaSearchLoading = true;
    renderMediaSmtcCard(card, mod, fullPage);
    void invoke<LyricCandidateDto[]>("media_lyrics_search", { query: q })
      .then((res) => {
        mediaSearchResults = res ?? [];
      })
      .finally(() => {
        mediaSearchLoading = false;
        renderMediaSmtcCard(card, mod, fullPage);
      });
  };
  card.querySelector("#btn-media-do-search")?.addEventListener("click", runSearch);
  searchInput?.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      runSearch();
    } else if (e.key === "Escape") {
      closeSearch();
    }
  });
  card.querySelectorAll<HTMLButtonElement>("[data-cand-idx]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const idx = Number(btn.dataset.candIdx);
      const picked = candList[idx];
      if (!picked) return;
      mediaSearchOpen = false;
      void invoke("set_island_input_active", { active: false });
      void invoke("media_lyrics_select_candidate", {
        trackKey: m.track_key,
        provider: picked.provider,
        providerTrackId: picked.provider_track_id,
      });
    });
  });
}

function renderCardInto(card: HTMLElement, mod: ModuleStatus, fullPage: boolean) {
  card.classList.toggle("compact-card", !fullPage);
  if (mod.manifest.id !== "live-pay") {
    delete card.dataset.lpMode;
    delete card.dataset.lpStatus;
    delete card.dataset.lpMasked;
    delete card.dataset.lpHours;
  }
  switch (mod.manifest.id) {
    case "sysinfo":
      renderSysinfoCard(card, mod, fullPage);
      break;
    case "wireless-battery":
      renderBatteryCard(card, mod, fullPage);
      break;
    case "weather":
      renderWeatherCard(card, mod, fullPage);
      break;
    case "pomodoro-focus":
      renderPomodoroCard(card, mod, fullPage);
      break;
    case "health-reminder":
      renderHealthCard(card, mod, fullPage);
      break;
    case "clipboard-shelf":
      renderClipboardShelfCard(card, mod, fullPage);
      break;
    case "ai-quota":
      renderAiQuotaCard(card, mod, fullPage);
      break;
    case "ai-agent-hud":
      renderAiAgentHudCard(card, mod, fullPage);
      break;
    case "live-pay":
      renderLivePayCard(card, mod, fullPage);
      break;
    case "word-cards":
      renderWordCardsCard(card, mod, fullPage);
      break;
    case "media-smtc":
      renderMediaSmtcCard(card, mod, fullPage);
      break;
    default:
      break;
  }
}

function renderCard(mod: ModuleStatus) {
  const card = cardsEl.querySelector<HTMLElement>(`.card[data-module-id="${mod.manifest.id}"]`);
  if (!card) return;
  renderCardInto(card, mod, false);
}

function renderPagerFooter(enabledModules: ModuleStatus[], activeId: string) {
  const showShortcuts = state?.config.general.show_page_shortcuts !== false;
  const key = `${enabledModules.map((m) => m.manifest.id).join(",")}|${activeId}|${showShortcuts}`;
  if (key === lastPagerFooterKey) {
    return;
  }
  lastPagerFooterKey = key;

  if (enabledModules.length <= 1) {
    pagerFooter.style.display = "none";
    pagerFooter.innerHTML = "";
    return;
  }

  pagerFooter.style.display = "flex";
  const dotsHtml = enabledModules
    .map(
      (m) =>
        `<button class="pager-dot${m.manifest.id === activeId ? " is-active" : ""}" data-page-id="${escapeHtml(m.manifest.id)}" title="${escapeHtml(m.manifest.name)}"></button>`
    )
    .join("");
  const tabsHtml = showShortcuts
    ? enabledModules
        .map(
          (m) =>
            `<button class="pager-tab-btn${m.manifest.id === activeId ? " is-active" : ""}" data-page-id="${escapeHtml(m.manifest.id)}" title="${escapeHtml(m.manifest.name)}">${icon(moduleTabIcon(m.manifest.id), 12)}</button>`
        )
        .join("")
    : "";

  pagerFooter.innerHTML = showShortcuts
    ? `<div class="pager-dots">${dotsHtml}</div><span class="pager-sep" aria-hidden="true"></span><div class="pager-shortcuts">${tabsHtml}</div>`
    : `<div class="pager-dots">${dotsHtml}</div>`;

  pagerFooter.querySelectorAll<HTMLButtonElement>("[data-page-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const targetId = btn.dataset.pageId;
      if (targetId) {
        jumpPagerTo(targetId);
      }
    });
  });
}

function animatePagerSlide(dir: 1 | -1) {
  pagerCard.getAnimations().forEach((a) => a.cancel());
  pagerCard.animate(
    [
      { opacity: 0.25, transform: `translate3d(${dir * 26}px, 0, 0)` },
      { opacity: 1, transform: "translate3d(0, 0, 0)" },
    ],
    { duration: 220, easing: "cubic-bezier(0.2, 0, 0, 1)" }
  );
}

function jumpPagerTo(targetId: string, dirHint?: 1 | -1) {
  const enabledModules = getEnabledModules();
  if (enabledModules.length === 0) return;
  const curIdx = enabledModules.findIndex((m) => m.manifest.id === activePageModuleId);
  const nextIdx = enabledModules.findIndex((m) => m.manifest.id === targetId);
  if (nextIdx < 0 || nextIdx === curIdx) return;
  const dir: 1 | -1 = dirHint ?? (curIdx >= 0 && nextIdx < curIdx ? -1 : 1);
  activePageModuleId = targetId;
  rememberActivePage(targetId);
  renderCards(undefined, { skipCapsule: true });
  if (currentLayoutMode() === "single") {
    animatePagerSlide(dir);
  }
}

function turnPager(dir: 1 | -1) {
  const enabledModules = getEnabledModules();
  if (enabledModules.length < 2) return;
  const curIdx = Math.max(
    0,
    enabledModules.findIndex((m) => m.manifest.id === activePageModuleId)
  );
  const nextIdx = (curIdx + dir + enabledModules.length) % enabledModules.length;
  jumpPagerTo(enabledModules[nextIdx].manifest.id, dir);
}

function setDisplay(el: HTMLElement, val: string) {
  if (el.style.display !== val) {
    el.style.display = val;
  }
}

function scrollChildIntoContainer(
  container: HTMLElement,
  child: HTMLElement | null,
  axis: "x" | "y",
  smooth = false
) {
  if (!child) return;
  const cRect = container.getBoundingClientRect();
  const eRect = child.getBoundingClientRect();
  if (cRect.width <= 0 && cRect.height <= 0) return;
  const behavior: ScrollBehavior = smooth ? "smooth" : "auto";
  if (axis === "y") {
    let nextTop = container.scrollTop;
    if (eRect.top < cRect.top) {
      nextTop -= cRect.top - eRect.top;
    } else if (eRect.bottom > cRect.bottom) {
      nextTop += eRect.bottom - cRect.bottom;
    }
    if (Math.abs(nextTop - container.scrollTop) >= 1) {
      container.scrollTo({ top: Math.max(0, nextTop), behavior });
    }
  } else {
    let nextLeft = container.scrollLeft;
    if (eRect.left < cRect.left) {
      nextLeft -= cRect.left - eRect.left;
    } else if (eRect.right > cRect.right) {
      nextLeft += eRect.right - cRect.right;
    }
    if (Math.abs(nextLeft - container.scrollLeft) >= 1) {
      container.scrollTo({ left: Math.max(0, nextLeft), behavior });
    }
  }
}

function renderCards(onlyModuleId?: string, opts?: { skipCapsule?: boolean }) {
  if (!state) return;
  const enabledModules = getEnabledModules();
  const layout = currentLayoutMode();
  if (shell.dataset.layout !== layout) {
    shell.dataset.layout = layout;
  }
  updateHeaderButtonIcons();

  if (enabledModules.length === 0 || layout === "grid" || layout === "stack" || layout === "bento") {
    setDisplay(cardsEl, "grid");
    setDisplay(pagerShell, "none");
    setDisplay(sidebarShell, "none");
    setDisplay(tabsShell, "none");
    cardsEl.dataset.layout = layout;
    if (layout === "bento" && enabledModules.length > 0) {
      const hero =
        enabledModules.find((m) => m.manifest.id === bentoHeroId) ?? enabledModules[0];
      bentoHeroId = hero.manifest.id;
      const ordered = [hero, ...enabledModules.filter((m) => m.manifest.id !== hero.manifest.id)];
      ensureCardContainers(ordered);
      ordered.forEach((mod, idx) => {
        const card = cardsEl.querySelector<HTMLElement>(`.card[data-module-id="${mod.manifest.id}"]`);
        if (!card) return;
        card.classList.toggle("is-bento-hero", idx === 0);
        if (!onlyModuleId || mod.manifest.id === onlyModuleId) {
          renderCardInto(card, mod, idx === 0);
          if (idx > 0) {
            card.querySelector(".card-title")?.addEventListener("click", (e) => {
              if ((e.target as HTMLElement).closest("button")) return;
              bentoHeroId = mod.manifest.id;
              lastRenderedModuleIds = "";
              renderCards();
            });
          }
        }
      });
    } else {
      ensureCardContainers(enabledModules);
      for (const mod of enabledModules) {
        const card = cardsEl.querySelector<HTMLElement>(`.card[data-module-id="${mod.manifest.id}"]`);
        if (card) card.classList.remove("is-bento-hero");
        if (!onlyModuleId || mod.manifest.id === onlyModuleId) {
          renderCard(mod);
        }
      }
    }
  } else if (layout === "sidebar") {
    setDisplay(cardsEl, "none");
    setDisplay(pagerShell, "none");
    setDisplay(sidebarShell, "flex");
    setDisplay(tabsShell, "none");
    const activeMod =
      enabledModules.find((m) => m.manifest.id === activePageModuleId) ?? enabledModules[0];
    activePageModuleId = activeMod.manifest.id;
    rememberActivePage(activeMod.manifest.id);

    const railKey = enabledModules.map((m) => m.manifest.id).join(",");
    if (railKey !== lastSidebarModulesKey) {
      lastSidebarModulesKey = railKey;
      sidebarRail.innerHTML = enabledModules
        .map(
          (m) => `<button class="sidebar-rail-btn${m.manifest.id === activeMod.manifest.id ? " is-active" : ""}" data-rail-id="${escapeHtml(m.manifest.id)}">
          ${icon(moduleTabIcon(m.manifest.id), 13)}
          <span style="overflow:hidden;text-overflow:ellipsis">${escapeHtml(m.manifest.name)}</span>
        </button>`
        )
        .join("");
    } else {
      sidebarRail.querySelectorAll<HTMLButtonElement>("[data-rail-id]").forEach((btn) => {
        const active = btn.dataset.railId === activeMod.manifest.id;
        btn.classList.toggle("is-active", active);
      });
    }
    if (!onlyModuleId && (morphPhase === "open" || morphPhase === "opening")) {
      scrollChildIntoContainer(
        sidebarRail,
        sidebarRail.querySelector<HTMLButtonElement>(".sidebar-rail-btn.is-active"),
        "y",
        false
      );
    }

    if (onlyModuleId && onlyModuleId !== activeMod.manifest.id) {
      if (!opts?.skipCapsule) {
        updateCapsuleClockAndChips();
      }
      return;
    }

    sidebarCard.dataset.moduleId = activeMod.manifest.id;
    renderCardInto(sidebarCard, activeMod, true);
  } else if (layout === "tabs") {
    setDisplay(cardsEl, "none");
    setDisplay(pagerShell, "none");
    setDisplay(sidebarShell, "none");
    setDisplay(tabsShell, "flex");
    const activeMod =
      enabledModules.find((m) => m.manifest.id === activePageModuleId) ?? enabledModules[0];
    activePageModuleId = activeMod.manifest.id;
    rememberActivePage(activeMod.manifest.id);

    const stripKey = enabledModules.map((m) => m.manifest.id).join(",");
    if (stripKey !== lastTabsModulesKey) {
      lastTabsModulesKey = stripKey;
      tabsStrip.innerHTML = enabledModules
        .map(
          (m) => `<button class="tabs-strip-btn${m.manifest.id === activeMod.manifest.id ? " is-active" : ""}" data-strip-id="${escapeHtml(m.manifest.id)}">
          ${icon(moduleTabIcon(m.manifest.id), 11)}
          <span>${escapeHtml(m.manifest.name)}</span>
        </button>`
        )
        .join("");
    } else {
      tabsStrip.querySelectorAll<HTMLButtonElement>("[data-strip-id]").forEach((btn) => {
        const active = btn.dataset.stripId === activeMod.manifest.id;
        btn.classList.toggle("is-active", active);
      });
    }
    if (!onlyModuleId && (morphPhase === "open" || morphPhase === "opening")) {
      scrollChildIntoContainer(
        tabsStrip,
        tabsStrip.querySelector<HTMLButtonElement>(".tabs-strip-btn.is-active"),
        "x",
        true
      );
    }

    if (onlyModuleId && onlyModuleId !== activeMod.manifest.id) {
      if (!opts?.skipCapsule) {
        updateCapsuleClockAndChips();
      }
      return;
    }

    tabsCard.dataset.moduleId = activeMod.manifest.id;
    renderCardInto(tabsCard, activeMod, true);
  } else {
    setDisplay(cardsEl, "none");
    setDisplay(pagerShell, "flex");
    setDisplay(sidebarShell, "none");
    setDisplay(tabsShell, "none");
    const activeMod =
      enabledModules.find((m) => m.manifest.id === activePageModuleId) ?? enabledModules[0];
    activePageModuleId = activeMod.manifest.id;
    rememberActivePage(activeMod.manifest.id);

    const showArrows = enabledModules.length > 1 && !state.config.general.hide_page_arrows;
    setDisplay(pagerPrev, showArrows ? "inline-flex" : "none");
    setDisplay(pagerNext, showArrows ? "inline-flex" : "none");
    renderPagerFooter(enabledModules, activeMod.manifest.id);

    if (onlyModuleId && onlyModuleId !== activeMod.manifest.id) {
      if (!opts?.skipCapsule) {
        updateCapsuleClockAndChips();
      }
      return;
    }

    pagerCard.dataset.moduleId = activeMod.manifest.id;
    renderCardInto(pagerCard, activeMod, true);
  }

  if (!opts?.skipCapsule) {
    updateCapsuleClockAndChips();
  }
  syncOpenPanelSize();
}

/* ================================================================
   Daozai-style Second-Order Damped Spring & Two-Stage Morph Engine
   ================================================================ */

const CAPSULE_HORIZ = { w: 284, h: 32 };
const CAPSULE_VERT = { w: 36, h: 168 };
let dynamicCapsuleHorizW = CAPSULE_HORIZ.w;
let dynamicCapsuleHorizVisH = CAPSULE_HORIZ.h;
let dynamicCapsuleVertH = 168;
let sentWindowHorizW = CAPSULE_HORIZ.w;
let sentWindowHorizH = CAPSULE_HORIZ.h + 20;
let sentWindowVertH = CAPSULE_VERT.h;
let pendingWindowShrink = false;
let startupSnapUntil = 0;
const PANEL_SIZE = { w: 480, h: 252 };
const CANVAS_OPEN = { w: 800, h: 482 };
const RESONANCE_BAR_H = 44;

function hasResonanceBar(): boolean {
  if (
    socialBarActive &&
    resonanceBarEl &&
    resonanceBarEl.style.display !== "none" &&
    resonanceBarEl.childElementCount > 0
  ) {
    return true;
  }
  return Boolean(latestGameSnap?.resonance_partners?.length);
}
const MODULE_PANEL_HEIGHTS: Record<string, number> = {
  sysinfo: 368,
  weather: 320,
  "clipboard-shelf": 320,
  "wireless-battery": 268,
  "pomodoro-focus": 252,
  "health-reminder": 252,
  "ai-quota": 286,
  "ai-agent-hud": 340,
  "live-pay": 296,
  "word-cards": 410,
  "media-smtc": 390,
};
const SWELL_RATIO = { along: 1.09, thick: 1.22 };
const SPRING_OPEN_W = { k: 330, zeta: 0.70 };
const SPRING_OPEN_H = { k: 290, zeta: 0.74 };
const SPRING_CLOSE = { k: 620, zeta: 1.0 };
const SPRING_SWELL = { k: 420, zeta: 0.80 };

function clamp01(v: number): number {
  return Math.max(0, Math.min(1, v));
}

function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

function smoothstep(a: number, b: number, x: number): number {
  const d = b - a;
  const t = Math.abs(d) < 1e-6 ? (x >= b ? 1 : 0) : clamp01((x - a) / d);
  return t * t * (3 - 2 * t);
}

class Spring {
  pos: number;
  vel = 0;
  target: number;
  private k = 0;
  private c = 0;

  constructor(value: number, stiffness: number, zeta: number) {
    this.pos = value;
    this.target = value;
    this.tune(stiffness, zeta);
  }

  tune(stiffness: number, zeta: number) {
    this.k = stiffness;
    this.c = 2 * zeta * Math.sqrt(stiffness);
  }

  snap(value: number) {
    this.pos = value;
    this.target = value;
    this.vel = 0;
  }

  step(dt: number) {
    const clamped = Math.max(0, Math.min(0.1, dt));
    const n = Math.max(1, Math.ceil(clamped * 480));
    const h = clamped / n;
    for (let i = 0; i < n; i++) {
      const a = -this.k * (this.pos - this.target) - this.c * this.vel;
      this.vel += a * h;
      this.pos += this.vel * h;
    }
  }

  settled(scale: number): boolean {
    return (
      Math.abs(this.pos - this.target) < 0.002 * scale &&
      Math.abs(this.vel) < 0.02 * scale
    );
  }
}

type MorphPhase = "collapsed" | "swell" | "opening" | "open" | "collapsing";

const PANEL_SHRINK_HOVER_GRACE_MS = 2000;
const OPEN_EXPAND_HOVER_GRACE_MS = 2000;
const OUTER_RETREAT_MARGIN_PX = 64;
const OUTWARD_MOVE_THRESHOLD_PX = 28;
let morphPhase: MorphPhase = "collapsed";
let pendingClickKick = false;
let morphRafId: number | null = null;
let lastFrameTime = 0;
let capsuleAnchorInOpen: { x: number; y: number } | null = null;
let panelShrinkGraceUntil = 0;
let outsideLeaveStartDist: number | null = null;

function leaveCollapseDelayMs(baseMs: number): number {
  const rem = panelShrinkGraceUntil - performance.now();
  return rem > baseMs ? Math.ceil(rem) : baseMs;
}

function distToRect(
  x: number,
  y: number,
  r: { left: number; top: number; right: number; bottom: number }
): number {
  const dx = x < r.left ? r.left - x : x > r.right ? x - r.right : 0;
  const dy = y < r.top ? r.top - y : y > r.bottom ? y - r.bottom : 0;
  return Math.hypot(dx, dy);
}

function activeIslandBoundingRect(): { left: number; top: number; right: number; bottom: number } {
  const mr = morphEl.getBoundingClientRect();
  if (morphPhase === "opening") {
    const t = openTargetRect(currentEdge());
    return {
      left: Math.min(mr.left, t.x),
      top: Math.min(mr.top, t.y),
      right: Math.max(mr.right, t.x + t.w),
      bottom: Math.max(mr.bottom, t.y + t.h),
    };
  }
  return { left: mr.left, top: mr.top, right: mr.right, bottom: mr.bottom };
}

function isPointerInsideRect(
  x: number,
  y: number,
  r: { left: number; top: number; right: number; bottom: number }
): boolean {
  return x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
}

function triggerImmediateOutsideCollapse() {
  if ((morphPhase !== "open" && morphPhase !== "opening") || pinnedOpen || hasActiveTextInput()) {
    return;
  }
  panelShrinkGraceUntil = 0;
  outsideLeaveStartDist = null;
  if (leaveCollapseTimer !== null) {
    window.clearTimeout(leaveCollapseTimer);
    leaveCollapseTimer = null;
  }
  if (petAnchored) {
    void invoke("hover_hide_pet_island", { force: false });
  } else {
    void invoke("collapse_island");
  }
}

function currentEdge(): DockEdge {
  return ((shell.dataset.edge as DockEdge) || "top") as DockEdge;
}

function isMinimalVisual(): boolean {
  if (petAnchored || activeInputHud) return false;
  return Boolean(state?.config.general.minimal_capsule || autoAvoiding);
}

const INPUT_HUD_SHRINK_DELTA = 18;

function hasActiveLyricsBand(): boolean {
  return !capLyricsBand.hidden && Number(capLyricsBand.dataset.rows || "0") > 0;
}

function inputHudCapsuleSize(edge: DockEdge): { w: number; h: number } {
  if (edge === "left" || edge === "right") {
    return { w: 40, h: Math.max(120, dynamicCapsuleVertH - INPUT_HUD_SHRINK_DELTA) };
  }
  if (hasActiveLyricsBand()) {
    return { w: dynamicCapsuleHorizW, h: dynamicCapsuleHorizVisH };
  }
  return { w: Math.max(196, dynamicCapsuleHorizW - INPUT_HUD_SHRINK_DELTA), h: 36 };
}

function capsuleBaseSize(edge: DockEdge): { w: number; h: number } {
  return edge === "left" || edge === "right"
    ? { w: CAPSULE_VERT.w, h: dynamicCapsuleVertH }
    : { w: dynamicCapsuleHorizW, h: dynamicCapsuleHorizVisH };
}

function collapsedRestRect(edge: DockEdge): { x: number; y: number; w: number; h: number } {
  if (activeInputHud) {
    const hud = inputHudCapsuleSize(edge);
    const keepBand = edge !== "left" && edge !== "right" && hasActiveLyricsBand();
    switch (edge) {
      case "top":
        return { x: 18 + Math.max(0, (sentWindowHorizW - hud.w) * 0.5), y: 6, w: hud.w, h: hud.h };
      case "bottom":
        return { x: 18 + Math.max(0, (sentWindowHorizW - hud.w) * 0.5), y: keepBand ? 14 : 10, w: hud.w, h: hud.h };
      case "left":
        return { x: 6, y: 18 + Math.max(0, (sentWindowVertH - hud.h) * 0.5), w: hud.w, h: hud.h };
      case "right":
        return { x: 12, y: 18 + Math.max(0, (sentWindowVertH - hud.h) * 0.5), w: hud.w, h: hud.h };
    }
  }
  if (isMinimalVisual()) {
    switch (edge) {
      case "top":
        return { x: Math.max(18, (sentWindowHorizW + 36 - 124) * 0.5), y: 6, w: 124, h: 7 };
      case "bottom":
        return { x: Math.max(18, (sentWindowHorizW + 36 - 124) * 0.5), y: 39, w: 124, h: 7 };
      case "left":
        return { x: 6, y: Math.max(18, (sentWindowVertH + 36 - 100) * 0.5), w: 7, h: 100 };
      case "right":
        return { x: 45, y: Math.max(18, (sentWindowVertH + 36 - 100) * 0.5), w: 7, h: 100 };
    }
  }
  switch (edge) {
    case "top":
      return {
        x: 18 + Math.max(0, (sentWindowHorizW - dynamicCapsuleHorizW) * 0.5),
        y: 6,
        w: dynamicCapsuleHorizW,
        h: dynamicCapsuleHorizVisH,
      };
    case "bottom":
      return {
        x: 18 + Math.max(0, (sentWindowHorizW - dynamicCapsuleHorizW) * 0.5),
        y: 14,
        w: dynamicCapsuleHorizW,
        h: dynamicCapsuleHorizVisH,
      };
    case "left":
      return {
        x: 6,
        y: 18 + Math.max(0, (sentWindowVertH - dynamicCapsuleVertH) * 0.5),
        w: CAPSULE_VERT.w,
        h: dynamicCapsuleVertH,
      };
    case "right":
      return {
        x: 16,
        y: 18 + Math.max(0, (sentWindowVertH - dynamicCapsuleVertH) * 0.5),
        w: CAPSULE_VERT.w,
        h: dynamicCapsuleVertH,
      };
  }
}

function syncDynamicCapsuleSize(immediate = false) {
  if (!state || petAnchored || isMinimalVisual() || activeInputHud) return;
  const edge = currentEdge();
  const isSide = edge === "left" || edge === "right";
  const trackRect = capsuleTrack.getBoundingClientRect();
  let rawW = Math.max(capsuleTrack.scrollWidth, trackRect.width);
  let rawH = Math.max(capsuleTrack.scrollHeight, trackRect.height);
  if (rawW <= 2 && rawH <= 2) return;

  let isCompact = false;
  if (isSide) {
    capsule.classList.remove("is-compact");
  } else {
    const wasCompact = capsule.classList.contains("is-compact");
    if (wasCompact) {
      capsule.classList.remove("is-compact");
      const naturalRect = capsuleTrack.getBoundingClientRect();
      rawW = Math.max(capsuleTrack.scrollWidth, naturalRect.width);
    }
    if (rawW + 48 > 760) {
      capsule.classList.add("is-compact");
      isCompact = true;
      const compactRect = capsuleTrack.getBoundingClientRect();
      rawW = Math.max(capsuleTrack.scrollWidth, compactRect.width);
    }
  }

  const bandRows = !isSide && !capLyricsBand.hidden ? Number(capLyricsBand.dataset.rows || "0") : 0;
  let minBandW = 140;
  let targetHorizVisH = CAPSULE_HORIZ.h;
  if (!isSide && bandRows > 0) {
    minBandW = 400;
    targetHorizVisH = bandRows >= 3 ? 88 : bandRows === 2 ? 72 : 54;
  }
  const measuredW = isSide
    ? dynamicCapsuleHorizW
    : Math.max(minBandW, Math.min(1080, Math.ceil(rawW + (isCompact ? 32 : 48))));
  const measuredH = isSide
    ? Math.max(128, Math.min(820, Math.ceil(rawH + 26)))
    : dynamicCapsuleVertH;

  const dimsChanged =
    Math.abs(measuredW - dynamicCapsuleHorizW) >= 2 ||
    Math.abs(measuredH - dynamicCapsuleVertH) >= 2 ||
    Math.abs(targetHorizVisH - dynamicCapsuleHorizVisH) >= 2;

  if (dimsChanged) {
    dynamicCapsuleHorizW = measuredW;
    dynamicCapsuleVertH = measuredH;
    dynamicCapsuleHorizVisH = targetHorizVisH;
  }

  const snapNow = immediate || performance.now() < startupSnapUntil;
  const rest = collapsedRestRect(edge);
  const targetHorizWinH = dynamicCapsuleHorizVisH + 20;
  const windowOutOfSync = isSide
    ? Math.abs(sentWindowVertH - dynamicCapsuleVertH) >= 1
    : Math.abs(sentWindowHorizW - dynamicCapsuleHorizW) >= 1 ||
      Math.abs(sentWindowHorizH - targetHorizWinH) >= 1;
  const actualWinOutOfSync =
    morphPhase === "collapsed" &&
    (isSide
      ? window.innerHeight > 0 && window.innerHeight < dynamicCapsuleVertH + 34
      : (window.innerWidth > 0 && window.innerWidth < dynamicCapsuleHorizW + 34) ||
        (window.innerHeight > 0 && window.innerHeight < dynamicCapsuleHorizVisH + 18));
  const springOutOfSync =
    morphPhase === "collapsed" &&
    (Math.abs(xSpring.target - rest.x) >= 1 ||
      Math.abs(ySpring.target - rest.y) >= 1 ||
      Math.abs(wSpring.target - rest.w) >= 1 ||
      Math.abs(hSpring.target - rest.h) >= 1);
  const needsImmediateSnap =
    snapNow &&
    morphPhase === "collapsed" &&
    (dimsChanged ||
      windowOutOfSync ||
      actualWinOutOfSync ||
      Math.abs(xSpring.pos - rest.x) > 1 ||
      Math.abs(ySpring.pos - rest.y) > 1 ||
      Math.abs(wSpring.pos - rest.w) > 1 ||
      Math.abs(hSpring.pos - rest.h) > 1);

  if (
    !dimsChanged &&
    !needsImmediateSnap &&
    !windowOutOfSync &&
    !actualWinOutOfSync &&
    !springOutOfSync
  ) {
    return;
  }

  if (morphPhase !== "collapsed" || needsImmediateSnap) {
    sentWindowHorizW = dynamicCapsuleHorizW;
    sentWindowHorizH = dynamicCapsuleHorizVisH + 20;
    sentWindowVertH = dynamicCapsuleVertH;
    pendingWindowShrink = false;
    void invoke("resize_island_capsule", {
      horizVisW: dynamicCapsuleHorizW,
      vertVisH: dynamicCapsuleVertH,
      horizVisH: sentWindowHorizH,
    }).catch(() => {});
    if (needsImmediateSnap) {
      xSpring.snap(rest.x);
      ySpring.snap(rest.y);
      wSpring.snap(rest.w);
      hSpring.snap(rest.h);
      applyMorphDom();
    } else if (morphPhase === "swell") {
      const sw = swelledRect(collapsedRestRect(edge), edge);
      xSpring.target = sw.x;
      ySpring.target = sw.y;
      wSpring.target = sw.w;
      hSpring.target = sw.h;
      ensureMorphLoop();
    }
    return;
  }

  if (!isSide) {
    const targetW = dynamicCapsuleHorizW;
    const targetHWin = dynamicCapsuleHorizVisH + 20;
    const growing = targetW > sentWindowHorizW || targetHWin > sentWindowHorizH;
    if (growing || actualWinOutOfSync || Math.abs(targetHWin - sentWindowHorizH) >= 1) {
      if (targetW > sentWindowHorizW) {
        xSpring.pos += (targetW - sentWindowHorizW) * 0.5;
      }
      sentWindowHorizW = targetW;
      sentWindowHorizH = targetHWin;
      pendingWindowShrink = false;
      void invoke("resize_island_capsule", {
        horizVisW: targetW,
        vertVisH: dynamicCapsuleVertH,
        horizVisH: targetHWin,
      }).catch(() => {});
      xSpring.tune(380, 0.86);
      wSpring.tune(380, 0.86);
      hSpring.tune(380, 0.86);
      xSpring.target = 18;
      wSpring.target = targetW;
      hSpring.target = dynamicCapsuleHorizVisH;
      ensureMorphLoop();
    } else {
      pendingWindowShrink = sentWindowHorizW > targetW;
      xSpring.tune(380, 0.86);
      wSpring.tune(380, 0.86);
      xSpring.target = 18 + (sentWindowHorizW - targetW) * 0.5;
      wSpring.target = targetW;
      ensureMorphLoop();
    }
  } else {
    const targetH = dynamicCapsuleVertH;
    const growing = targetH > sentWindowVertH;
    if (growing || actualWinOutOfSync) {
      if (targetH > sentWindowVertH) {
        ySpring.pos += (targetH - sentWindowVertH) * 0.5;
      }
      sentWindowVertH = targetH;
      pendingWindowShrink = false;
      void invoke("resize_island_capsule", {
        horizVisW: dynamicCapsuleHorizW,
        vertVisH: targetH,
      }).catch(() => {});
      ySpring.tune(380, 0.86);
      hSpring.tune(380, 0.86);
      ySpring.target = 18;
      hSpring.target = targetH;
      ensureMorphLoop();
    } else {
      pendingWindowShrink = sentWindowVertH > targetH;
      ySpring.tune(380, 0.86);
      hSpring.tune(380, 0.86);
      ySpring.target = 18 + (sentWindowVertH - targetH) * 0.5;
      hSpring.target = targetH;
      ensureMorphLoop();
    }
  }
}

function currentPanelSize(): { w: number; h: number } {
  const layout = currentLayoutMode();
  const bottomGripH = currentEdge() === "bottom" && !petAnchored ? 16 : 0;
  const resonanceH = hasResonanceBar() ? RESONANCE_BAR_H : 0;
  let moduleH = PANEL_SIZE.h;
  const focusId = layout === "bento" ? bentoHeroId : activePageModuleId;
  if (focusId) {
    if (focusId === "sysinfo") {
      moduleH = sysSubTab === "overview" ? 280 : (MODULE_PANEL_HEIGHTS["sysinfo"] ?? 368);
    } else if (focusId === "ai-quota") {
      moduleH = aiDetailExpanded ? 368 : (MODULE_PANEL_HEIGHTS["ai-quota"] ?? PANEL_SIZE.h);
    } else {
      moduleH = MODULE_PANEL_HEIGHTS[focusId] ?? PANEL_SIZE.h;
    }
  }

  switch (layout) {
    case "grid":
      return { w: 500, h: Math.min(CANVAS_OPEN.h - 12, 332 + bottomGripH + resonanceH) };
    case "bento":
      return {
        w: 516,
        h: Math.min(
          CANVAS_OPEN.h - 12,
          (bentoHeroId === "ai-quota" && aiDetailExpanded ? 392 : 368) + bottomGripH + resonanceH
        ),
      };
    case "sidebar":
      return {
        w: 524,
        h: Math.min(
          CANVAS_OPEN.h - 12,
          Math.min(372 + bottomGripH + resonanceH, Math.max(276, moduleH) + bottomGripH + resonanceH)
        ),
      };
    case "stack":
      return { w: 472, h: Math.min(CANVAS_OPEN.h - 12, 356 + bottomGripH + resonanceH) };
    case "tabs":
      return {
        w: focusId === "word-cards" ? 560 : 492,
        h: Math.min(CANVAS_OPEN.h - 12, moduleH + 18 + bottomGripH + resonanceH),
      };
    default:
      return {
        w: focusId === "word-cards" ? 560 : PANEL_SIZE.w,
        h: Math.min(CANVAS_OPEN.h - 12, moduleH + bottomGripH + resonanceH),
      };
  }
}

function rectForPanelSize(edge: DockEdge, w: number, h: number): { x: number; y: number; w: number; h: number } {
  switch (edge) {
    case "top":
      return { x: (CANVAS_OPEN.w - w) * 0.5, y: 6, w, h };
    case "bottom":
      return { x: (CANVAS_OPEN.w - w) * 0.5, y: CANVAS_OPEN.h - 6 - h, w, h };
    case "left":
      return { x: 6, y: (CANVAS_OPEN.h - h) * 0.5, w, h };
    case "right":
      return {
        x: CANVAS_OPEN.w - 6 - w,
        y: (CANVAS_OPEN.h - h) * 0.5,
        w,
        h,
      };
  }
}

function openTargetRect(edge: DockEdge): { x: number; y: number; w: number; h: number } {
  const panel = currentPanelSize();
  return rectForPanelSize(edge, panel.w, panel.h);
}

function syncOpenPanelSize() {
  if (morphPhase !== "open" && morphPhase !== "opening") {
    return;
  }
  const edge = currentEdge();
  const target = openTargetRect(edge);
  if (target.w < wSpring.target - 0.5 || target.h < hSpring.target - 0.5) {
    panelShrinkGraceUntil = performance.now() + PANEL_SHRINK_HOVER_GRACE_MS;
  }
  const changed =
    Math.abs(xSpring.target - target.x) > 0.5 ||
    Math.abs(ySpring.target - target.y) > 0.5 ||
    Math.abs(wSpring.target - target.w) > 0.5 ||
    Math.abs(hSpring.target - target.h) > 0.5;
  if (!changed) return;

  xSpring.tune(SPRING_OPEN_W.k, SPRING_OPEN_W.zeta);
  wSpring.tune(SPRING_OPEN_W.k, SPRING_OPEN_W.zeta);
  ySpring.tune(SPRING_OPEN_H.k, SPRING_OPEN_H.zeta);
  hSpring.tune(SPRING_OPEN_H.k, SPRING_OPEN_H.zeta);
  xSpring.target = target.x;
  ySpring.target = target.y;
  wSpring.target = target.w;
  hSpring.target = target.h;
  ensureMorphLoop();
}

function defaultCapsuleInOpen(edge: DockEdge): { x: number; y: number } {
  switch (edge) {
    case "top":
      return { x: (CANVAS_OPEN.w - dynamicCapsuleHorizW) * 0.5, y: 6 };
    case "bottom":
      return {
        x: (CANVAS_OPEN.w - dynamicCapsuleHorizW) * 0.5,
        y: CANVAS_OPEN.h - 6 - dynamicCapsuleHorizVisH,
      };
    case "left":
      return { x: 6, y: (CANVAS_OPEN.h - dynamicCapsuleVertH) * 0.5 };
    case "right":
      return {
        x: CANVAS_OPEN.w - 6 - CAPSULE_VERT.w,
        y: (CANVAS_OPEN.h - dynamicCapsuleVertH) * 0.5,
      };
  }
}

function swelledRect(
  base: { x: number; y: number; w: number; h: number },
  edge: DockEdge
): { x: number; y: number; w: number; h: number } {
  const alongRatio = isMinimalVisual() ? 1.08 : SWELL_RATIO.along;
  const thickRatio = isMinimalVisual() ? 1.45 : SWELL_RATIO.thick;
  if (edge === "left" || edge === "right") {
    const w = base.w * thickRatio;
    const h = base.h + Math.min(30, base.h * (alongRatio - 1));
    const x = edge === "left" ? base.x : base.x - (w - base.w);
    const y = base.y - (h - base.h) * 0.5;
    return { x, y, w, h };
  }
  const w = base.w + Math.min(30, base.w * (alongRatio - 1));
  const h = base.h * thickRatio;
  const x = base.x - (w - base.w) * 0.5;
  const y = edge === "top" ? base.y : base.y - (h - base.h);
  return { x, y, w, h };
}

const initRect = collapsedRestRect("top");
const xSpring = new Spring(initRect.x, SPRING_CLOSE.k, SPRING_CLOSE.zeta);
const ySpring = new Spring(initRect.y, SPRING_CLOSE.k, SPRING_CLOSE.zeta);
const wSpring = new Spring(initRect.w, SPRING_CLOSE.k, SPRING_CLOSE.zeta);
const hSpring = new Spring(initRect.h, SPRING_CLOSE.k, SPRING_CLOSE.zeta);

function applyMorphDom() {
  const edge = currentEdge();
  const base = capsuleBaseSize(edge);
  const target = openTargetRect(edge);
  const w = Math.max(5, wSpring.pos);
  const h = Math.max(5, hSpring.pos);
  const x = xSpring.pos;
  const y = ySpring.pos;

  const isSide = edge === "left" || edge === "right";
  const p =
    morphPhase === "open"
      ? 1
      : clamp01(
          isSide
            ? (w - base.w) / (target.w - base.w)
            : (h - base.h) / (target.h - base.h)
        );

  const pillRadius = Math.min(18, Math.min(w, h) * 0.5);
  const radius = lerp(pillRadius, 10, smoothstep(0.08, 0.72, p));

  morphEl.style.left = `${x.toFixed(2)}px`;
  morphEl.style.top = `${y.toFixed(2)}px`;
  morphEl.style.width = `${w.toFixed(2)}px`;
  morphEl.style.height = `${h.toFixed(2)}px`;
  morphEl.style.borderRadius = `${radius.toFixed(2)}px`;
  morphEl.style.setProperty("--panel-w", `${(morphPhase === "open" ? w : target.w).toFixed(2)}px`);
  morphEl.style.setProperty("--panel-h", `${(morphPhase === "open" ? h : target.h).toFixed(2)}px`);
  morphEl.classList.toggle("is-minimal-bar", isMinimalVisual() && p < 0.12);
  morphEl.style.background =
    p > 0.25 ? "var(--np-island-bg)" : "var(--np-island-capsule-bg)";

  const capOpacity = 1 - smoothstep(0.04, 0.34, p);
  const opening = morphPhase === "opening" || morphPhase === "open";
  const capBandOpacity = opening ? 0 : 1 - smoothstep(0.0, 0.08, p);
  const reveal = opening ? smoothstep(0.45, 0.96, p) : smoothstep(0.50, 0.92, p);
  const shiftDist = (1 - reveal) * -6;
  const shiftX = edge === "left" ? shiftDist : edge === "right" ? -shiftDist : 0;
  const shiftY = edge === "top" ? shiftDist : edge === "bottom" ? -shiftDist : 0;

  morphEl.style.setProperty("--cap-opacity", capOpacity.toFixed(3));
  morphEl.style.setProperty("--cap-band-opacity", capBandOpacity.toFixed(3));
  morphEl.style.setProperty("--panel-opacity", reveal.toFixed(3));
  morphEl.style.setProperty("--panel-shift-x", `${shiftX.toFixed(2)}px`);
  morphEl.style.setProperty("--panel-shift-y", `${shiftY.toFixed(2)}px`);
  morphEl.style.setProperty("--grain-opacity", (0.035 * reveal).toFixed(4));

  shell.dataset.interactive = reveal > 0.65 && opening ? "true" : "false";
  syncSideBubbleGeom(reveal, opening);
}

function ensureMorphLoop() {
  if (morphRafId !== null) return;
  lastFrameTime = performance.now();
  const tick = (now: number) => {
    const dt = Math.min(0.05, Math.max(0.001, (now - lastFrameTime) / 1000));
    lastFrameTime = now;

    xSpring.step(dt);
    ySpring.step(dt);
    wSpring.step(dt);
    hSpring.step(dt);
    applyMorphDom();

    const edge = currentEdge();
    const target = openTargetRect(edge);
    const settled =
      xSpring.settled(120) &&
      ySpring.settled(120) &&
      wSpring.settled(target.w) &&
      hSpring.settled(target.h);

    if (morphPhase === "opening" && settled) {
      morphPhase = "open";
      syncMascotState();
    } else if (morphPhase === "collapsing" && settled) {
      const hadSizeMismatch =
        pendingWindowShrink ||
        sentWindowHorizW !== dynamicCapsuleHorizW ||
        sentWindowVertH !== dynamicCapsuleVertH;
      morphPhase = "collapsed";
      morphEl.classList.remove("is-hover-intent");
      shell.dataset.open = "false";
      pendingWindowShrink = false;
      sentWindowHorizW = dynamicCapsuleHorizW;
      sentWindowVertH = dynamicCapsuleVertH;
      const rest = collapsedRestRect(edge);
      xSpring.snap(rest.x);
      ySpring.snap(rest.y);
      wSpring.snap(rest.w);
      hSpring.snap(rest.h);
      applyMorphDom();
      syncMascotState();
      if (!petAnchored && hadSizeMismatch) {
        void invoke("resize_island_capsule", {
          horizVisW: dynamicCapsuleHorizW,
          vertVisH: dynamicCapsuleVertH,
        }).catch(() => {});
      }
      void invoke("island_collapsed");
      window.requestAnimationFrame(() => {
        if (morphPhase === "collapsed") {
          syncDynamicCapsuleSize(true);
        }
      });
    } else if (morphPhase === "collapsed" && settled && pendingWindowShrink) {
      pendingWindowShrink = false;
      sentWindowHorizW = dynamicCapsuleHorizW;
      sentWindowVertH = dynamicCapsuleVertH;
      const rest = collapsedRestRect(edge);
      xSpring.snap(rest.x);
      ySpring.snap(rest.y);
      wSpring.snap(rest.w);
      hSpring.snap(rest.h);
      applyMorphDom();
      if (!petAnchored) {
        void invoke("resize_island_capsule", {
          horizVisW: dynamicCapsuleHorizW,
          vertVisH: dynamicCapsuleVertH,
        }).catch(() => {});
      }
    }

    const keepRunning =
      !settled || morphPhase === "opening" || morphPhase === "collapsing";
    if (keepRunning) {
      morphRafId = window.requestAnimationFrame(tick);
    } else {
      morphRafId = null;
    }
  };
  morphRafId = window.requestAnimationFrame(tick);
}

function startStage1Swell() {
  if (morphPhase !== "collapsed" && morphPhase !== "swell") return;
  morphPhase = "swell";
  morphEl.classList.add("is-hover-intent");
  const edge = currentEdge();
  const rest = collapsedRestRect(edge);
  const sw = swelledRect(rest, edge);
  xSpring.tune(SPRING_SWELL.k, SPRING_SWELL.zeta);
  ySpring.tune(SPRING_SWELL.k, SPRING_SWELL.zeta);
  wSpring.tune(SPRING_SWELL.k, SPRING_SWELL.zeta);
  hSpring.tune(SPRING_SWELL.k, SPRING_SWELL.zeta);
  xSpring.target = sw.x;
  ySpring.target = sw.y;
  wSpring.target = sw.w;
  hSpring.target = sw.h;
  ensureMorphLoop();
}

function cancelStage1Swell() {
  if (morphPhase !== "swell") return;
  morphPhase = "collapsed";
  morphEl.classList.remove("is-hover-intent");
  const rest = collapsedRestRect(currentEdge());
  xSpring.tune(SPRING_SWELL.k, 0.88);
  ySpring.tune(SPRING_SWELL.k, 0.88);
  wSpring.tune(SPRING_SWELL.k, 0.88);
  hSpring.tune(SPRING_SWELL.k, 0.88);
  xSpring.target = rest.x;
  ySpring.target = rest.y;
  wSpring.target = rest.w;
  hSpring.target = rest.h;
  ensureMorphLoop();
}

function beginStage2Open(anchorX?: number, anchorY?: number) {
  panelShrinkGraceUntil = performance.now() + OPEN_EXPAND_HOVER_GRACE_MS;
  outsideLeaveStartDist = null;
  clearInputHudNotice(true);
  const edge = currentEdge();
  const anchor =
    anchorX !== undefined && anchorY !== undefined
      ? { x: anchorX, y: anchorY }
      : capsuleAnchorInOpen ?? defaultCapsuleInOpen(edge);
  capsuleAnchorInOpen = anchor;

  if (morphPhase === "opening" || morphPhase === "open") {
    return;
  }

  if (
    !petAnchored &&
    (pendingWindowShrink ||
      sentWindowHorizW !== dynamicCapsuleHorizW ||
      sentWindowVertH !== dynamicCapsuleVertH)
  ) {
    pendingWindowShrink = false;
    sentWindowHorizW = dynamicCapsuleHorizW;
    sentWindowVertH = dynamicCapsuleVertH;
    void invoke("resize_island_capsule", {
      horizVisW: dynamicCapsuleHorizW,
      vertVisH: dynamicCapsuleVertH,
    }).catch(() => {});
  }

  const fromCollapsedWin = morphPhase === "collapsed" || morphPhase === "swell";
  const base = capsuleBaseSize(edge);
  if (fromCollapsedWin) {
    const curW = wSpring.pos;
    const curH = hSpring.pos;
    const startX =
      edge === "left"
        ? anchor.x
        : edge === "right"
          ? anchor.x - (curW - base.w)
          : anchor.x - (curW - base.w) * 0.5;
    const startY =
      edge === "top"
        ? anchor.y
        : edge === "bottom"
          ? anchor.y - (curH - base.h)
          : anchor.y - (curH - base.h) * 0.5;
    xSpring.pos = startX;
    ySpring.pos = startY;
  }

  morphPhase = "opening";
  morphEl.classList.remove("is-hover-intent");
  shell.dataset.open = "true";

  const target = openTargetRect(edge);
  xSpring.tune(SPRING_OPEN_W.k, SPRING_OPEN_W.zeta);
  wSpring.tune(SPRING_OPEN_W.k, SPRING_OPEN_W.zeta);
  ySpring.tune(SPRING_OPEN_H.k, SPRING_OPEN_H.zeta);
  hSpring.tune(SPRING_OPEN_H.k, SPRING_OPEN_H.zeta);

  xSpring.target = target.x;
  ySpring.target = target.y;
  wSpring.target = target.w;
  hSpring.target = target.h;

  if (pendingClickKick) {
    pendingClickKick = false;
    wSpring.vel = Math.max(wSpring.vel, 520);
    hSpring.vel = Math.max(hSpring.vel, 260);
  }

  applyMorphDom();
  syncMascotState();
  ensureMorphLoop();

  const hudPayload = state?.module_data["ai-agent-hud"] as AiAgentHudPayload | undefined;
  const layout = currentLayoutMode();
  if (
    activePageModuleId === "ai-agent-hud" ||
    layout === "grid" ||
    layout === "stack" ||
    layout === "bento"
  ) {
    acknowledgeCurrentAgentAlerts(hudPayload);
  }
}

function beginCollapseMorph(anchorX?: number, anchorY?: number) {
  panelShrinkGraceUntil = 0;
  outsideLeaveStartDist = null;
  islandAutoExpandedForAgent = false;
  clearTimers();
  const edge = currentEdge();
  if (anchorX !== undefined && anchorY !== undefined) {
    capsuleAnchorInOpen = { x: anchorX, y: anchorY };
  }
  if (morphPhase === "collapsed" || morphPhase === "swell") {
    cancelStage1Swell();
    return;
  }
  if (morphPhase === "collapsing") {
    return;
  }

  weatherPickerOpen = false;
  if (hasActiveTextInput()) {
    (document.activeElement as HTMLElement | null)?.blur();
  }
  void invoke("set_island_input_active", { active: false });
  morphPhase = "collapsing";
  morphEl.classList.remove("is-hover-intent");
  shell.dataset.open = "false";

  const anchor = capsuleAnchorInOpen ?? defaultCapsuleInOpen(edge);
  const base = capsuleBaseSize(edge);
  const rest = collapsedRestRect(edge);
  let targetX = anchor.x;
  let targetY = anchor.y;
  let targetW = base.w;
  let targetH = base.h;
  if (isMinimalVisual()) {
    targetW = rest.w;
    targetH = rest.h;
    if (edge === "top") {
      targetX = anchor.x + (base.w - rest.w) * 0.5;
      targetY = 6;
    } else if (edge === "bottom") {
      targetX = anchor.x + (base.w - rest.w) * 0.5;
      targetY = CANVAS_OPEN.h - 6 - rest.h;
    } else if (edge === "left") {
      targetX = 6;
      targetY = anchor.y + (base.h - rest.h) * 0.5;
    } else {
      targetX = CANVAS_OPEN.w - 6 - rest.w;
      targetY = anchor.y + (base.h - rest.h) * 0.5;
    }
  }

  xSpring.tune(SPRING_CLOSE.k, SPRING_CLOSE.zeta);
  ySpring.tune(SPRING_CLOSE.k, SPRING_CLOSE.zeta);
  wSpring.tune(SPRING_CLOSE.k, SPRING_CLOSE.zeta);
  hSpring.tune(SPRING_CLOSE.k, SPRING_CLOSE.zeta);

  xSpring.target = targetX;
  ySpring.target = targetY;
  wSpring.target = targetW;
  hSpring.target = targetH;

  syncMascotState();
  ensureMorphLoop();
}

function setOpenImmediate(open: boolean) {
  panelShrinkGraceUntil = 0;
  outsideLeaveStartDist = null;
  clearTimers();
  if (open) {
    clearInputHudNotice(true);
  } else {
    islandAutoExpandedForAgent = false;
  }
  morphEl.classList.remove("is-hover-intent");
  const edge = currentEdge();
  if (!open && !petAnchored && (sentWindowHorizW !== dynamicCapsuleHorizW || sentWindowVertH !== dynamicCapsuleVertH)) {
    pendingWindowShrink = false;
    sentWindowHorizW = dynamicCapsuleHorizW;
    sentWindowVertH = dynamicCapsuleVertH;
    void invoke("resize_island_capsule", {
      horizVisW: dynamicCapsuleHorizW,
      vertVisH: dynamicCapsuleVertH,
    }).catch(() => {});
  }
  const rect = open ? openTargetRect(edge) : collapsedRestRect(edge);
  morphPhase = open ? "open" : "collapsed";
  shell.dataset.open = open ? "true" : "false";
  xSpring.snap(rect.x);
  ySpring.snap(rect.y);
  wSpring.snap(rect.w);
  hSpring.snap(rect.h);
  applyMorphDom();
  syncHealthBadges();
  syncMascotState();
  if (!open) {
    syncDynamicCapsuleSize(true);
  }
}

function clearTimers() {
  if (hoverExpandTimer !== null) {
    window.clearTimeout(hoverExpandTimer);
    hoverExpandTimer = null;
  }
  if (leaveCollapseTimer !== null) {
    window.clearTimeout(leaveCollapseTimer);
    leaveCollapseTimer = null;
  }
}

function hasActiveTextInput(): boolean {
  const active = document.activeElement;
  return active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement;
}

function bindDragGesture(el: HTMLElement, ignoreButtons: boolean) {
  let dragCandidate: { pointerId: number; x: number; y: number; fired: boolean } | null = null;

  el.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || petAnchored) return;
    if (ignoreButtons && (e.target as HTMLElement).closest("button, svg.header-mascot")) return;
    clearTimers();
    capsule.classList.remove("hover-intent");
    dragCandidate = { pointerId: e.pointerId, x: e.screenX, y: e.screenY, fired: false };
    try {
      el.setPointerCapture(e.pointerId);
    } catch {
      // ignore
    }
  });

  window.addEventListener(
    "pointermove",
    (e) => {
      if (!dragCandidate || e.pointerId !== dragCandidate.pointerId || dragCandidate.fired) return;
      if (Math.hypot(e.screenX - dragCandidate.x, e.screenY - dragCandidate.y) >= 5) {
        dragCandidate.fired = true;
        suppressCapsuleClickUntil = performance.now() + 500;
        clearTimers();
        capsule.classList.remove("hover-intent");
        void invoke("begin_island_drag");
      }
    },
    { passive: true }
  );

  const clearCand = (e: PointerEvent) => {
    if (dragCandidate && e.pointerId === dragCandidate.pointerId) {
      dragCandidate = null;
      try {
        if (el.hasPointerCapture(e.pointerId)) {
          el.releasePointerCapture(e.pointerId);
        }
      } catch {
        // ignore
      }
    }
  };
  window.addEventListener("pointerup", clearCand);
  window.addEventListener("pointercancel", clearCand);
  el.addEventListener("lostpointercapture", () => {
    dragCandidate = null;
  });
}

function syncCoexistenceChrome() {
  if (!state) return;
  const gen = state.config.general;
  const coexist = Boolean(gen.coexistence_mode);
  shell.dataset.minimal = isMinimalVisual() ? "true" : "false";
  shell.dataset.panelStyle = (gen.island_panel_style as IslandPanelStyle | undefined) ?? "instrument";
  shell.dataset.mascot = gen.show_mascot_in_capsule === false ? "false" : "true";
  shell.dataset.mascotPos = gen.mascot_capsule_position ?? "left";
  shell.dataset.petAnchored = petAnchored ? "true" : "false";
  syncClockInterval();
  btnUndock.style.display = coexist || petAnchored ? "none" : "inline-flex";
  capsule.title = coexist
    ? "悬停/点击展开 · 沿屏幕边缘拖动切换停靠位置（同时显示模式）"
    : "悬停/点击展开 · 沿边缘拖动换位 · 向屏幕内拖出变回汉堡";
  islandHeader.title = coexist
    ? "拖动顶部栏可沿屏幕边缘切换位置"
    : "拖动顶部栏可移动或拖出变回汉堡";
  edgeGrip.title = coexist
    ? "拖动此边缘把手可沿屏幕边缘切换位置"
    : "拖动此边缘把手可沿屏幕边缘换位或向桌面拖出变回汉堡";
}

function handleEvent(ev: AppEvent) {
  if (!state) return;
  switch (ev.type) {
    case "dock_state_changed": {
      const prevEdge = state.dock_edge;
      state.docked = ev.payload.docked;
      state.dock_edge = ev.payload.edge;
      state.dock_ratio = ev.payload.ratio;
      state.island_open = ev.payload.open;
      petAnchored = Boolean(ev.payload.pet_anchored);
      shell.dataset.edge = ev.payload.edge;
      syncCoexistenceChrome();
      if (ev.payload.capsule_x !== undefined && ev.payload.capsule_y !== undefined) {
        capsuleAnchorInOpen = { x: ev.payload.capsule_x, y: ev.payload.capsule_y };
      }
      if (ev.payload.focus_module_id) {
        const focusRaw = ev.payload.focus_module_id;
        let focusModId = focusRaw;
        if (focusRaw === "health-water") {
          healthSubTab = "water";
          focusModId = "health-reminder";
        } else if (focusRaw === "health-sedentary") {
          healthSubTab = "sedentary";
          focusModId = "health-reminder";
        }
        const targetMod = getEnabledModules().find(
          (m) => m.manifest.id === focusModId
        );
        if (targetMod) {
          activePageModuleId = targetMod.manifest.id;
          rememberActivePage(targetMod.manifest.id);
          renderCards();
        }
      }
      updateCapsuleClockAndChips();
      if (petAnchored) {
        if (ev.payload.open) {
          beginStage2Open(ev.payload.capsule_x, ev.payload.capsule_y);
        } else {
          pinnedOpen = false;
          updateHeaderButtonIcons();
          if (morphPhase === "open" || morphPhase === "opening") {
            beginCollapseMorph(ev.payload.capsule_x, ev.payload.capsule_y);
          } else {
            setOpenImmediate(false);
          }
        }
        break;
      }
      if (!ev.payload.docked && !state.config.general.coexistence_mode) {
        pinnedOpen = false;
        updateHeaderButtonIcons();
        setOpenImmediate(false);
        break;
      }
      if (prevEdge !== ev.payload.edge && !ev.payload.open) {
        setOpenImmediate(false);
        break;
      }
      if (ev.payload.open) {
        beginStage2Open(ev.payload.capsule_x, ev.payload.capsule_y);
      } else {
        pinnedOpen = false;
        updateHeaderButtonIcons();
        if (morphPhase === "collapsed") {
          setOpenImmediate(false);
        } else {
          beginCollapseMorph(ev.payload.capsule_x, ev.payload.capsule_y);
        }
      }
      break;
    }
    case "island_visibility_changed":
      state.island_open = ev.payload.open;
      if (petAnchored) {
        if (ev.payload.open) {
          beginStage2Open();
        } else {
          pinnedOpen = false;
          updateHeaderButtonIcons();
          if (morphPhase === "open" || morphPhase === "opening") {
            beginCollapseMorph();
          } else {
            setOpenImmediate(false);
          }
        }
        break;
      }
      if (!state.docked && !state.config.general.coexistence_mode) {
        pinnedOpen = false;
        updateHeaderButtonIcons();
        setOpenImmediate(false);
        break;
      }
      if (ev.payload.open) {
        beginStage2Open();
      } else {
        pinnedOpen = false;
        updateHeaderButtonIcons();
        beginCollapseMorph();
      }
      break;
    case "pet_mood_changed":
      state.mood = ev.payload.mood;
      if (ev.payload.mood === "happy" || ev.payload.mood === "celebrate") {
        capMascot.react("happy");
        headerMascot.react("happy");
      }
      syncMascotState();
      break;
    case "pet_palette_changed":
      state.config.pet.palette = ev.payload.palette;
      syncActiveBurgerTheme();
      break;
    case "module_data_updated":
      state.module_data[ev.payload.module_id] = ev.payload.payload;
      if (ev.payload.module_id === "weather") {
        weatherLoading = false;
      }
      if (ev.payload.module_id === "input-status") {
        syncInputStatusLights();
      }
      if (ev.payload.module_id === "ai-agent-hud") {
        const hud = ev.payload.payload as AiAgentHudPayload | undefined;
        const sessions = hud?.sessions ?? [];
        const approvals = hud?.pending_approvals ?? [];
        const waitingSessions = sessions.filter((s) => s.phase === "waiting_approval");
        const prevSessionCount = lastAgentSessionCount;
        lastAgentSessionCount = sessions.length;

        if (hud?.auto_open_bubble && (approvals.length > 0 || waitingSessions.length > 0)) {
          const unseenApproval = approvals.some((a) => !autoOpenedApprovalIds.has(a.approval_id));
          for (const a of approvals) {
            autoOpenedApprovalIds.add(a.approval_id);
          }
          let unseenWaiting = false;
          for (const s of waitingSessions) {
            const key = `${s.session_id}:${s.updated_at_ms}`;
            if (!autoOpenedWaitingKeys.has(key)) {
              unseenWaiting = true;
              autoOpenedWaitingKeys.add(key);
            }
          }
          if (agentAutoCollapseTimer !== null) {
            window.clearTimeout(agentAutoCollapseTimer);
            agentAutoCollapseTimer = null;
          }
          if ((unseenApproval || unseenWaiting) && (morphPhase === "collapsed" || morphPhase === "swell")) {
            triggerEdgeGlow("#f59e0b");
            activePageModuleId = "ai-agent-hud";
            bentoHeroId = "ai-agent-hud";
            rememberActivePage("ai-agent-hud");
            islandAutoExpandedForAgent = true;
            void invoke("expand_island");
          }
        } else if (
          ((prevSessionCount > 0 && sessions.length === 0) ||
            (islandAutoExpandedForAgent && waitingSessions.length === 0 && approvals.length === 0)) &&
          (morphPhase === "open" || morphPhase === "opening") &&
          !pinnedOpen &&
          !hasActiveTextInput() &&
          (islandAutoExpandedForAgent || activePageModuleId === "ai-agent-hud")
        ) {
          // 延迟收起：连续的权限请求/状态抖动期间不反复展开收缩
          if (agentAutoCollapseTimer === null) {
            agentAutoCollapseTimer = window.setTimeout(() => {
              agentAutoCollapseTimer = null;
              const cur = state?.module_data["ai-agent-hud"] as AiAgentHudPayload | undefined;
              const stillWaiting =
                (cur?.pending_approvals?.length ?? 0) > 0 ||
                (cur?.sessions ?? []).some((s) => s.phase === "waiting_approval");
              if (
                !stillWaiting &&
                (morphPhase === "open" || morphPhase === "opening") &&
                !pinnedOpen &&
                !hasActiveTextInput() &&
                (islandAutoExpandedForAgent || activePageModuleId === "ai-agent-hud")
              ) {
                islandAutoExpandedForAgent = false;
                void invoke("collapse_island");
              }
            }, AGENT_AUTO_COLLAPSE_DELAY_MS);
          }
        }
      }
      renderCards(ev.payload.module_id);
      break;
    case "module_state_changed": {
      const target = state.modules.find((m) => m.manifest.id === ev.payload.module_id);
      if (target) {
        target.enabled = ev.payload.enabled;
        target.running = ev.payload.running;
      }
      if (!ev.payload.enabled) {
        delete state.module_data[ev.payload.module_id];
      }
      if (ev.payload.module_id === "input-status") {
        syncInputStatusLights();
      }
      lastRenderedModuleIds = "";
      lastSidebarModulesKey = "";
      lastTabsModulesKey = "";
      renderCards();
      break;
    }
    case "config_updated":
      state.config = ev.payload.config;
      syncActiveBurgerTheme();
      if (state.config.general.minimal_capsule) {
        clearInputHudNotice(true);
      }
      syncCoexistenceChrome();
      syncInputStatusLights();
      updateCapsuleClockAndChips();
      if (morphPhase === "collapsed") {
        setOpenImmediate(false);
      }
      lastRenderedModuleIds = "";
      lastPagerFooterKey = "";
      lastSidebarModulesKey = "";
      lastTabsModulesKey = "";
      renderCards();
      break;
    case "cursor_gaze": {
      const { gx, gy } = ev.payload;
      lastInteractionAt = Date.now();
      capMascot.setGaze(gx * 2.8, gy * 1.4);
      headerMascot.setGaze(gx * 2.8, gy * 1.4);
      break;
    }
    case "auto_avoid_state_changed":
      autoAvoiding = Boolean(ev.payload.avoiding);
      if (autoAvoiding) {
        clearInputHudNotice(true);
      }
      syncCoexistenceChrome();
      if (!autoAvoiding && !petAnchored && !isMinimalVisual()) {
        syncDynamicCapsuleSize();
      }
      if (morphPhase === "collapsed" || morphPhase === "swell") {
        const edge = currentEdge();
        const isSide = edge === "left" || edge === "right";
        if (!autoAvoiding && !petAnchored && !isMinimalVisual()) {
          if (!isSide && dynamicCapsuleHorizW > sentWindowHorizW) {
            xSpring.pos += (dynamicCapsuleHorizW - sentWindowHorizW) * 0.5;
            sentWindowHorizW = dynamicCapsuleHorizW;
            pendingWindowShrink = false;
            void invoke("resize_island_capsule", {
              horizVisW: dynamicCapsuleHorizW,
              vertVisH: dynamicCapsuleVertH,
            }).catch(() => {});
          } else if (isSide && dynamicCapsuleVertH > sentWindowVertH) {
            ySpring.pos += (dynamicCapsuleVertH - sentWindowVertH) * 0.5;
            sentWindowVertH = dynamicCapsuleVertH;
            pendingWindowShrink = false;
            void invoke("resize_island_capsule", {
              horizVisW: dynamicCapsuleHorizW,
              vertVisH: dynamicCapsuleVertH,
            }).catch(() => {});
          }
        }
        const rest = collapsedRestRect(edge);
        xSpring.tune(SPRING_SWELL.k, 0.88);
        ySpring.tune(SPRING_SWELL.k, 0.88);
        wSpring.tune(SPRING_SWELL.k, 0.88);
        hSpring.tune(SPRING_SWELL.k, 0.88);
        xSpring.target = rest.x;
        ySpring.target = rest.y;
        wSpring.target = rest.w;
        hSpring.target = rest.h;
        ensureMorphLoop();
      }
      break;
    case "input_hud_notice":
      showInputHudNotice(ev.payload);
      break;
    case "update_status_changed":
      state.update = ev.payload;
      updateHeaderButtonIcons();
      break;
    default:
      break;
  }
}

function findScrollableAncestor(el: Element | null, boundary: HTMLElement): HTMLElement | null {
  let cur = el;
  while (cur && cur !== boundary) {
    if (cur instanceof HTMLElement) {
      const ov = getComputedStyle(cur).overflowY;
      if ((ov === "auto" || ov === "scroll") && cur.scrollHeight > cur.clientHeight + 2) {
        return cur;
      }
    }
    cur = cur.parentElement;
  }
  return null;
}

function bindWheelPageSwitch(container: HTMLElement, layout: IslandLayoutMode) {
  container.addEventListener(
    "wheel",
    (e) => {
      if (currentLayoutMode() !== layout) return;
      const target = e.target as Element | null;
      const scrollBox = findScrollableAncestor(target, container);
      if (scrollBox && Math.abs(e.deltaY) >= Math.abs(e.deltaX)) {
        return;
      }
      const delta = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
      if (Math.abs(delta) < 12) return;
      const now = performance.now();
      if (now - lastWheelTurnAt < 220) return;
      lastWheelTurnAt = now;
      turnPager(delta > 0 ? 1 : -1);
    },
    { passive: true }
  );
}

async function main() {
  subscribeUiTheme(() => {
    // CSS tokens react automatically
  });

  window.addEventListener("storage", (e) => {
    if (e.key === LS_TEMP_UNIT) {
      updateCapsuleClockAndChips();
      renderCards();
    }
  });

  const markActivity = () => {
    lastInteractionAt = Date.now();
    syncMascotState();
  };
  window.addEventListener("pointerdown", markActivity, { passive: true });
  window.addEventListener("keydown", markActivity, { passive: true });

  updateHeaderButtonIcons();
  syncClockInterval();

  bindDragGesture(capsule, false);
  bindDragGesture(edgeGrip, false);
  bindDragGesture(islandHeader, true);

  headerMascotSvg.addEventListener("click", (e) => {
    e.stopPropagation();
    headerMascot.react("happy");
    capMascot.react("happy");
    void invoke("report_pet_interaction", { action: "poke" });
  });

  morphEl.addEventListener("mousemove", (e) => {
    const activeSvg =
      morphPhase === "open" || morphPhase === "opening" ? headerMascotSvg : capMascotSvg;
    const rect = activeSvg.getBoundingClientRect();
    const cx = rect.left + rect.width * 0.5;
    const cy = rect.top + rect.height * 0.5;
    const gx = ((e.clientX - cx) / 28);
    const gy = ((e.clientY - cy) / 36);
    capMascot.setGaze(gx, gy);
    headerMascot.setGaze(gx, gy);
  });

  pagerPrev.addEventListener("click", () => turnPager(-1));
  pagerNext.addEventListener("click", () => turnPager(1));
  bindWheelPageSwitch(pagerShell, "single");
  bindWheelPageSwitch(tabsShell, "tabs");
  bindWheelPageSwitch(sidebarShell, "sidebar");

  sidebarRail.addEventListener("click", (e) => {
    const btn = (e.target as HTMLElement | null)?.closest<HTMLButtonElement>("[data-rail-id]");
    const tid = btn?.dataset.railId;
    markHoverNavManual(e.clientX, e.clientY);
    if (tid && tid !== activePageModuleId) {
      islandAutoExpandedForAgent = false;
      activePageModuleId = tid;
      rememberActivePage(tid);
      renderCards(undefined, { skipCapsule: true });
    }
  });
  sidebarRail.addEventListener("pointermove", (e) => {
    const btn = (e.target as HTMLElement | null)?.closest<HTMLButtonElement>("[data-rail-id]");
    const tid = btn?.dataset.railId;
    if (!tid) {
      resetHoverNav();
      return;
    }
    scheduleHoverNav(tid, e.clientX, e.clientY, (id) => {
      islandAutoExpandedForAgent = false;
      activePageModuleId = id;
      rememberActivePage(id);
      renderCards(undefined, { skipCapsule: true });
    });
  });
  sidebarRail.addEventListener("pointerleave", () => {
    resetHoverNav();
    hoverNavSelectedAt = null;
  });

  tabsStrip.addEventListener("click", (e) => {
    const btn = (e.target as HTMLElement | null)?.closest<HTMLButtonElement>("[data-strip-id]");
    const tid = btn?.dataset.stripId;
    markHoverNavManual(e.clientX, e.clientY);
    if (tid && tid !== activePageModuleId) {
      islandAutoExpandedForAgent = false;
      activePageModuleId = tid;
      rememberActivePage(tid);
      renderCards(undefined, { skipCapsule: true });
    }
  });
  tabsStrip.addEventListener("pointermove", (e) => {
    const btn = (e.target as HTMLElement | null)?.closest<HTMLButtonElement>("[data-strip-id]");
    const tid = btn?.dataset.stripId;
    if (!tid) {
      resetHoverNav();
      return;
    }
    scheduleHoverNav(tid, e.clientX, e.clientY, (id) => {
      islandAutoExpandedForAgent = false;
      activePageModuleId = id;
      rememberActivePage(id);
      renderCards(undefined, { skipCapsule: true });
    });
  });
  tabsStrip.addEventListener("pointerleave", () => {
    resetHoverNav();
    hoverNavSelectedAt = null;
  });

  function detectCapsuleHoverModule(target: EventTarget | null): string | null {
    if (!state?.config.general.hover_open_module || isMinimalVisual()) {
      return null;
    }
    if (!(target instanceof Element)) return null;
    if (target.closest("#cap-mascot") || target.closest("#cap-clock")) {
      return null;
    }
    return target.closest<HTMLElement>("[data-cap-module-id]")?.dataset.capModuleId ?? null;
  }

  function applyPendingHoverModule() {
    const modId = pendingHoverModuleId;
    pendingHoverModuleId = null;
    if (!modId) return;
    const enabled = getEnabledModules();
    if (!enabled.some((m) => m.manifest.id === modId)) return;
    activePageModuleId = modId;
    bentoHeroId = modId;
    rememberActivePage(modId);
    renderCards();
  }

  function cancelHoverExpandIntent() {
    if (hoverExpandTimer !== null) {
      window.clearTimeout(hoverExpandTimer);
      hoverExpandTimer = null;
    }
    if (morphPhase === "swell") {
      cancelStage1Swell();
    }
  }

  function isPointerInHealthBadgeZone(e: MouseEvent): boolean {
    if (capHealthBadges.childElementCount === 0 || isMinimalVisual()) {
      return false;
    }
    const r = capHealthBadges.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return false;
    const edge = currentEdge();
    const isSide = edge === "left" || edge === "right";
    const isTrailing =
      (state?.config.general.mascot_capsule_position ?? "left") !== "right" &&
      capInputLights.hidden;
    if (!isSide) {
      return e.clientX >= r.left - 4 && (isTrailing ? true : e.clientX <= r.right + 4);
    }
    return e.clientY >= r.top - 4 && (isTrailing ? true : e.clientY <= r.bottom + 4);
  }

  capsule.addEventListener("mousemove", (e) => {
    if (morphPhase === "collapsed" || morphPhase === "swell") {
      if (isPointerInHealthBadgeZone(e)) {
        pendingHoverModuleId = null;
        cancelHoverExpandIntent();
        return;
      }
      if (state?.config.general.click_to_expand) {
        return;
      }
      pendingHoverModuleId = detectCapsuleHoverModule(e.target);
      if (morphPhase === "collapsed" && hoverExpandTimer === null) {
        startStage1Swell();
        hoverExpandTimer = window.setTimeout(() => {
          hoverExpandTimer = null;
          applyPendingHoverModule();
          void invoke("expand_island");
        }, 200);
      }
    }
  });

  morphEl.addEventListener("mouseenter", (e) => {
    markActivity();
    outsideLeaveStartDist = null;
    capMascot.setHovered(true);
    headerMascot.setHovered(true);
    if (leaveCollapseTimer !== null) {
      window.clearTimeout(leaveCollapseTimer);
      leaveCollapseTimer = null;
    }
    if (morphPhase === "collapsing") {
      void invoke("expand_island");
      return;
    }
    if (morphPhase === "open" || morphPhase === "opening") {
      return;
    }
    if (isPointerInHealthBadgeZone(e)) {
      pendingHoverModuleId = null;
      cancelHoverExpandIntent();
      return;
    }
    if (state?.config.general.click_to_expand) {
      return;
    }
    pendingHoverModuleId = detectCapsuleHoverModule(e.target);
    startStage1Swell();
    if (hoverExpandTimer !== null) window.clearTimeout(hoverExpandTimer);
    hoverExpandTimer = window.setTimeout(() => {
      hoverExpandTimer = null;
      applyPendingHoverModule();
      void invoke("expand_island");
    }, 200);
  });

  morphEl.addEventListener("mouseleave", () => {
    pendingHoverModuleId = null;
    capMascot.setHovered(false);
    headerMascot.setHovered(false);
    if (hoverExpandTimer !== null) {
      window.clearTimeout(hoverExpandTimer);
      hoverExpandTimer = null;
    }
    if (morphPhase === "swell") {
      cancelStage1Swell();
      if (!petAnchored) return;
    }
    if (petAnchored && !pinnedOpen && !hasActiveTextInput()) {
      if (leaveCollapseTimer !== null) window.clearTimeout(leaveCollapseTimer);
      leaveCollapseTimer = window.setTimeout(() => {
        leaveCollapseTimer = null;
        if (petAnchored && !pinnedOpen && !hasActiveTextInput()) {
          void invoke("hover_hide_pet_island", { force: false });
        }
      }, leaveCollapseDelayMs(260));
      return;
    }
    if ((morphPhase === "open" || morphPhase === "opening") && !pinnedOpen && !hasActiveTextInput()) {
      if (leaveCollapseTimer !== null) window.clearTimeout(leaveCollapseTimer);
      leaveCollapseTimer = window.setTimeout(() => {
        leaveCollapseTimer = null;
        if (!pinnedOpen && !hasActiveTextInput()) {
          void invoke("collapse_island");
        }
      }, leaveCollapseDelayMs(150));
    }
  });

  capHealthBadges.addEventListener("mouseenter", () => {
    pendingHoverModuleId = null;
    cancelHoverExpandIntent();
  });

  capHealthBadges.addEventListener("mouseleave", (e) => {
    if (
      !state?.config.general.click_to_expand &&
      morphPhase === "collapsed" &&
      hoverExpandTimer === null &&
      e.relatedTarget instanceof Node &&
      morphEl.contains(e.relatedTarget) &&
      !isPointerInHealthBadgeZone(e)
    ) {
      startStage1Swell();
      hoverExpandTimer = window.setTimeout(() => {
        hoverExpandTimer = null;
        applyPendingHoverModule();
        void invoke("expand_island");
      }, 200);
    }
  });

  healthSideBubble.addEventListener("mouseenter", () => {
    markActivity();
    outsideLeaveStartDist = null;
    if (leaveCollapseTimer !== null) {
      window.clearTimeout(leaveCollapseTimer);
      leaveCollapseTimer = null;
    }
  });

  window.addEventListener(
    "mousemove",
    (e) => {
      if ((morphPhase !== "open" && morphPhase !== "opening") || pinnedOpen || hasActiveTextInput()) {
        outsideLeaveStartDist = null;
        return;
      }
      const rect = activeIslandBoundingRect();
      if (isPointerInsideRect(e.clientX, e.clientY, rect)) {
        outsideLeaveStartDist = null;
        return;
      }
      const bubbleCount = Number(healthSideBubble.dataset.count || "0");
      if (bubbleCount > 0 && isPointerInsideRect(e.clientX, e.clientY, healthSideBubble.getBoundingClientRect())) {
        outsideLeaveStartDist = null;
        return;
      }
      const dist = distToRect(e.clientX, e.clientY, rect);
      if (outsideLeaveStartDist === null) {
        outsideLeaveStartDist = dist;
      }
      if (
        dist > OUTER_RETREAT_MARGIN_PX ||
        (dist - outsideLeaveStartDist >= OUTWARD_MOVE_THRESHOLD_PX && dist > 12)
      ) {
        triggerImmediateOutsideCollapse();
      }
    },
    { passive: true }
  );

  document.documentElement.addEventListener("mouseleave", (e) => {
    if ((morphPhase !== "open" && morphPhase !== "opening") || pinnedOpen || hasActiveTextInput()) {
      return;
    }
    const edge = currentEdge();
    const atAnchoredEdge =
      (edge === "top" && e.clientY <= 2) ||
      (edge === "bottom" && e.clientY >= window.innerHeight - 2) ||
      (edge === "left" && e.clientX <= 2) ||
      (edge === "right" && e.clientX >= window.innerWidth - 2);
    if (!atAnchoredEdge) {
      triggerImmediateOutsideCollapse();
    }
  });

  healthSideBubble.addEventListener("mouseleave", () => {
    if (petAnchored && !pinnedOpen && !hasActiveTextInput()) {
      if (leaveCollapseTimer !== null) window.clearTimeout(leaveCollapseTimer);
      leaveCollapseTimer = window.setTimeout(() => {
        leaveCollapseTimer = null;
        if (petAnchored && !pinnedOpen && !hasActiveTextInput()) {
          void invoke("hover_hide_pet_island", { force: false });
        }
      }, leaveCollapseDelayMs(260));
      return;
    }
    if ((morphPhase === "open" || morphPhase === "opening") && !pinnedOpen && !hasActiveTextInput()) {
      if (leaveCollapseTimer !== null) window.clearTimeout(leaveCollapseTimer);
      leaveCollapseTimer = window.setTimeout(() => {
        leaveCollapseTimer = null;
        if (!pinnedOpen && !hasActiveTextInput()) {
          void invoke("collapse_island");
        }
      }, leaveCollapseDelayMs(150));
    }
  });

  capsule.addEventListener(
    "pointerdown",
    (e) => {
      if (e.button !== 0) {
        lastCapsulePointerDownModId = null;
        return;
      }
      lastCapsulePointerDownModId = detectCapsuleHoverModule(e.target);
    },
    { capture: true }
  );

  capsule.addEventListener("click", (e) => {
    if (performance.now() < suppressCapsuleClickUntil) {
      lastCapsulePointerDownModId = null;
      return;
    }
    clearTimers();
    const clickedModId =
      detectCapsuleHoverModule(e.target) ??
      detectCapsuleHoverModule(document.elementFromPoint(e.clientX, e.clientY)) ??
      lastCapsulePointerDownModId;
    lastCapsulePointerDownModId = null;
    if (clickedModId === "ai-agent-hud") {
      acknowledgeCurrentAgentAlerts(
        state?.module_data["ai-agent-hud"] as AiAgentHudPayload | undefined
      );
    }
    pendingHoverModuleId = clickedModId;
    applyPendingHoverModule();
    pendingClickKick = true;
    void invoke("expand_island");
  });

  const LAYOUT_CYCLE: IslandLayoutMode[] = ["single", "bento", "sidebar", "tabs", "grid", "stack"];
  btnLayoutCycle?.addEventListener("click", (e) => {
    e.stopPropagation();
    const cur = currentLayoutMode();
    const idx = LAYOUT_CYCLE.indexOf(cur);
    const next = LAYOUT_CYCLE[(idx + 1) % LAYOUT_CYCLE.length];
    if (state) {
      state.config.general.island_layout = next;
    }
    lastRenderedModuleIds = "";
    renderCards();
    void invoke("set_island_layout", { layout: next });
  });

  btnPin.addEventListener("click", () => {
    pinnedOpen = !pinnedOpen;
    updateHeaderButtonIcons();
  });

  window.addEventListener("contextmenu", (e) => {
    const target = e.target as HTMLElement | null;
    if (!target || !(target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement)) {
      e.preventDefault();
    }
  });

  document.addEventListener("pointerdown", (e) => {
    const target = e.target as HTMLElement | null;
    if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
      void invoke("set_island_input_active", { active: true });
    }
  });

  document.addEventListener("focusout", () => {
    window.setTimeout(() => {
      if (!hasActiveTextInput()) {
        void invoke("set_island_input_active", { active: false });
      }
    }, 0);
  });

  btnModules.addEventListener("click", () => {
    pinnedOpen = false;
    updateHeaderButtonIcons();
    const layout = currentLayoutMode();
    const isSingleLike = layout === "single" || layout === "sidebar" || layout === "tabs";
    const section = isSingleLike && activePageModuleId ? activePageModuleId : "modules";
    void invoke("open_onboarding", { step: 2, section });
  });

  btnUndock.addEventListener("click", () => {
    pinnedOpen = false;
    updateHeaderButtonIcons();
    void invoke("undock_to_pet");
  });

  window.addEventListener("keydown", (e) => {
    const layout = currentLayoutMode();
    const isSingleLike = layout === "single" || layout === "sidebar" || layout === "tabs";
    if (e.key === "Escape") {
      if (weatherPickerOpen) {
        weatherPickerOpen = false;
        document.getElementById("weather-city-input")?.blur();
        void invoke("set_island_input_active", { active: false });
        renderCards("weather");
        return;
      }
      if (hasActiveTextInput()) {
        (document.activeElement as HTMLElement | null)?.blur();
        void invoke("set_island_input_active", { active: false });
      }
      pinnedOpen = false;
      updateHeaderButtonIcons();
      void invoke("collapse_island");
    } else if ((morphPhase === "open" || morphPhase === "opening") && !hasActiveTextInput()) {
      const wcCard = document.querySelector<HTMLElement>('.card[data-module-id="word-cards"]');
      const wcActive =
        wcCard &&
        wcCard.offsetParent !== null &&
        (!isSingleLike || activePageModuleId === "word-cards");
      if (wcActive) {
        if (e.key === " ") {
          const flash = wcCard.querySelector<HTMLElement>("#wc-flash-toggle");
          if (flash) {
            e.preventDefault();
            flash.click();
            return;
          }
          if (wordQuizCorrectPicked) {
            const nextBtn = wcCard.querySelector<HTMLButtonElement>("#btn-wc-next");
            if (nextBtn) {
              e.preventDefault();
              nextBtn.click();
              return;
            }
          }
        } else if (e.key === "Enter" && wordQuizCorrectPicked) {
          const nextBtn = wcCard.querySelector<HTMLButtonElement>("#btn-wc-next");
          if (nextBtn) {
            e.preventDefault();
            nextBtn.click();
            return;
          }
        } else if (e.key === "1") {
          const b = wcCard.querySelector<HTMLButtonElement>("#btn-wc-forgot");
          if (b) {
            e.preventDefault();
            b.click();
            return;
          }
        } else if (e.key === "2") {
          const b = wcCard.querySelector<HTMLButtonElement>("#btn-wc-fuzzy");
          if (b) {
            e.preventDefault();
            b.click();
            return;
          }
        } else if (e.key === "3") {
          const b = wcCard.querySelector<HTMLButtonElement>("#btn-wc-know");
          if (b) {
            e.preventDefault();
            b.click();
            return;
          }
        } else if (e.key === "4") {
          const b = wcCard.querySelector<HTMLButtonElement>("#btn-wc-easy");
          if (b) {
            e.preventDefault();
            b.click();
            return;
          }
        }
      }
      if (isSingleLike) {
        if (e.key === "ArrowLeft") {
          e.preventDefault();
          turnPager(-1);
        } else if (e.key === "ArrowRight") {
          e.preventDefault();
          turnPager(1);
        }
      }
    }
  });

  const pendingEvents: AppEvent[] = [];
  const channel = new Channel<AppEvent>();
  channel.onmessage = (ev) => {
    if (!state) {
      pendingEvents.push(ev);
      return;
    }
    handleEvent(ev);
  };

  state = await invoke<AppSnapshot>("subscribe_events", { onEvent: channel });
  const caps = await invoke<AppCapabilities>("get_app_capabilities").catch(() => ({
    has_pet_window: true,
    has_pro_pet: false,
    has_pet_game: false,
    has_wardrobe: false,
    has_social: false,
  }));
  autoAvoiding = Boolean(state.auto_avoiding);
  capsLockOn = Boolean(state.caps_lock_on);
  syncInputStatusLights();
  const rawLastPage = state.last_island_page || localStorage.getItem(LS_LAST_PAGE_MODULE) || null;
  activePageModuleId = rawLastPage === "input-status" ? null : rawLastPage;
  lastSavedPageModuleId = state.last_island_page ?? null;
  if (caps.has_social && resonanceBarEl) {
    socialBarActive = true;
    mountIslandSocialBar(resonanceBarEl, () => syncOpenPanelSize());
  }
  if (caps.has_pet_game) {
    let snap: PetGameSnapshot | null = null;
    for (let attempt = 0; attempt < 3; attempt++) {
      try {
        snap = await invoke<PetGameSnapshot>("plugin:hanbao-pro|pet_game_get_state");
        break;
      } catch {
        if (attempt < 2) {
          await new Promise<void>((resolve) => window.setTimeout(resolve, 40));
        }
      }
    }
    latestGameSnap = snap;
    equippedGamePalette = snap?.equipped.palette ?? null;
    renderResonanceBar();
    void listen<PetGameSnapshot>("pet-game:state-changed", (ev) => {
      latestGameSnap = ev.payload;
      renderResonanceBar();
      const next = ev.payload.equipped.palette;
      if (next !== equippedGamePalette) {
        equippedGamePalette = next;
        syncActiveBurgerTheme();
        renderCards();
      }
    });
  }
  syncActiveBurgerTheme();
  shell.dataset.edge = state.dock_edge || "top";
  syncCoexistenceChrome();
  startupSnapUntil = performance.now() + 2500;
  if (!state.island_open) {
    const preRest = collapsedRestRect(currentEdge());
    xSpring.snap(preRest.x);
    ySpring.snap(preRest.y);
    wSpring.snap(preRest.w);
    hSpring.snap(preRest.h);
    applyMorphDom();
  }
  renderCards();
  setOpenImmediate(state.island_open);
  if (pendingEvents.length > 0) {
    const queued = pendingEvents.splice(0, pendingEvents.length);
    for (const ev of queued) {
      handleEvent(ev);
    }
  }
  if (morphPhase === "collapsed") {
    syncDynamicCapsuleSize(true);
    window.requestAnimationFrame(() => {
      if (morphPhase === "collapsed") {
        syncDynamicCapsuleSize(true);
      }
    });
  }

  window.addEventListener("resize", () => {
    if (morphPhase === "collapsed" && !petAnchored) {
      syncDynamicCapsuleSize(true);
    }
  });

  if (typeof ResizeObserver !== "undefined") {
    const capRo = new ResizeObserver(() => {
      if (morphPhase === "collapsed") {
        syncDynamicCapsuleSize();
      }
    });
    capRo.observe(capsuleTrack);
  }
  document.fonts?.ready.then(() => {
    if (morphPhase === "collapsed") {
      syncDynamicCapsuleSize(true);
    }
  });
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden && morphPhase === "collapsed") {
      syncDynamicCapsuleSize(true);
    }
  });

  // Local 10Hz lyric sync ticker (zero IPC overhead).
  window.setInterval(() => {
    const m = state?.module_data["media-smtc"] as MediaSmtcPayload | undefined;
    if (m?.has_session && m.playback_status === "playing") {
      syncMediaLiveDom();
    }
  }, 100);
}

main().catch((err) => {
  console.error("[hanbao-island] init error:", err);
});

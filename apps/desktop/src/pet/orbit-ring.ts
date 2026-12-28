import { invoke } from "@tauri-apps/api/core";
import { icon, type IconName } from "../shared/icons";
import type {
  AiQuotaPayload,
  ClipboardShelfPayload,
  HealthReminderPayload,
  MediaSmtcPayload,
  PetForm,
  PetIslandMode,
  PomodoroFocusPayload,
  SysinfoPayload,
  WeatherPayload,
  WirelessBatteryPayload,
} from "../shared/types";

export interface OrbitRingStateInput {
  mode: PetIslandMode;
  tunnelModules: string[];
  ringModules: string[];
  autoRotate: boolean;
  burgerSizePx: number;
  petVisible: boolean;
  docked: boolean;
  coexistenceMode: boolean;
  menuOpen: boolean;
  clock12h: boolean;
  clockSeconds: boolean;
  enabledModules: Set<string>;
  moduleData: Record<string, unknown>;
}

interface TunnelItem {
  id: string;
  moduleId: string | null;
  iconName: IconName | null;
  text: string;
  marquee: boolean;
  alert: boolean;
  estWidth: number;
}

interface OrbitUnitSpec {
  id: string;
  moduleId: string;
  iconName: IconName;
  value: string;
  progress: number | null;
  alert: boolean;
  title: string;
}

interface UnitDomEntry {
  spec: OrbitUnitSpec;
  el: HTMLButtonElement;
  ringCircle: SVGCircleElement | null;
  valueEl: HTMLElement;
  iconEl: HTMLElement;
}

type UnrollPhase = "idle" | "retracting" | "expanded" | "unfurling";

const TUNNEL_WIDTH_BUDGET = 210;
const MAX_TUNNEL_ITEMS = 3;
const UNIT_SIZE = 38;
const UNIT_RING_CIRCUMFERENCE = 2 * Math.PI * 17; // r=17 inside 38x38 viewBox

function clamp(v: number, lo: number, hi: number): number {
  return Math.max(lo, Math.min(hi, v));
}

function normalizeDeg(deg: number): number {
  let d = deg % 360;
  if (d < 0) d += 360;
  return d;
}

function formatMmSs(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}`;
}

function formatClock(clock12h: boolean, showSeconds: boolean): string {
  const d = new Date();
  let h = d.getHours();
  if (clock12h) {
    h = h % 12 || 12;
  }
  const hh = String(h).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  if (showSeconds) {
    const ss = String(d.getSeconds()).padStart(2, "0");
    return `${hh}:${mm}:${ss}`;
  }
  return `${hh}:${mm}`;
}

function weatherIconName(code: number, isDay = true): IconName {
  if (code === 0) return isDay ? "sun" : "moon";
  if (code <= 3) return "cloud";
  if (code === 45 || code === 48) return "mist";
  if ((code >= 51 && code <= 67) || (code >= 80 && code <= 82)) return "cloudRain";
  if ((code >= 71 && code <= 77) || code === 85 || code === 86) return "snow";
  if (code >= 95) return "storm";
  return "cloud";
}

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

export function createOrbitRingController(opts: {
  layerEl: HTMLElement;
  trackSvgEl: SVGSVGElement;
  unitsEl: HTMLElement;
  tunnelEl: HTMLButtonElement;
  onUserActive?: () => void;
}) {
  const { layerEl, trackSvgEl, unitsEl, tunnelEl, onUserActive } = opts;

  let state: OrbitRingStateInput = {
    mode: "hover",
    tunnelModules: ["clock", "pomodoro-focus"],
    ringModules: [
      "sysinfo",
      "wireless-battery",
      "weather",
      "health-water",
      "health-sedentary",
      "pomodoro-focus",
      "clipboard-shelf",
      "ai-quota",
      "media-smtc",
    ],
    autoRotate: true,
    burgerSizePx: 220,
    petVisible: true,
    docked: false,
    coexistenceMode: false,
    menuOpen: false,
    clock12h: false,
    clockSeconds: false,
    enabledModules: new Set(),
    moduleData: {},
  };

  let isDragging = false;
  let snapHidden = false;
  let hovered = false;
  let unrollPhase: UnrollPhase = "idle";
  let unrollStartAt = 0;
  let pendingExpandTimer: number | null = null;
  let expandSafetyTimer: number | null = null;
  let retractAmount = 0; // 0 = normal ring, 1 = fully retracted into portal

  let orbitAngleDeg = 0;
  let conveyorVelDegPerSec = 0;
  let wheelVelocity = 0;
  let lastFrameAt = performance.now();
  let rafId: number | null = null;
  let clockTimerId: number | null = null;

  let unitEntries: UnitDomEntry[] = [];
  let lastStructureKey = "";
  let lastTunnelKey = "";

  let currentArcLen = 2 * Math.PI * 119;

  const trackBgPath = trackSvgEl.querySelector<SVGPathElement>(".orbit-track-bg");
  const trackLinePath = trackSvgEl.querySelector<SVGPathElement>(".orbit-track-line");

  function isActive(): boolean {
    return (
      state.mode === "orbit" &&
      state.petVisible &&
      !(state.docked && !state.coexistenceMode) &&
      !state.menuOpen &&
      !document.hidden
    );
  }

  function getGeometry() {
    const burger = clamp(state.burgerSizePx || 220, 140, 320);
    const radius = clamp(burger * 0.44 + 22, 96, 158);
    const tunnelOffsetY = radius * 0.87;
    const w = layerEl.clientWidth || Math.round((radius + 28) * 2);
    const h = layerEl.clientHeight || Math.round((radius + 28) * 2);
    return { cx: w * 0.5, cy: h * 0.5, radius, tunnelOffsetY, w, h };
  }

  function buildTunnelAndUnits(): { tunnel: TunnelItem[]; units: OrbitUnitSpec[] } {
    const tunnelOrder = state.tunnelModules.length > 0 ? state.tunnelModules : [];

    const sys = state.enabledModules.has("sysinfo")
      ? (state.moduleData["sysinfo"] as SysinfoPayload | undefined)
      : undefined;
    const bat = state.enabledModules.has("wireless-battery")
      ? (state.moduleData["wireless-battery"] as WirelessBatteryPayload | undefined)
      : undefined;
    const weather = state.enabledModules.has("weather")
      ? (state.moduleData["weather"] as WeatherPayload | undefined)
      : undefined;
    const pomo = state.enabledModules.has("pomodoro-focus")
      ? (state.moduleData["pomodoro-focus"] as PomodoroFocusPayload | undefined)
      : undefined;
    const health = state.enabledModules.has("health-reminder")
      ? (state.moduleData["health-reminder"] as HealthReminderPayload | undefined)
      : undefined;
    const clip = state.enabledModules.has("clipboard-shelf")
      ? (state.moduleData["clipboard-shelf"] as ClipboardShelfPayload | undefined)
      : undefined;
    const aiQuota = state.enabledModules.has("ai-quota")
      ? (state.moduleData["ai-quota"] as AiQuotaPayload | undefined)
      : undefined;
    const media = state.enabledModules.has("media-smtc")
      ? (state.moduleData["media-smtc"] as MediaSmtcPayload | undefined)
      : undefined;

    const getAiSummary = (): { text: string; progress: number | null; alert: boolean; title: string } | null => {
      if (!aiQuota?.accounts?.length) return null;
      const list = aiQuota.accounts.filter((a) => a.enabled);
      const acc = list.find((a) => a.id === aiQuota.selected_id) ?? list[0] ?? aiQuota.accounts[0];
      if (!acc) return null;
      const snap = acc.snapshot;
      if (!snap) {
        return { text: "--", progress: null, alert: acc.status === "needs_auth", title: `${acc.alias} 额度` };
      }
      if (snap.wallet?.balances?.length) {
        const b = snap.wallet.balances[0];
        return { text: `${b.total.toFixed(0)}`, progress: null, alert: !snap.wallet.available, title: `${acc.alias}: ${b.total.toFixed(2)} ${b.currency}` };
      }
      if (snap.credits) {
        return { text: `${Math.round(snap.credits.remaining)}`, progress: null, alert: false, title: `${acc.alias}: ${snap.credits.remaining.toFixed(0)} Credits` };
      }
      if (snap.windows?.length) {
        const minW = [...snap.windows].sort((a, b) => a.remaining - b.remaining)[0];
        return {
          text: `${Math.round(minW.remaining)}%`,
          progress: clamp(minW.remaining / 100, 0, 1),
          alert: minW.remaining <= 15,
          title: `${acc.alias} · ${minW.label} ${Math.round(minW.remaining)}%`,
        };
      }
      if (snap.relay?.amounts?.length) {
        const a = snap.relay.amounts[0];
        const txt = a.unlimited ? "∞" : a.remaining !== undefined && a.remaining !== null ? `${a.remaining.toFixed(1)}` : "--";
        return { text: txt, progress: null, alert: false, title: `${acc.alias}: ${txt} ${a.unit}` };
      }
      return { text: "--", progress: null, alert: false, title: acc.alias };
    };

    const makeTunnelCandidate = (id: string): TunnelItem | null => {
      switch (id) {
        case "clock": {
          // Top 1/3 orbit tunnel always omits seconds so clock + 2 modules fit comfortably
          const text = formatClock(state.clock12h, false);
          return {
            id: "clock",
            moduleId: null,
            iconName: null,
            text,
            marquee: false,
            alert: false,
            estWidth: 36,
          };
        }
        case "pomodoro-focus": {
          if (!pomo) return null;
          if (pomo.active_reminder) {
            return {
              id: "pomodoro-focus",
              moduleId: "pomodoro-focus",
              iconName: "timer",
              text: pomo.active_reminder.slice(0, 8),
              marquee: pomo.active_reminder.length > 7,
              alert: true,
              estWidth: 68,
            };
          }
          if (!pomo.running && pomo.phase === "idle") return null;
          return {
            id: "pomodoro-focus",
            moduleId: "pomodoro-focus",
            iconName: "timer",
            text: formatMmSs(pomo.remaining_secs),
            marquee: false,
            alert: false,
            estWidth: 54,
          };
        }
        case "sysinfo": {
          if (!sys) return null;
          const cpu = Math.round(sys.cpu_percent);
          return {
            id: "sysinfo",
            moduleId: "sysinfo",
            iconName: "cpu",
            text: `${cpu}%`,
            marquee: false,
            alert: cpu >= 88,
            estWidth: 44,
          };
        }
        case "weather": {
          if (!weather) return null;
          return {
            id: "weather",
            moduleId: "weather",
            iconName: weatherIconName(weather.weather_code, weather.is_day),
            text: `${Math.round(weather.temp_c)}°`,
            marquee: false,
            alert: false,
            estWidth: 42,
          };
        }
        case "wireless-battery": {
          const dev = bat?.devices?.find((d) => d.connected) ?? bat?.devices?.[0];
          if (!dev) return null;
          return {
            id: "wireless-battery",
            moduleId: "wireless-battery",
            iconName: dev.charging ? "bolt" : "battery",
            text: `${dev.percent}%`,
            marquee: false,
            alert: !dev.charging && dev.percent <= 15,
            estWidth: 44,
          };
        }
        case "health-water": {
          if (!health || health.water_remind_enabled === false) return null;
          if (health.water_pending) {
            return {
              id: "health-water",
              moduleId: "health-water",
              iconName: "droplet",
              text: "喝水",
              marquee: false,
              alert: true,
              estWidth: 46,
            };
          }
          return {
            id: "health-water",
            moduleId: "health-water",
            iconName: "droplet",
            text: `${health.water_ml_today}ml`,
            marquee: false,
            alert: false,
            estWidth: 52,
          };
        }
        case "health-sedentary": {
          if (!health || health.sedentary_remind_enabled === false) return null;
          if (health.sedentary_pending) {
            return {
              id: "health-sedentary",
              moduleId: "health-sedentary",
              iconName: "chair",
              text: "起身",
              marquee: false,
              alert: true,
              estWidth: 46,
            };
          }
          const elapsedMins = Math.max(0, Math.floor((health.sedentary_elapsed_secs || 0) / 60));
          return {
            id: "health-sedentary",
            moduleId: "health-sedentary",
            iconName: "chair",
            text: `${elapsedMins}m`,
            marquee: false,
            alert: false,
            estWidth: 44,
          };
        }
        case "clipboard-shelf": {
          if (!clip) return null;
          return {
            id: "clipboard-shelf",
            moduleId: "clipboard-shelf",
            iconName: "clipboard",
            text: `${clip.clips.length + clip.shelf.length}`,
            marquee: false,
            alert: false,
            estWidth: 34,
          };
        }
        case "ai-quota": {
          const sum = getAiSummary();
          if (!sum) return null;
          return {
            id: "ai-quota",
            moduleId: "ai-quota",
            iconName: "spark",
            text: sum.text,
            marquee: false,
            alert: sum.alert,
            estWidth: 44,
          };
        }
        case "media-smtc": {
          if (!media || !media.has_session || !media.title) return null;
          const shortTitle =
            media.title.length > 12 ? `${media.title.slice(0, 12)}…` : media.title;
          return {
            id: "media-smtc",
            moduleId: "media-smtc",
            iconName: media.playback_status === "playing" ? "music" : "lyrics",
            text: shortTitle,
            marquee: media.playback_status === "playing" && media.title.length > 10,
            alert: false,
            estWidth: Math.min(92, 26 + shortTitle.length * 7),
          };
        }
        default:
          return null;
      }
    };

    const makeCompactUnit = (id: string): OrbitUnitSpec | null => {
      switch (id) {
        case "sysinfo": {
          if (!state.enabledModules.has("sysinfo")) return null;
          const cpu = sys ? Math.round(sys.cpu_percent) : 0;
          return {
            id: "sysinfo",
            moduleId: "sysinfo",
            iconName: "cpu",
            value: sys ? `${cpu}%` : "--",
            progress: sys ? clamp(cpu / 100, 0, 1) : null,
            alert: cpu >= 88,
            title: sys ? `CPU ${cpu}% · MEM ${Math.round(sys.memory_percent)}%` : "系统性能",
          };
        }
        case "wireless-battery": {
          if (!state.enabledModules.has("wireless-battery")) return null;
          const dev = bat?.devices?.find((d) => d.connected) ?? bat?.devices?.[0];
          const pct = dev ? dev.percent : null;
          const alert = Boolean(dev && dev.connected && !dev.charging && dev.percent <= 15);
          return {
            id: "wireless-battery",
            moduleId: "wireless-battery",
            iconName: dev?.charging ? "bolt" : "battery",
            value: pct !== null ? `${pct}%` : "--",
            progress: pct !== null ? clamp(pct / 100, 0, 1) : null,
            alert,
            title: dev ? `${dev.name}: ${dev.percent}%` : "设备电量",
          };
        }
        case "weather": {
          if (!state.enabledModules.has("weather")) return null;
          return {
            id: "weather",
            moduleId: "weather",
            iconName: weather ? weatherIconName(weather.weather_code, weather.is_day) : "cloud",
            value: weather ? `${Math.round(weather.temp_c)}°` : "--°",
            progress: null,
            alert: false,
            title: weather ? `${weather.city} ${Math.round(weather.temp_c)}°C ${weather.condition}` : "天气",
          };
        }
        case "pomodoro-focus": {
          if (!state.enabledModules.has("pomodoro-focus")) return null;
          const running = Boolean(pomo?.running);
          const pct =
            pomo && pomo.total_secs > 0 ? clamp(1 - pomo.remaining_secs / pomo.total_secs, 0, 1) : null;
          return {
            id: "pomodoro-focus",
            moduleId: "pomodoro-focus",
            iconName: "timer",
            value: pomo
              ? running || pomo.phase !== "idle"
                ? formatMmSs(pomo.remaining_secs)
                : `${pomo.focus_minutes}m`
              : "25m",
            progress: running ? pct : null,
            alert: Boolean(pomo?.active_reminder),
            title: pomo?.active_reminder || "番茄专注",
          };
        }
        case "health-water": {
          if (!state.enabledModules.has("health-reminder")) return null;
          if (health && health.water_remind_enabled === false) return null;
          const waterPending = Boolean(health?.water_pending);
          const pct =
            health && health.water_goal_ml > 0
              ? clamp(health.water_ml_today / health.water_goal_ml, 0, 1)
              : null;
          return {
            id: "health-water",
            moduleId: "health-water",
            iconName: "droplet",
            value: waterPending
              ? "喝水"
              : health
                ? `${Math.round((health.water_ml_today / Math.max(1, health.water_goal_ml)) * 100)}%`
                : "喝水",
            progress: pct,
            alert: waterPending,
            title: waterPending
              ? "提醒：该喝水了"
              : health
                ? `今日饮水 ${health.water_ml_today} / ${health.water_goal_ml} ml`
                : "喝水提醒",
          };
        }
        case "health-sedentary": {
          if (!state.enabledModules.has("health-reminder")) return null;
          if (health && health.sedentary_remind_enabled === false) return null;
          const standPending = Boolean(health?.sedentary_pending);
          const elapsedSecs = health?.sedentary_elapsed_secs ?? 0;
          const intervalSecs = Math.max(60, (health?.sedentary_interval_minutes ?? 60) * 60);
          const pct = health ? clamp(elapsedSecs / intervalSecs, 0, 1) : null;
          const elapsedMins = Math.max(0, Math.floor(elapsedSecs / 60));
          return {
            id: "health-sedentary",
            moduleId: "health-sedentary",
            iconName: "chair",
            value: standPending ? "起身" : `${elapsedMins}m`,
            progress: pct,
            alert: standPending,
            title: standPending
              ? "提醒：起来活动一下"
              : `已静坐 ${elapsedMins} 分钟 · 今日起身 ${health?.stand_up_count_today ?? 0} 次`,
          };
        }
        case "clipboard-shelf": {
          if (!state.enabledModules.has("clipboard-shelf")) return null;
          const cnt = clip ? clip.clips.length + clip.shelf.length : 0;
          return {
            id: "clipboard-shelf",
            moduleId: "clipboard-shelf",
            iconName: "clipboard",
            value: `${cnt}`,
            progress: null,
            alert: false,
            title: "剪贴板与文件暂存架",
          };
        }
        case "ai-quota": {
          if (!state.enabledModules.has("ai-quota")) return null;
          const sum = getAiSummary();
          return {
            id: "ai-quota",
            moduleId: "ai-quota",
            iconName: "spark",
            value: sum ? sum.text : "--",
            progress: sum ? sum.progress : null,
            alert: sum ? sum.alert : false,
            title: sum ? sum.title : "AI 额度监控",
          };
        }
        case "media-smtc": {
          if (!state.enabledModules.has("media-smtc")) return null;
          const playing = Boolean(media?.has_session && media.playback_status === "playing");
          const progress =
            media && media.duration_secs > 1
              ? clamp(media.position_secs / media.duration_secs, 0, 1)
              : null;
          const label = media?.has_session && media.title
            ? (playing ? "▶" : "⏸")
            : "词";
          return {
            id: "media-smtc",
            moduleId: "media-smtc",
            iconName: playing ? "music" : "lyrics",
            value: label,
            progress,
            alert: false,
            title: media?.has_session && media.title
              ? `${media.title}${media.artist ? ` — ${media.artist}` : ""}`
              : "媒体与歌词",
          };
        }
        default:
          return null;
      }
    };

    const tunnel: TunnelItem[] = [];
    const overflowDegradedIds: string[] = [];
    let usedWidth = 0;

    for (const id of tunnelOrder.slice(0, MAX_TUNNEL_ITEMS)) {
      if (tunnel.length >= MAX_TUNNEL_ITEMS) {
        if (id !== "clock") overflowDegradedIds.push(id);
        continue;
      }
      const cand = makeTunnelCandidate(id);
      if (!cand) continue;
      const gap = tunnel.length > 0 ? 6 : 0;
      if (tunnel.length === 0 || usedWidth + gap + cand.estWidth <= TUNNEL_WIDTH_BUDGET) {
        tunnel.push(cand);
        usedWidth += gap + cand.estWidth;
      } else if (id !== "clock") {
        // Capacity exceeded in top 1/3 portal -> auto-degrade to circular Compact Unit!
        overflowDegradedIds.push(id);
      }
    }

    // Fallback: if no tunnel items active (e.g. user cleared all tunnel modules), keep clock chip
    if (tunnel.length === 0) {
      const fallbackClock = makeTunnelCandidate("clock");
      if (fallbackClock) tunnel.push(fallbackClock);
    }

    const configuredRingIds = state.ringModules;
    const unitOrder: string[] = [];
    for (const id of configuredRingIds) {
      const inTunnel = tunnel.some((t) => t.id === id);
      if (!inTunnel && !unitOrder.includes(id)) {
        unitOrder.push(id);
      }
    }
    for (const id of overflowDegradedIds) {
      if (!unitOrder.includes(id)) unitOrder.push(id);
    }

    const units: OrbitUnitSpec[] = [];
    for (const id of unitOrder) {
      const spec = makeCompactUnit(id);
      if (spec) units.push(spec);
    }

    return { tunnel, units };
  }

  function renderTunnelDom(items: TunnelItem[]) {
    const key = items
      .map((t) => `${t.id}:${t.iconName ?? ""}:${t.text}:${t.marquee ? 1 : 0}:${t.alert ? 1 : 0}`)
      .join("|");
    if (key === lastTunnelKey) return;
    lastTunnelKey = key;

    const hasAlert = items.some((t) => t.alert);
    tunnelEl.classList.toggle("is-alert", hasAlert);

    const innerHtml = items
      .map((item) => {
        const icHtml = item.iconName
          ? `<span class="orbit-tunnel-icon">${icon(item.iconName, 11)}</span>`
          : "";
        if (item.marquee) {
          return `<span class="orbit-tunnel-chip is-marquee${item.alert ? " is-alert" : ""}">
            ${icHtml}<span class="orbit-marquee-wrap"><span class="orbit-marquee-track"><span>${escapeHtml(item.text)}</span><span aria-hidden="true">${escapeHtml(item.text)}</span></span></span>
          </span>`;
        }
        return `<span class="orbit-tunnel-chip${item.alert ? " is-alert" : ""}">${icHtml}<span>${escapeHtml(item.text)}</span></span>`;
      })
      .join(`<span class="orbit-tunnel-sep">·</span>`);

    tunnelEl.innerHTML = `
      <span class="orbit-portal-mouth is-left" aria-hidden="true"></span>
      <span class="orbit-tunnel-viewport">${innerHtml}</span>
      <span class="orbit-portal-mouth is-right" aria-hidden="true"></span>
    `;
  }

  function syncUnitsDom(units: OrbitUnitSpec[]) {
    const structKey = units.map((u) => u.id).join(",");
    if (structKey !== lastStructureKey) {
      lastStructureKey = structKey;
      unitsEl.replaceChildren();
      unitEntries = units.map((spec) => {
        const el = document.createElement("button");
        el.type = "button";
        el.className = "orbit-unit";
        el.title = spec.title;
        el.dataset.moduleId = spec.moduleId;
        el.innerHTML = `
          <svg class="orbit-unit-ring" viewBox="0 0 38 38" aria-hidden="true">
            <circle class="orbit-unit-ring-track" cx="19" cy="19" r="17"></circle>
            <circle class="orbit-unit-ring-fill" cx="19" cy="19" r="17"></circle>
          </svg>
          <span class="orbit-unit-icon">${icon(spec.iconName, 13)}</span>
          <span class="orbit-unit-val">${escapeHtml(spec.value)}</span>
        `;
        el.addEventListener("pointerdown", (e) => e.stopPropagation());
        el.addEventListener("click", (e) => {
          e.stopPropagation();
          onUserActive?.();
          const cur = unitEntries.find((u) => u.el === el)?.spec ?? spec;
          if (cur.alert && dismissHealthReminder(cur.moduleId)) return;
          triggerExpand(cur.moduleId);
        });
        unitsEl.appendChild(el);
        return {
          spec,
          el,
          ringCircle: el.querySelector<SVGCircleElement>(".orbit-unit-ring-fill"),
          valueEl: el.querySelector<HTMLElement>(".orbit-unit-val")!,
          iconEl: el.querySelector<HTMLElement>(".orbit-unit-icon")!,
        };
      });
    }

    for (let i = 0; i < unitEntries.length; i++) {
      const entry = unitEntries[i];
      const next = units[i];
      if (!next) continue;
      if (entry.spec.iconName !== next.iconName) {
        entry.iconEl.innerHTML = icon(next.iconName, 13);
      }
      if (entry.spec.value !== next.value) {
        entry.valueEl.textContent = next.value;
      }
      if (entry.spec.title !== next.title) {
        entry.el.title = next.title;
      }
      entry.el.classList.toggle("is-alert", next.alert);
      if (entry.ringCircle) {
        if (next.progress === null) {
          entry.ringCircle.style.opacity = "0";
        } else {
          entry.ringCircle.style.opacity = "1";
          const offset = UNIT_RING_CIRCUMFERENCE * (1 - clamp(next.progress, 0, 1));
          entry.ringCircle.style.strokeDasharray = `${UNIT_RING_CIRCUMFERENCE.toFixed(2)}`;
          entry.ringCircle.style.strokeDashoffset = `${offset.toFixed(2)}`;
        }
      }
      entry.spec = next;
    }
  }

  /**
   * Pending water / sedentary reminders are dismissed by clicking their ring unit
   * instead of opening the island. Returns true when the click was consumed.
   */
  function dismissHealthReminder(moduleId: string): boolean {
    if (moduleId !== "health-water" && moduleId !== "health-sedentary") return false;
    const health = state.moduleData["health-reminder"] as HealthReminderPayload | undefined;
    if (!health) return false;
    const isWater = moduleId === "health-water";
    if (isWater ? !health.water_pending : !health.sedentary_pending) return false;
    void invoke("health_action", { action: isWater ? "confirm_water" : "confirm_sedentary" });
    // Optimistic local clear so a quick second click resumes normal expand behavior.
    const patched: HealthReminderPayload = isWater
      ? { ...health, water_pending: false }
      : { ...health, sedentary_pending: false, sedentary_elapsed_secs: 0 };
    state.moduleData = { ...state.moduleData, "health-reminder": patched };
    refreshData();
    return true;
  }

  function refreshData() {
    if (state.mode !== "orbit") return;
    const { tunnel, units } = buildTunnelAndUnits();
    renderTunnelDom(tunnel);
    syncUnitsDom(units);
    updateLayoutStatic();
  }

  function updateLayoutStatic() {
    const { cx, cy, radius, tunnelOffsetY, w, h } = getGeometry();
    trackSvgEl.setAttribute("viewBox", `0 0 ${w} ${h}`);

    tunnelEl.style.left = `${cx}px`;
    tunnelEl.style.top = `${cy - tunnelOffsetY}px`;

    const halfTunnelW = clamp((tunnelEl.offsetWidth || 104) * 0.5 - 4, 26, radius * 0.68);
    const halfGapRad = Math.asin(clamp(halfTunnelW / radius, 0.18, 0.74));
    const startRad = -Math.PI * 0.5 + halfGapRad;
    const endRad = Math.PI * 1.5 - halfGapRad;
    const x1 = cx + radius * Math.cos(startRad);
    const y1 = cy + radius * Math.sin(startRad);
    const x2 = cx + radius * Math.cos(endRad);
    const y2 = cy + radius * Math.sin(endRad);
    const arcD = `M ${x1.toFixed(2)} ${y1.toFixed(2)} A ${radius.toFixed(2)} ${radius.toFixed(2)} 0 1 1 ${x2.toFixed(2)} ${y2.toFixed(2)}`;
    currentArcLen = radius * (2 * Math.PI - 2 * halfGapRad);

    if (trackBgPath) {
      trackBgPath.setAttribute("d", arcD);
    }
    if (trackLinePath) {
      trackLinePath.setAttribute("d", arcD);
      trackLinePath.style.strokeDasharray = `${currentArcLen.toFixed(2)}`;
      trackLinePath.style.strokeDashoffset = `${(currentArcLen * retractAmount).toFixed(2)}`;
    }
  }

  function clearExpandTimers() {
    if (pendingExpandTimer !== null) {
      window.clearTimeout(pendingExpandTimer);
      pendingExpandTimer = null;
    }
    if (expandSafetyTimer !== null) {
      window.clearTimeout(expandSafetyTimer);
      expandSafetyTimer = null;
    }
  }

  function triggerExpand(moduleId: string | null) {
    if (!isActive() || isDragging || snapHidden) return;
    if (unrollPhase !== "idle") return;

    clearExpandTimers();
    unrollPhase = "retracting";
    unrollStartAt = performance.now();
    layerEl.classList.add("is-retracting");
    layerEl.classList.remove("is-lifting", "is-expanded");
    ensureLoop();

    // Stage 2 (90ms): lift & flatten tunnel to align with compute_pet_anchored_geometry()
    pendingExpandTimer = window.setTimeout(() => {
      pendingExpandTimer = null;
      if (unrollPhase !== "retracting") return;
      layerEl.classList.add("is-lifting");
      pendingExpandTimer = window.setTimeout(() => {
        pendingExpandTimer = null;
        if (unrollPhase !== "retracting") return;
        unrollPhase = "expanded";
        layerEl.classList.add("is-expanded");
        void invoke("open_orbit_island", { moduleId });
        // Safety fallback in case island fails to open
        expandSafetyTimer = window.setTimeout(() => {
          expandSafetyTimer = null;
          if (unrollPhase === "expanded" && !state.docked) {
            // Keep expanded while island_anchored_to_pet is active; backend sends dock_state_changed on collapse.
          }
        }, 4000);
      }, 70);
    }, 90);
  }

  function startReverseUnroll() {
    clearExpandTimers();
    if (unrollPhase === "idle") return;
    unrollPhase = "unfurling";
    unrollStartAt = performance.now();
    retractAmount = 1;
    layerEl.classList.remove("is-expanded");
    layerEl.classList.add("is-retracting", "is-lifting");

    // Step 1 (80ms): lower tunnel back onto 12:00 portal
    window.setTimeout(() => {
      if (unrollPhase !== "unfurling") return;
      layerEl.classList.remove("is-lifting");
    }, 20);

    ensureLoop();
  }

  function tick(now: number) {
    const dt = clamp((now - lastFrameAt) / 1000, 0.001, 0.06);
    lastFrameAt = now;

    if (!isActive()) {
      rafId = null;
      return;
    }

    const count = unitEntries.length;
    const conveyorMode = state.autoRotate && count > 0;

    if (unrollPhase === "retracting") {
      retractAmount = clamp((now - unrollStartAt) / 90, 0, 1);
    } else if (unrollPhase === "unfurling") {
      const elapsed = now - unrollStartAt - 60;
      if (elapsed <= 0) {
        retractAmount = 1;
      } else {
        retractAmount = clamp(1 - elapsed / 170, 0, 1);
        if (retractAmount <= 0.001) {
          retractAmount = 0;
          unrollPhase = "idle";
          layerEl.classList.remove("is-retracting", "is-lifting", "is-expanded");
        }
      }
    } else if (unrollPhase === "expanded") {
      retractAmount = 1;
    } else {
      retractAmount = 0;
      const targetConveyorVel = conveyorMode && !hovered && !isDragging ? 14 : 0;
      conveyorVelDegPerSec += (targetConveyorVel - conveyorVelDegPerSec) * clamp(dt * 8, 0, 1);
      orbitAngleDeg = normalizeDeg(orbitAngleDeg + (conveyorVelDegPerSec + wheelVelocity) * dt);
      wheelVelocity *= Math.exp(-dt * 6.5);
      if (Math.abs(wheelVelocity) < 0.05) wheelVelocity = 0;
    }

    const { cx, cy, radius } = getGeometry();
    if (trackLinePath) {
      trackLinePath.style.strokeDashoffset = `${(currentArcLen * retractAmount).toFixed(2)}`;
    }

    const swayDeg = 0;

    for (let i = 0; i < count; i++) {
      const entry = unitEntries[i];
      let baseDeg: number;
      if (conveyorMode) {
        baseDeg = normalizeDeg(orbitAngleDeg + (i * 360) / count);
      } else {
        const span = Math.min(44, 210 / (count + 1));
        const offsetFromMid = (i - (count - 1) * 0.5) * span;
        baseDeg = normalizeDeg(90 + offsetFromMid + swayDeg + wheelVelocity * 0.25);
      }

      // During retract/unfurl, pull units toward nearest tunnel mouth (320° / 220°)
      let deg = baseDeg;
      let unrollFade = 1;
      let unrollScale = 1;
      if (retractAmount > 0) {
        const distToRightMouth = Math.abs(((deg - 320 + 540) % 360) - 180);
        const distToLeftMouth = Math.abs(((deg - 220 + 540) % 360) - 180);
        const targetMouth = distToRightMouth <= distToLeftMouth ? 320 : 220;
        const signedDelta = ((targetMouth - deg + 540) % 360) - 180;
        deg = normalizeDeg(deg + signedDelta * retractAmount);
        unrollFade = 1 - retractAmount;
        unrollScale = 1 - 0.35 * retractAmount;
      }

      // Portal mouth fade & scale at left (210°..230°) and right (310°..330°)
      let portalOpacity = 1;
      let portalScale = 1;
      if (deg > 230 && deg < 310) {
        portalOpacity = 0;
        portalScale = 0.85;
      } else if (deg >= 210 && deg <= 230) {
        const t = (deg - 210) / 20;
        portalOpacity = 1 - t;
        portalScale = 1 - 0.15 * t;
      } else if (deg >= 310 && deg <= 330) {
        const t = (330 - deg) / 20;
        portalOpacity = 1 - t;
        portalScale = 1 - 0.15 * t;
      }

      const rad = (deg * Math.PI) / 180;
      const x = cx + radius * Math.cos(rad) - UNIT_SIZE * 0.5;
      const y = cy + radius * Math.sin(rad) - UNIT_SIZE * 0.5;
      const finalOpacity = portalOpacity * unrollFade;
      const finalScale = portalScale * unrollScale;

      entry.el.style.transform = `translate3d(${x.toFixed(2)}px, ${y.toFixed(2)}px, 0) scale(${finalScale.toFixed(3)})`;
      entry.el.style.opacity = finalOpacity.toFixed(3);
      entry.el.style.pointerEvents = finalOpacity > 0.25 && unrollPhase === "idle" ? "auto" : "none";
    }

    rafId = window.requestAnimationFrame(tick);
  }

  function ensureLoop() {
    if (rafId === null && isActive()) {
      lastFrameAt = performance.now();
      rafId = window.requestAnimationFrame(tick);
    }
  }

  function syncVisibility() {
    const active = isActive();
    layerEl.hidden = state.mode !== "orbit" || state.menuOpen;
    layerEl.classList.toggle("is-active", active);
    layerEl.classList.toggle("is-dragging", isDragging);
    layerEl.classList.toggle("is-snap-hidden", snapHidden);

    if (active) {
      refreshData();
      ensureLoop();
      if (clockTimerId === null) {
        clockTimerId = window.setInterval(() => {
          if (isActive()) refreshData();
        }, 1000);
      }
    } else {
      if (rafId !== null) {
        window.cancelAnimationFrame(rafId);
        rafId = null;
      }
      if (clockTimerId !== null) {
        window.clearInterval(clockTimerId);
        clockTimerId = null;
      }
    }
  }

  // Event listeners
  tunnelEl.addEventListener("pointerdown", (e) => {
    e.stopPropagation();
  });
  tunnelEl.addEventListener("click", (e) => {
    e.stopPropagation();
    onUserActive?.();
    triggerExpand(null);
  });

  layerEl.addEventListener("pointerenter", () => {
    hovered = true;
  });
  layerEl.addEventListener("pointerleave", () => {
    hovered = false;
  });
  layerEl.addEventListener(
    "wheel",
    (e) => {
      if (!isActive() || unrollPhase !== "idle") return;
      e.preventDefault();
      onUserActive?.();
      wheelVelocity = clamp(wheelVelocity + (e.deltaY > 0 ? 110 : -110), -260, 260);
      ensureLoop();
    },
    { passive: false }
  );

  return {
    updateState(patch: Partial<OrbitRingStateInput>) {
      state = { ...state, ...patch };
      syncVisibility();
    },
    setDragging(dragging: boolean) {
      isDragging = dragging;
      if (dragging && unrollPhase === "retracting") {
        clearExpandTimers();
        unrollPhase = "idle";
        retractAmount = 0;
        layerEl.classList.remove("is-retracting", "is-lifting", "is-expanded");
      }
      layerEl.classList.toggle("is-dragging", isDragging);
    },
    setForm(form: PetForm) {
      snapHidden = form === "dot";
      layerEl.classList.toggle("is-snap-hidden", snapHidden);
    },
    onDockStateChanged(ev: { docked: boolean; open: boolean; pet_anchored?: boolean }) {
      state.docked = ev.docked;
      if (ev.docked) {
        clearExpandTimers();
        unrollPhase = "idle";
        retractAmount = 0;
        layerEl.classList.remove("is-retracting", "is-lifting", "is-expanded");
      } else if (!ev.open && !ev.pet_anchored && (unrollPhase === "expanded" || unrollPhase === "retracting")) {
        startReverseUnroll();
      }
      syncVisibility();
    },
    refreshData,
    resize() {
      updateLayoutStatic();
    },
  };
}

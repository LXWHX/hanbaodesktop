import { Channel, invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import {
  createPetRenderer,
  ensureExtraPalettesRegistered,
  type PetRenderer,
} from "@hanbao-pro/pet-renderer";
import { playGentleChime } from "../shared/chime";
import { icon } from "../shared/icons";
import {
  applyBurgerTheme,
  applyCachedBurgerTheme,
  resolveEffectivePalette,
  subscribeUiTheme,
} from "../shared/theme";
import { createOrbitRingController } from "./orbit-ring";
import { createLiveBehaviorFxController } from "./live-behavior-fx";

ensureExtraPalettesRegistered();
applyCachedBurgerTheme();
import type {
  AiAgentHudPayload,
  AppCapabilities,
  AppEvent,
  AppSnapshot,
  ChestOpenResult,
  HealthReminderPayload,
  PaletteId,
  PetConfig,
  PetForm,
  PetGameSnapshot,
  PetGameToast,
  PetIslandMode,
  PomodoroFocusPayload,
  WirelessBatteryPayload,
} from "../shared/types";

let targetIdleFps = 30;
let lastActivityMs = performance.now();
let isDragging = false;
let nativeDragActive = false;
let shakePrevSignX = 0;
let shakePrevSignY = 0;
let shakeFlipTimes: number[] = [];
let lastShakeTriggerAt = 0;
let shookDuringDrag = false;
let shakeFinishTimer: number | null = null;
let shakeHappyUntil = 0;
let currentMood = "idle";
let notifyBadgeActive = false;
let prevHasModuleNotif = false;
let currentForm: PetForm = "full";
let petVisible = true;
let docked = false;
let coexistenceMode = false;
const DEFAULT_ORBIT_RING_MODULES = [
  "sysinfo",
  "wireless-battery",
  "weather",
  "health-water",
  "health-sedentary",
  "pomodoro-focus",
  "clipboard-shelf",
  "ai-quota",
  "media-smtc",
];
let petIslandMode: PetIslandMode = "orbit";
let orbitTunnelModules: string[] = ["clock", "pomodoro-focus"];
let orbitRingModules: string[] = [...DEFAULT_ORBIT_RING_MODULES];
let orbitAutoRotate = true;
let burgerSizePx = 220;
let ambientBubbleEnabled = true;

function resolvePetIslandMode(pet: PetConfig): PetIslandMode {
  if (pet.pet_island_mode) return pet.pet_island_mode;
  return pet.hover_island_enabled === false ? "off" : "orbit";
}

const AMBIENT_FX_BLOCKED_MOODS = new Set([
  "sleeping",
  "powering-down",
  "alerting",
  "scared",
  "angry",
  "sad",
  "dragging",
  "spawning",
  "drowsy",
]);
let menuOpen = false;
let moduleData: Record<string, unknown> = {};
let enabledModules = new Set<string>();
const AGENT_TERMINAL_REMINDER_MS = 90_000;
const acknowledgedAgentAlerts = new Map<string, number>();
let agentReminderExpiryTimer: number | null = null;
let prevPetWaterPending = false;
let prevPetSedentaryPending = false;
let petHealthStateSeeded = false;
let petNotificationDurationMs = 8_000;

function isPetSuppressedByDock(): boolean {
  return docked && !coexistenceMode;
}

// Throttle rAF when idle > 30s to save CPU/battery.
// Uses virtual handles + a single batched flush so cancelAnimationFrame works
// reliably and concurrent loops (character motion + orbit ring) never starve each other.
const nativeRaf = window.requestAnimationFrame.bind(window);
const nativeCancelRaf = window.cancelAnimationFrame.bind(window);
let nextVirtualRafId = 1;
const pendingRafCallbacks = new Map<number, FrameRequestCallback>();
let scheduledNativeRafId: number | null = null;
let scheduledIdleTimerId: number | null = null;
let lastBatchDispatchedAt = 0;

function isIdleThrottleWindow(nowMs: number): boolean {
  return (
    !isDragging &&
    !isPetSuppressedByDock() &&
    currentMood === "idle" &&
    currentForm === "full" &&
    targetIdleFps < 60 &&
    nowMs - lastActivityMs > 30_000
  );
}

function flushRafBatch(ts: number): void {
  scheduledNativeRafId = null;
  if (pendingRafCallbacks.size === 0) return;
  lastBatchDispatchedAt = ts;
  const batch = Array.from(pendingRafCallbacks.entries());
  pendingRafCallbacks.clear();
  for (const [, cb] of batch) {
    cb(ts);
  }
}

function scheduleNativeFlush(): void {
  if (scheduledNativeRafId !== null) return;
  scheduledNativeRafId = nativeRaf(flushRafBatch);
}

function scheduleNextRafFlush(): void {
  if (pendingRafCallbacks.size === 0) return;
  if (scheduledNativeRafId !== null || scheduledIdleTimerId !== null) return;
  const nowMs = performance.now();
  if (isIdleThrottleWindow(nowMs)) {
    const minInterval = 1000 / Math.max(10, targetIdleFps);
    const remaining = minInterval - (nowMs - lastBatchDispatchedAt);
    if (remaining > 4) {
      scheduledIdleTimerId = window.setTimeout(() => {
        scheduledIdleTimerId = null;
        if (pendingRafCallbacks.size > 0) {
          scheduleNativeFlush();
        }
      }, Math.ceil(remaining));
      return;
    }
  }
  scheduleNativeFlush();
}

window.requestAnimationFrame = (cb: FrameRequestCallback): number => {
  const id = nextVirtualRafId++;
  pendingRafCallbacks.set(id, cb);
  scheduleNextRafFlush();
  return id;
};

window.cancelAnimationFrame = (id: number): void => {
  if (pendingRafCallbacks.delete(id)) {
    if (pendingRafCallbacks.size === 0) {
      if (scheduledNativeRafId !== null) {
        nativeCancelRaf(scheduledNativeRafId);
        scheduledNativeRafId = null;
      }
      if (scheduledIdleTimerId !== null) {
        window.clearTimeout(scheduledIdleTimerId);
        scheduledIdleTimerId = null;
      }
    }
    return;
  }
  nativeCancelRaf(id);
};

function markActive() {
  lastActivityMs = performance.now();
  if (scheduledIdleTimerId !== null) {
    window.clearTimeout(scheduledIdleTimerId);
    scheduledIdleTimerId = null;
    if (pendingRafCallbacks.size > 0) {
      scheduleNativeFlush();
    }
  }
}

function resetShakeState() {
  shakePrevSignX = 0;
  shakePrevSignY = 0;
  shakeFlipTimes = [];
  lastShakeTriggerAt = 0;
  shookDuringDrag = false;
  shakeHappyUntil = 0;
}

async function main() {
  subscribeUiTheme(() => {});

  const caps = await invoke<AppCapabilities>("get_app_capabilities").catch(() => ({
    has_pet_window: true,
    has_pro_pet: false,
    has_pet_game: false,
    has_wardrobe: false,
  }));

  const svg = document.getElementById("bot") as unknown as SVGSVGElement;
  const stage = document.getElementById("stage") as HTMLElement;
  const bubbleStackEl = document.getElementById("pet-bubble-stack") as HTMLElement;
  const gameBadgesEl = document.getElementById("pet-game-badges") as HTMLElement;
  const gameToastEl = document.getElementById("pet-game-toast") as HTMLElement;
  const liveFxEl = document.getElementById("pet-live-fx") as HTMLElement;
  const orbitLayerEl = document.getElementById("orbit-layer") as HTMLElement;
  const liveBehaviorFx = createLiveBehaviorFxController({
    layerEl: liveFxEl,
    stageEl: stage,
  });
  const orbitTrackSvgEl = document.getElementById("orbit-track-svg") as unknown as SVGSVGElement;
  const orbitUnitsEl = document.getElementById("orbit-units") as HTMLElement;
  const orbitTunnelEl = document.getElementById("orbit-tunnel") as HTMLButtonElement;

  const orbitRing = createOrbitRingController({
    layerEl: orbitLayerEl,
    trackSvgEl: orbitTrackSvgEl,
    unitsEl: orbitUnitsEl,
    tunnelEl: orbitTunnelEl,
    onUserActive: markActive,
  });

  window.addEventListener("resize", () => {
    orbitRing.resize();
  });

  function syncBurgerSizing() {
    stage.classList.toggle("is-orbit-mode", petIslandMode === "orbit");
    stage.style.setProperty(
      "--burger-size",
      petIslandMode === "orbit" ? `${burgerSizePx}px` : "100%"
    );
  }

  let bot: PetRenderer | null = null;
  let hoverShowTimer: number | null = null;
  let hoverHideTimer: number | null = null;
  let lastBubbleHtml = "";
  let lastGameBadgesHtml = "";
  let dismissedWaterUntil = 0;
  let dismissedStandUntil = 0;
  let dismissedPomoReminderText: string | null = null;
  let dismissedLowBatteryKey: string | null = null;
  let lastBubbleActionAt = 0;
  let lastBubbleActionKey = "";
  let lastGameBadgeActionAt = 0;
  let lastGameBadgeActionKey = "";

  function escapeHtml(raw: string): string {
    return raw
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function clearHoverTimers() {
    if (hoverShowTimer !== null) {
      window.clearTimeout(hoverShowTimer);
      hoverShowTimer = null;
    }
    if (hoverHideTimer !== null) {
      window.clearTimeout(hoverHideTimer);
      hoverHideTimer = null;
    }
  }

  function formatMmSs(secs: number): string {
    const s = Math.max(0, Math.floor(secs));
    const m = Math.floor(s / 60);
    const r = s % 60;
    return `${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}`;
  }

  function hasActiveModuleNotification(): boolean {
    const nowMs = Date.now();
    const health = enabledModules.has("health-reminder")
      ? (moduleData["health-reminder"] as HealthReminderPayload | undefined)
      : undefined;
    if (!health?.water_pending) dismissedWaterUntil = 0;
    if (!health?.sedentary_pending) dismissedStandUntil = 0;
    const nowWaterRaw = Boolean(health?.water_pending && health?.water_remind_enabled !== false);
    const nowStandRaw = Boolean(health?.sedentary_pending && health?.sedentary_remind_enabled !== false);
    if (petHealthStateSeeded && !docked && !coexistenceMode && health?.remind_sound_enabled) {
      if (!prevPetWaterPending && nowWaterRaw) playGentleChime("water");
      else if (!prevPetSedentaryPending && nowStandRaw) playGentleChime("sedentary");
    }
    prevPetWaterPending = nowWaterRaw;
    prevPetSedentaryPending = nowStandRaw;
    petHealthStateSeeded = true;
    const waterActive =
      Boolean(health?.water_pending) &&
      health?.water_remind_enabled !== false &&
      nowMs >= dismissedWaterUntil;
    const standActive =
      Boolean(health?.sedentary_pending) &&
      health?.sedentary_remind_enabled !== false &&
      nowMs >= dismissedStandUntil;
    if (Boolean(health?.active_reminder) || waterActive || standActive) {
      return true;
    }
    const pomo = enabledModules.has("pomodoro-focus")
      ? (moduleData["pomodoro-focus"] as PomodoroFocusPayload | undefined)
      : undefined;
    if (!pomo?.active_reminder) {
      dismissedPomoReminderText = null;
    } else if (pomo.active_reminder !== dismissedPomoReminderText) {
      return true;
    }
    const agentHud = enabledModules.has("ai-agent-hud")
      ? (moduleData["ai-agent-hud"] as AiAgentHudPayload | undefined)
      : undefined;
    if (
      agentHud &&
      (agentHud.pending_approvals.length > 0 ||
        agentHud.sessions.some((s) => s.phase === "waiting_approval"))
    ) {
      return true;
    }
    return false;
  }

  function syncModuleNotificationBadge() {
    const nowHas = hasActiveModuleNotification();
    if (!prevHasModuleNotif && nowHas) {
      notifyBadgeActive = true;
      bot?.setNotifyBadge?.(true);
    } else if (prevHasModuleNotif && !nowHas) {
      notifyBadgeActive = false;
      bot?.setNotifyBadge?.(false);
      bot?.stop?.("notifying");
    }
    prevHasModuleNotif = nowHas;
  }

  function agentShortTag(agent: string): string {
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

  function setBubbleStackHtml(nextHtml: string) {
    if (!nextHtml) {
      if (!bubbleStackEl.hidden || lastBubbleHtml !== "") {
        lastBubbleHtml = "";
        bubbleStackEl.hidden = true;
        bubbleStackEl.innerHTML = "";
      }
      return;
    }
    if (nextHtml !== lastBubbleHtml) {
      lastBubbleHtml = nextHtml;
      bubbleStackEl.innerHTML = nextHtml;
    }
    if (bubbleStackEl.hidden) {
      bubbleStackEl.hidden = false;
    }
  }

  function renderAmbientBubble() {
    if (!petVisible || isPetSuppressedByDock() || menuOpen) {
      setBubbleStackHtml("");
      return;
    }

    const agentHud = enabledModules.has("ai-agent-hud")
      ? (moduleData["ai-agent-hud"] as AiAgentHudPayload | undefined)
      : undefined;
    const isChoiceTool = (tool?: string | null) =>
      tool === "ask_question" ||
      tool === "askuserquestion" ||
      tool === "ask_user_question" ||
      tool === "request_user_input";

    if (!ambientBubbleEnabled || petIslandMode === "orbit") {
      setBubbleStackHtml("");
      return;
    }

    if (agentReminderExpiryTimer !== null) {
      window.clearTimeout(agentReminderExpiryTimer);
      agentReminderExpiryTimer = null;
    }

    const pills: string[] = [];
    const sessions = agentHud?.sessions ?? [];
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

    const shownWaiting = waitingSessions.slice(0, 1);
    shownWaiting.forEach((sess, idx) => {
      const suffix =
        idx === shownWaiting.length - 1 && waitingSessions.length > shownWaiting.length
          ? ` +${waitingSessions.length - shownWaiting.length}`
          : "";
      const kindLabel = isChoiceTool(sess.active_tool) ? "待选择" : "待确认";
      const tip = sess.active_tool_summary || sess.cwd || sess.title || sess.session_id;
      pills.push(
        `<button type="button" class="pet-bubble is-warn is-alert" data-bubble-action="agent_focus_session" data-session-id="${escapeHtml(sess.session_id)}" title="${escapeHtml(`点击打开对应窗口 · ${tip}`)}">${icon("alert", 11)}<span>${escapeHtml(`${agentShortTag(sess.agent)} · ${kindLabel}`)}${suffix}</span></button>`
      );
    });

    if (shownWaiting.length === 0 && (agentHud?.pending_approvals?.length ?? 0) > 0) {
      const topApr = agentHud!.pending_approvals[0];
      const kindLabel = isChoiceTool(topApr.tool_name) ? "待选择" : "待确认";
      const tip = topApr.summary || topApr.cwd || topApr.session_id;
      pills.push(
        `<button type="button" class="pet-bubble is-warn is-alert" data-bubble-action="agent_focus_session" data-session-id="${escapeHtml(topApr.session_id)}" title="${escapeHtml(`点击打开对应窗口 · ${tip}`)}">${icon("alert", 11)}<span>${escapeHtml(`${agentShortTag(topApr.agent)} · ${kindLabel}`)}</span></button>`
      );
    }

    const remainSlots = Math.max(0, 1 - pills.length);
    const shownSessions = activeSessions.slice(0, remainSlots);
    shownSessions.forEach((sess, idx) => {
      const baseLabel = sess.active_tool
        ? `${agentShortTag(sess.agent)} · ${sess.active_tool}`
        : `${agentShortTag(sess.agent)} · ${sess.phase === "searching" ? "检索中" : "思考中"}`;
      const suffix =
        idx === shownSessions.length - 1 && activeSessions.length > shownSessions.length
          ? ` +${activeSessions.length - shownSessions.length}`
          : "";
      const tip = sess.cwd || sess.title || sess.session_id;
      pills.push(
        `<button type="button" class="pet-bubble" data-bubble-action="agent_focus_session" data-session-id="${escapeHtml(sess.session_id)}" title="${escapeHtml(`点击切回窗口 · ${tip}`)}"><span class="dot"></span><span>✦ ${escapeHtml(baseLabel.slice(0, 16))}${suffix}</span></button>`
      );
    });

    if (pills.length === 0 && waitingSessions.length === 0 && activeSessions.length === 0) {
      let earliestExpiryMs: number | null = null;
      const terminalCandidates =
        recentErrorSessions.length > 0
          ? recentErrorSessions.slice(0, 1).map((s) => ({ sess: s, isError: true }))
          : recentCompletedSessions.slice(0, 1).map((s) => ({ sess: s, isError: false }));

      terminalCandidates.forEach(({ sess, isError }) => {
        const windowMs = Math.min(AGENT_TERMINAL_REMINDER_MS, petNotificationDurationMs);
        const remaining = Math.max(0, windowMs - (nowMs - sess.updated_at_ms));
        if (earliestExpiryMs === null || remaining < earliestExpiryMs) {
          earliestExpiryMs = remaining;
        }
        const cls = isError ? "pet-bubble is-warn" : "pet-bubble is-done";
        const ic = icon(isError ? "alert" : "check", 11);
        const label = `${agentShortTag(sess.agent)} · ${isError ? "异常" : "已完成"}`;
        pills.push(
          `<button type="button" class="${cls}" data-bubble-action="agent_ack_alert" data-session-id="${escapeHtml(sess.session_id)}" data-updated-at="${sess.updated_at_ms}" title="点击切回窗口并关闭提醒">${ic}<span>${escapeHtml(label)}</span></button>`
        );
      });

      if (earliestExpiryMs !== null) {
        agentReminderExpiryTimer = window.setTimeout(() => {
          agentReminderExpiryTimer = null;
          renderAmbientBubble();
        }, earliestExpiryMs + 50);
      }
    }

    const health = enabledModules.has("health-reminder")
      ? (moduleData["health-reminder"] as HealthReminderPayload | undefined)
      : undefined;
    if (!health?.water_pending) dismissedWaterUntil = 0;
    if (!health?.sedentary_pending) dismissedStandUntil = 0;
    if (
      health?.sedentary_pending &&
      health.sedentary_remind_enabled !== false &&
      nowMs >= dismissedStandUntil
    ) {
      pills.push(
        `<button type="button" class="pet-bubble" data-bubble-action="stand" title="点击记录起身活动并重新计时"><span class="dot"></span>${icon("chair", 11)}<span>点我起身</span></button>`
      );
    }

    if (pills.length === 0) {
      const pomo = enabledModules.has("pomodoro-focus")
        ? (moduleData["pomodoro-focus"] as PomodoroFocusPayload | undefined)
        : undefined;
      if (!pomo?.active_reminder) {
        dismissedPomoReminderText = null;
      }
      if (pomo?.active_reminder && pomo.active_reminder !== dismissedPomoReminderText) {
        pills.push(
          `<button type="button" class="pet-bubble" data-bubble-action="pomo_ack_reminder" data-reminder-text="${escapeHtml(pomo.active_reminder)}" title="点击关闭番茄钟提醒"><span class="dot"></span><span>${escapeHtml(pomo.active_reminder.slice(0, 12))}</span></button>`
        );
      } else if (pomo?.running) {
        const tag = pomo.phase === "focus" ? "🍅" : "☕";
        pills.push(
          `<button type="button" class="pet-bubble" data-bubble-action="pomo_toggle"><span class="dot"></span><span>${tag} ${formatMmSs(pomo.remaining_secs)}</span></button>`
        );
      } else {
        const bat = enabledModules.has("wireless-battery")
          ? (moduleData["wireless-battery"] as WirelessBatteryPayload | undefined)
          : undefined;
        const crit = bat?.devices?.find((d) => d.connected && !d.charging && d.percent <= 10);
        const critKey = crit ? `${crit.id || crit.name}:${crit.percent}` : null;
        if (!critKey) {
          dismissedLowBatteryKey = null;
        } else if (crit && critKey !== dismissedLowBatteryKey) {
          pills.push(
            `<button type="button" class="pet-bubble is-warn" data-bubble-action="dismiss_battery" data-battery-key="${escapeHtml(critKey)}" title="点击关闭低电量提醒"><span class="dot"></span><span>⚡ ${crit.percent}%</span></button>`
          );
        }
      }
    }

    setBubbleStackHtml(pills.join(""));
  }

  function handleBubbleAction(target: HTMLElement) {
    const action = target.dataset.bubbleAction;
    if (!action) return;
    const nowMs = Date.now();
    const dedupKey = `${action}:${target.dataset.sessionId || target.dataset.batteryKey || ""}`;
    if (dedupKey === lastBubbleActionKey && nowMs - lastBubbleActionAt < 250) {
      return;
    }
    lastBubbleActionKey = dedupKey;
    lastBubbleActionAt = nowMs;
    markActive();

    if (action === "agent_focus_session") {
      const sid = target.dataset.sessionId;
      if (sid) {
        void invoke("ai_agent_hud_action", {
          action: "focus_session",
          payload: { session_id: sid },
        });
      }
    } else if (action === "agent_ack_alert") {
      const sid = target.dataset.sessionId;
      const ts = Number(target.dataset.updatedAt || "0");
      if (sid && Number.isFinite(ts) && ts > 0) {
        acknowledgedAgentAlerts.set(sid, ts);
        renderAmbientBubble();
        syncModuleNotificationBadge();
        void invoke("ai_agent_hud_action", {
          action: "ack_alerts",
          payload: { alerts: [{ session_id: sid, updated_at_ms: ts }] },
        });
        void invoke("ai_agent_hud_action", {
          action: "focus_session",
          payload: { session_id: sid },
        });
      }
    } else if (action === "pomo_ack_reminder") {
      const pomo = moduleData["pomodoro-focus"] as PomodoroFocusPayload | undefined;
      dismissedPomoReminderText = target.dataset.reminderText || pomo?.active_reminder || "";
      renderAmbientBubble();
      syncModuleNotificationBadge();
      void invoke("pomodoro_action", { action: "ack_reminder" });
    } else if (action === "water") {
      dismissedWaterUntil = Date.now() + 8000;
      renderAmbientBubble();
      syncModuleNotificationBadge();
      void invoke("health_action", { action: "confirm_water" });
    } else if (action === "stand") {
      dismissedStandUntil = Date.now() + 8000;
      renderAmbientBubble();
      syncModuleNotificationBadge();
      void invoke("health_action", { action: "confirm_sedentary" });
    } else if (action === "dismiss_battery") {
      dismissedLowBatteryKey = target.dataset.batteryKey || null;
      renderAmbientBubble();
      syncModuleNotificationBadge();
    } else if (action === "pomo_toggle") {
      const pomo = moduleData["pomodoro-focus"] as PomodoroFocusPayload | undefined;
      void invoke("pomodoro_action", { action: pomo?.running ? "pause" : "start" });
    }
  }

  bubbleStackEl.addEventListener("pointerdown", (e) => {
    e.stopPropagation();
    if (e.button !== 0) return;
    const target = (e.target as HTMLElement | null)?.closest<HTMLElement>("[data-bubble-action]");
    if (!target) return;
    e.preventDefault();
    handleBubbleAction(target);
  });
  bubbleStackEl.addEventListener("click", (e) => {
    e.stopPropagation();
    if (e.detail !== 0) return;
    const target = (e.target as HTMLElement | null)?.closest<HTMLElement>("[data-bubble-action]");
    if (!target) return;
    handleBubbleAction(target);
  });

  function applyForm(form: PetForm) {
    currentForm = form;
    markActive();
    orbitRing.setForm(form);
    if (form === "dot") {
      stage.classList.add("is-snap-preview");
      bot?.setForm("dot");
    } else if (form === "pip") {
      stage.classList.remove("is-snap-preview");
      bot?.setForm("pip");
    } else {
      stage.classList.remove("is-snap-preview");
      bot?.setForm(form);
    }
    syncGameVisualLayers();
  }

  function applyMood(mood: string, transient?: boolean) {
    currentMood = mood;
    markActive();
    if (!bot) return;
    if (transient) {
      bot.play(mood);
    } else {
      bot.setMood(mood);
    }
  }

  let currentBasePalette: PaletteId = "teal";

  function applyPalette(palette: PaletteId, clearSpecialty = false) {
    markActive();
    currentBasePalette = palette;
    if (clearSpecialty && caps.has_pet_game && gameSnapshot && gameSnapshot.equipped.palette !== "none") {
      delete stage.dataset.palette;
      bot?.setPalette(palette);
      applyBurgerTheme(palette);
      void invoke<PetGameSnapshot>("plugin:hanbao-pro|pet_game_equip_item", {
        slot: "palette",
        itemId: "none",
      })
        .then((snap) => {
          gameSnapshot = snap;
          bot?.applyGameVisuals?.(snap);
        })
        .catch(() => {});
    } else {
      const effective = resolveEffectivePalette(palette, gameSnapshot?.equipped.palette);
      bot?.setPalette(effective);
      applyBurgerTheme(effective);
    }
  }

  let gameSnapshot: PetGameSnapshot | null = null;
  let gameToastTimer: number | null = null;

  function showGameToast(title: string, detail?: string) {
    const text = detail ? `${title} · ${detail}` : title;
    gameToastEl.textContent = text;
    gameToastEl.hidden = false;
    gameToastEl.classList.add("is-visible");
    if (gameToastTimer !== null) {
      window.clearTimeout(gameToastTimer);
    }
    gameToastTimer = window.setTimeout(() => {
      gameToastTimer = null;
      gameToastEl.classList.remove("is-visible");
      window.setTimeout(() => {
        if (!gameToastEl.classList.contains("is-visible")) {
          gameToastEl.hidden = true;
        }
      }, 220);
    }, 2500);
  }

  function renderGameBadges() {
    if (!caps.has_pet_game || !gameSnapshot || !petVisible || isPetSuppressedByDock() || menuOpen) {
      if (!gameBadgesEl.hidden || lastGameBadgesHtml !== "") {
        lastGameBadgesHtml = "";
        gameBadgesEl.hidden = true;
        gameBadgesEl.innerHTML = "";
      }
      stage.classList.remove("has-game-badges");
      return;
    }
    const coinSvg = `<svg class="ico" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="10" fill="#f6c443"/><circle cx="12" cy="12" r="10" fill="none" stroke="#b9801c" stroke-width="1.6"/><circle cx="12" cy="12" r="7" fill="#ffd96a" stroke="#d99b26" stroke-width="1"/><path d="M8 14.5 15.5 9.5l.5 5z" fill="#ffefb0" stroke="#c48a1e" stroke-width=".9" stroke-linejoin="round"/></svg>`;
    const chestSvg = `<svg class="ico" viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="9" width="18" height="11" rx="2" fill="#4f7de0"/><path d="M3 11a5 5 0 0 1 5-5h8a5 5 0 0 1 5 5v1H3z" fill="#77a4ff"/><rect x="3" y="11.5" width="18" height="2" fill="#f6c443"/><rect x="10" y="10" width="4" height="6" rx="1" fill="#ffd96a" stroke="#b9801c" stroke-width=".8"/></svg>`;
    const items: string[] = [];
    if (gameSnapshot.pending_offline_coins > 0) {
      items.push(
        `<button type="button" class="pet-game-badge" data-badge-kind="offline" data-game-action="claim_offline" title="点击一键领取离线挂机收益">${coinSvg}<span>+${gameSnapshot.pending_offline_coins}</span></button>`
      );
    }
    if (gameSnapshot.unopened_chests > 0) {
      items.push(
        `<button type="button" class="pet-game-badge is-chest" data-badge-kind="chest" data-game-action="open_chest" title="点击开启宝箱">${chestSvg}</button>`
      );
    }
    const nextHtml = items.join("");
    if (!nextHtml) {
      if (!gameBadgesEl.hidden || lastGameBadgesHtml !== "") {
        lastGameBadgesHtml = "";
        gameBadgesEl.hidden = true;
        gameBadgesEl.innerHTML = "";
      }
      stage.classList.remove("has-game-badges");
      return;
    }
    if (nextHtml !== lastGameBadgesHtml) {
      lastGameBadgesHtml = nextHtml;
      gameBadgesEl.innerHTML = nextHtml;
    }
    if (gameBadgesEl.hidden) {
      gameBadgesEl.hidden = false;
    }
    stage.classList.add("has-game-badges");
  }

  function syncGameVisualLayers() {
    if (!caps.has_pet_game || !gameSnapshot) return;
    const gamePal = gameSnapshot.equipped.palette;
    if (gamePal && gamePal !== "none") {
      stage.dataset.palette = gamePal;
    } else {
      delete stage.dataset.palette;
    }
    const effectivePalette = resolveEffectivePalette(currentBasePalette, gamePal);
    applyBurgerTheme(effectivePalette);
    if (bot && bot.paletteId !== effectivePalette) {
      bot.setPalette(effectivePalette);
    }
    stage.classList.toggle("is-sizzle-fever", Boolean(gameSnapshot.is_fever));
    bot?.applyGameVisuals?.(gameSnapshot);
    renderGameBadges();
  }

  function applyGameSnapshot(snap: PetGameSnapshot) {
    gameSnapshot = snap;
    if (snap.is_quiet_mode) {
      liveBehaviorFx.clear();
    }
    syncGameVisualLayers();
  }

  async function handleGameBadgeAction(btn: HTMLElement) {
    if (!caps.has_pet_game) return;
    const action = btn.dataset.gameAction;
    if (!action) return;
    const nowMs = Date.now();
    if (action === lastGameBadgeActionKey && nowMs - lastGameBadgeActionAt < 250) {
      return;
    }
    lastGameBadgeActionKey = action;
    lastGameBadgeActionAt = nowMs;
    markActive();
    if (action === "claim_offline") {
      try {
        const snap = await invoke<PetGameSnapshot>("plugin:hanbao-pro|pet_game_claim_offline");
        applyGameSnapshot(snap);
        bot?.hop(0.45);
        bot?.emote("heart");
      } catch (err) {
        console.warn("[hanbao-pet] claim offline failed:", err);
        showGameToast("操作失败", String(err));
      }
    } else if (action === "open_chest") {
      try {
        const res = await invoke<ChestOpenResult>("plugin:hanbao-pro|pet_game_open_chest");
        applyGameSnapshot(res.snapshot);
        bot?.hop(0.55);
        bot?.burst?.(14, "confetti");
        void emit("pet-game:chest-opened", res).catch(() => {});
      } catch (err) {
        console.warn("[hanbao-pet] open chest failed:", err);
        showGameToast("操作失败", String(err));
      }
    }
  }

  gameBadgesEl.addEventListener("pointerdown", (e) => {
    e.stopPropagation();
    if (e.button !== 0 || !caps.has_pet_game) return;
    const btn = (e.target as HTMLElement | null)?.closest<HTMLElement>("[data-game-action]");
    if (!btn) return;
    e.preventDefault();
    void handleGameBadgeAction(btn);
  });
  gameBadgesEl.addEventListener("click", (e) => {
    e.stopPropagation();
    if (e.detail !== 0 || !caps.has_pet_game) return;
    const btn = (e.target as HTMLElement | null)?.closest<HTMLElement>("[data-game-action]");
    if (!btn) return;
    void handleGameBadgeAction(btn);
  });

  function updatePauseState() {
    const suppressed = !petVisible || isPetSuppressedByDock() || document.hidden;
    document.documentElement.classList.toggle("pet-paused", suppressed);
    if (suppressed) {
      liveBehaviorFx.clear();
    }
    bot?.setPaused(suppressed);
    renderAmbientBubble();
    renderGameBadges();
    orbitRing.updateState({
      mode: petIslandMode,
      tunnelModules: orbitTunnelModules,
      burgerSizePx,
      petVisible,
      docked,
      coexistenceMode,
      menuOpen,
      enabledModules,
      moduleData,
    });
  }

  function applyPetAction(action: string, arg?: string, value?: number) {
    markActive();
    if (!bot) return;
    switch (action) {
      case "emote":
        if (arg) bot.emote(arg);
        break;
      case "hop":
        bot.hop(value ?? 0.6);
        break;
      case "spin":
        bot.spinOnce();
        break;
      case "wiggle":
        bot.wiggle();
        break;
      case "munch":
        bot.munch?.();
        break;
      case "progress":
        bot.setProgress(value ?? null);
        break;
      default:
        break;
    }
  }

  function handleEvent(ev: AppEvent) {
    switch (ev.type) {
      case "pet_mood_changed":
        if (ev.payload.mood === "notifying") {
          notifyBadgeActive = true;
          bot?.setNotifyBadge?.(true);
        }
        applyMood(ev.payload.mood, ev.payload.transient);
        break;
      case "pet_form_requested":
        applyForm(ev.payload.form);
        break;
      case "pet_drag_motion": {
        const now = performance.now();
        nativeDragActive = ev.payload.active;
        isDragging = ev.payload.active;
        orbitRing.setDragging(isDragging);
        markActive();
        if (ev.payload.active) {
          liveBehaviorFx.clear();
          const vx = ev.payload.vx;
          const vy = ev.payload.vy;
          const signX = Math.abs(vx) >= 0.22 ? Math.sign(vx) : 0;
          const signY = Math.abs(vy) >= 0.22 ? Math.sign(vy) : 0;
          if (
            (signX !== 0 && shakePrevSignX !== 0 && signX !== shakePrevSignX) ||
            (signY !== 0 && shakePrevSignY !== 0 && signY !== shakePrevSignY)
          ) {
            shakeFlipTimes.push(now);
          }
          if (signX !== 0) shakePrevSignX = signX;
          if (signY !== 0) shakePrevSignY = signY;
          shakeFlipTimes = shakeFlipTimes.filter((t) => now - t <= 1100);

          if (shakeFlipTimes.length >= 3 && now - lastShakeTriggerAt >= 1800) {
            lastShakeTriggerAt = now;
            shookDuringDrag = true;
            shakeFlipTimes = [];
            if (shakeFinishTimer !== null) {
              window.clearTimeout(shakeFinishTimer);
              shakeFinishTimer = null;
            }
            if (Math.random() < 0.5) {
              shakeHappyUntil = now + 2400;
              bot?.play("celebrate", { hold: 2400, force: true });
            } else {
              shakeHappyUntil = now + 2100;
              bot?.play("dizzy", { hold: 2100, force: true });
              shakeFinishTimer = window.setTimeout(() => {
                shakeFinishTimer = null;
                if (!bot || !petVisible) return;
                bot.hop(0.42);
                bot.burst?.(16, "confetti");
                bot.sparkles?.(512, 390, { n: 6, r0: 190, r1: 310 });
              }, 1800);
            }
          }

          if (now < shakeHappyUntil) {
            bot?.updateDragMotion?.(vx, vy);
          } else {
            bot?.setExternalDrag(true, vx, vy);
          }
        } else {
          const hadShake = shookDuringDrag;
          resetShakeState();
          bot?.setExternalDrag(false, 0, 0);
          if (hadShake) {
            void invoke("report_pet_interaction", { action: "poke" });
          }
          if (pointerState?.startedDrag) {
            suppressClickUntil = now + 450;
          }
        }
        break;
      }
      case "pet_palette_changed":
        applyPalette(ev.payload.palette, true);
        break;
      case "pet_visibility_changed":
        petVisible = ev.payload.visible;
        if (!petVisible) {
          liveBehaviorFx.clear();
          resetDragState();
        }
        updatePauseState();
        break;
      case "dock_state_changed": {
        const wasSuppressed = isPetSuppressedByDock();
        docked = ev.payload.docked;
        if (isPetSuppressedByDock()) {
          liveBehaviorFx.clear();
          currentForm = "full";
          stage.classList.remove("is-snap-preview");
          bot?.setForm("full", { immediate: true });
          resetDragState();
          orbitRing.onDockStateChanged(ev.payload);
          updatePauseState();
        } else {
          stage.classList.remove("is-snap-preview");
          orbitRing.onDockStateChanged(ev.payload);
          updatePauseState();
          if (wasSuppressed) {
            currentForm = "full";
            bot?.setForm("full", { immediate: true });
            syncGameVisualLayers();
          }
        }
        break;
      }
      case "config_updated":
        targetIdleFps = ev.payload.config.pet.idle_fps || 30;
        coexistenceMode = Boolean(ev.payload.config.general.coexistence_mode);
        petNotificationDurationMs = Math.max(
          4_000,
          Math.min(12_000, (ev.payload.config.general.notification_duration_secs ?? 8) * 1000)
        );
        petIslandMode = resolvePetIslandMode(ev.payload.config.pet);
        orbitTunnelModules = ev.payload.config.pet.orbit_tunnel_modules ?? [
          "clock",
          "pomodoro-focus",
        ];
        orbitRingModules = ev.payload.config.pet.orbit_ring_modules ?? DEFAULT_ORBIT_RING_MODULES;
        orbitAutoRotate = ev.payload.config.pet.orbit_auto_rotate !== false;
        burgerSizePx = ev.payload.config.pet.size_px || 220;
        ambientBubbleEnabled = ev.payload.config.pet.ambient_bubble_enabled !== false;
        if (petIslandMode !== "hover") clearHoverTimers();
        syncBurgerSizing();
        applyPalette(ev.payload.config.pet.palette);
        orbitRing.updateState({
          mode: petIslandMode,
          tunnelModules: orbitTunnelModules,
          ringModules: orbitRingModules,
          autoRotate: orbitAutoRotate,
          burgerSizePx,
          coexistenceMode,
          clock12h: Boolean(ev.payload.config.general.clock_12h),
          clockSeconds: Boolean(ev.payload.config.general.clock_seconds),
        });
        updatePauseState();
        break;
      case "pet_action_requested":
        applyPetAction(ev.payload.action, ev.payload.arg, ev.payload.value);
        break;
      case "pet_menu_state_changed":
        menuOpen = ev.payload.open;
        if (menuOpen) clearHoverTimers();
        updatePauseState();
        break;
      case "pet_drag_drop_hover":
        stage.classList.toggle("is-drop-target", ev.payload.hovering);
        break;
      case "pet_live_behavior": {
        const suppressed =
          !bot ||
          !petVisible ||
          isPetSuppressedByDock() ||
          document.hidden ||
          isDragging ||
          menuOpen ||
          currentForm !== "full" ||
          Boolean(bot.formKind && bot.formKind !== "full") ||
          AMBIENT_FX_BLOCKED_MOODS.has(currentMood) ||
          Boolean(gameSnapshot?.is_quiet_mode);
        liveBehaviorFx.onBehavior(ev.payload, { bot, suppressed });
        break;
      }
      case "module_data_updated":
        moduleData[ev.payload.module_id] = ev.payload.payload;
        syncModuleNotificationBadge();
        renderAmbientBubble();
        orbitRing.refreshData();
        break;
      case "module_state_changed":
        if (ev.payload.enabled) enabledModules.add(ev.payload.module_id);
        else {
          enabledModules.delete(ev.payload.module_id);
          delete moduleData[ev.payload.module_id];
        }
        syncModuleNotificationBadge();
        renderAmbientBubble();
        orbitRing.refreshData();
        break;
      case "cursor_gaze": {
        if (!bot || !petVisible || isPetSuppressedByDock() || isDragging) break;
        markActive();
        const { pet_gx, pet_gy } = ev.payload;
        bot.setGazeTarget({
          x: 512 + pet_gx * 340,
          y: 505 + pet_gy * 260,
        });
        break;
      }
      default:
        break;
    }
  }

  const channel = new Channel<AppEvent>();
  channel.onmessage = (ev) => {
    handleEvent(ev);
  };

  const snapshot = await invoke<AppSnapshot>("subscribe_events", { onEvent: channel });
  currentBasePalette = snapshot.config.pet.palette;
  targetIdleFps = snapshot.config.pet.idle_fps || 30;
  currentMood = snapshot.mood || "idle";
  currentForm = snapshot.form || "full";
  petVisible = snapshot.pet_visible;
  docked = snapshot.docked;
  coexistenceMode = Boolean(snapshot.config.general.coexistence_mode);
  petNotificationDurationMs = Math.max(
    4_000,
    Math.min(12_000, (snapshot.config.general.notification_duration_secs ?? 8) * 1000)
  );
  petIslandMode = resolvePetIslandMode(snapshot.config.pet);
  orbitTunnelModules = snapshot.config.pet.orbit_tunnel_modules ?? [
    "clock",
    "pomodoro-focus",
  ];
  orbitRingModules = snapshot.config.pet.orbit_ring_modules ?? DEFAULT_ORBIT_RING_MODULES;
  orbitAutoRotate = snapshot.config.pet.orbit_auto_rotate !== false;
  burgerSizePx = snapshot.config.pet.size_px || 220;
  ambientBubbleEnabled = snapshot.config.pet.ambient_bubble_enabled !== false;
  moduleData = { ...(snapshot.module_data || {}) };
  enabledModules = new Set(snapshot.modules.filter((m) => m.enabled).map((m) => m.manifest.id));
  prevHasModuleNotif = hasActiveModuleNotification();
  if (prevHasModuleNotif) {
    notifyBadgeActive = true;
  }
  syncBurgerSizing();
  async function fetchInitialGameSnapshot(): Promise<PetGameSnapshot | null> {
    for (let attempt = 0; attempt < 3; attempt++) {
      try {
        return await invoke<PetGameSnapshot>("plugin:hanbao-pro|pet_game_get_state");
      } catch {
        if (attempt < 2) {
          await new Promise<void>((resolve) => window.setTimeout(resolve, 40));
        }
      }
    }
    return null;
  }

  if (caps.has_pet_game) {
    gameSnapshot = await fetchInitialGameSnapshot();
  }
  const initialPalette = resolveEffectivePalette(
    snapshot.config.pet.palette,
    gameSnapshot?.equipped.palette
  );
  if (gameSnapshot?.equipped.palette && gameSnapshot.equipped.palette !== "none") {
    stage.dataset.palette = gameSnapshot.equipped.palette;
  } else {
    delete stage.dataset.palette;
  }
  stage.classList.toggle("is-sizzle-fever", Boolean(gameSnapshot?.is_fever));
  applyBurgerTheme(initialPalette);
  renderAmbientBubble();
  orbitRing.updateState({
    mode: petIslandMode,
    tunnelModules: orbitTunnelModules,
    ringModules: orbitRingModules,
    autoRotate: orbitAutoRotate,
    burgerSizePx,
    petVisible,
    docked,
    coexistenceMode,
    menuOpen,
    clock12h: Boolean(snapshot.config.general.clock_12h),
    clockSeconds: Boolean(snapshot.config.general.clock_seconds),
    enabledModules,
    moduleData,
  });

  const willBootSpawn = petVisible && !isPetSuppressedByDock() && currentForm === "full";

  bot = await createPetRenderer({
    svg,
    stageEl: stage,
    state: willBootSpawn ? "spawning" : currentMood,
    palette: initialPalette,
    followPointer: true,
    nativeDrag: true,
    paused: !petVisible || isPetSuppressedByDock(),
    pauseOffscreen: false,
    initialForm: currentForm,
    initialGameSnapshot: gameSnapshot,
  });

  if (notifyBadgeActive) {
    bot.setNotifyBadge?.(true);
  }

  if (willBootSpawn) {
    bot.play("spawning", { hold: 1800 });
    bot.setMood(currentMood);
  } else if (currentForm !== "full") {
    orbitRing.setForm(currentForm);
    stage.classList.toggle("is-snap-preview", currentForm === "dot");
  }

  if (gameSnapshot) {
    applyGameSnapshot(gameSnapshot);
  }

  if (caps.has_pet_game) {
    void listen<PetGameSnapshot>("pet-game:state-changed", (ev) => {
      applyGameSnapshot(ev.payload);
    });

    void listen<PetGameToast>("pet-game:toast", (ev) => {
      showGameToast(ev.payload.title, ev.payload.detail);
      if (ev.payload.kind === "level_up" || ev.payload.kind === "recipe_discovered") {
        bot?.hop(0.5);
        bot?.burst?.(12, "confetti");
      } else if (ev.payload.kind === "agent_cheer") {
        bot?.emote("sparkle");
        bot?.hop(0.35);
      }
    });
  }

  let ambientFxTimer: number | null = null;
  function triggerAmbientParticleShow() {
    if (
      !bot ||
      !petVisible ||
      isPetSuppressedByDock() ||
      document.hidden ||
      isDragging ||
      menuOpen ||
      currentForm !== "full" ||
      (bot.formKind && bot.formKind !== "full") ||
      AMBIENT_FX_BLOCKED_MOODS.has(currentMood)
    ) {
      return;
    }
    bot.triggerAmbientFx?.(currentMood);
  }

  function scheduleNextAmbientFx(initial = false) {
    if (ambientFxTimer !== null) {
      window.clearTimeout(ambientFxTimer);
    }
    const delayMs = initial
      ? 6000 + Math.random() * 6000
      : 10000 + Math.random() * 12000;
    ambientFxTimer = window.setTimeout(() => {
      ambientFxTimer = null;
      triggerAmbientParticleShow();
      scheduleNextAmbientFx(false);
    }, delayMs);
  }
  scheduleNextAmbientFx(true);

  document.addEventListener("visibilitychange", updatePauseState);

  let pointerState: {
    pointerId: number;
    startScreenX: number;
    startScreenY: number;
    startedDrag: boolean;
    longPressTriggered: boolean;
  } | null = null;
  let suppressClickUntil = 0;
  let longPressTimer: number | null = null;
  let pressVisualTimer: number | null = null;
  let pokeComboCount = 0;
  let pokeComboExpiresAt = 0;

  function clearPressTimers() {
    if (longPressTimer !== null) {
      window.clearTimeout(longPressTimer);
      longPressTimer = null;
    }
    if (pressVisualTimer !== null) {
      window.clearTimeout(pressVisualTimer);
      pressVisualTimer = null;
    }
    stage.classList.remove("is-pressing");
  }

  function resetPointerState() {
    clearPressTimers();
    if (!pointerState) {
      if (!nativeDragActive) {
        isDragging = false;
        resetShakeState();
      }
      return;
    }
    const wasDragging = pointerState.startedDrag;
    const wasLongPress = pointerState.longPressTriggered;
    pointerState = null;
    if (!nativeDragActive) {
      isDragging = false;
      resetShakeState();
    }
    if (wasDragging || wasLongPress) {
      suppressClickUntil = performance.now() + 450;
    }
  }

  function resetDragState() {
    nativeDragActive = false;
    isDragging = false;
    resetShakeState();
    resetPointerState();
  }

  svg.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || isPetSuppressedByDock()) return;
    markActive();
    clearHoverTimers();
    clearPressTimers();
    pointerState = {
      pointerId: e.pointerId,
      startScreenX: e.screenX,
      startScreenY: e.screenY,
      startedDrag: false,
      longPressTriggered: false,
    };
    pressVisualTimer = window.setTimeout(() => {
      if (pointerState && !pointerState.startedDrag) {
        stage.classList.add("is-pressing");
      }
    }, 120);
    longPressTimer = window.setTimeout(() => {
      longPressTimer = null;
      if (!pointerState || pointerState.startedDrag) return;
      pointerState.longPressTriggered = true;
      suppressClickUntil = performance.now() + 600;
      stage.classList.remove("is-pressing");
      bot?.hop(0.35);
      void invoke("open_pet_menu", { mode: "radial" });
    }, 320);
    try {
      svg.setPointerCapture(e.pointerId);
    } catch {
      // ignore if capture unavailable
    }
  });

  window.addEventListener(
    "pointermove",
    (e) => {
      if (!pointerState || e.pointerId !== pointerState.pointerId) return;
      if (pointerState.longPressTriggered) return;
      markActive();
      const totalDx = e.screenX - pointerState.startScreenX;
      const totalDy = e.screenY - pointerState.startScreenY;
      if (!pointerState.startedDrag && Math.hypot(totalDx, totalDy) >= 5) {
        clearPressTimers();
        clearHoverTimers();
        resetShakeState();
        pointerState.startedDrag = true;
        nativeDragActive = true;
        isDragging = true;
        suppressClickUntil = performance.now() + 600;
        const initScale = Math.max(8, Math.hypot(totalDx, totalDy));
        const initVx = (totalDx / initScale) * 0.45;
        const initVy = (totalDy / initScale) * 0.45;
        bot?.setExternalDrag(true, initVx, initVy);
        // Native Win32 GetCursorPos tracking keeps 1:1 DPI lock and handles edge docking seamlessly.
        void invoke("begin_pet_drag");
      }
    },
    { passive: true }
  );

  const endDrag = (e: PointerEvent) => {
    if (!pointerState || e.pointerId !== pointerState.pointerId) return;
    try {
      if (svg.hasPointerCapture(e.pointerId)) {
        svg.releasePointerCapture(e.pointerId);
      }
    } catch {
      // ignore
    }
    resetPointerState();
  };

  window.addEventListener("pointerup", endDrag);
  window.addEventListener("pointercancel", endDrag);
  svg.addEventListener("lostpointercapture", resetPointerState);
  window.addEventListener("blur", resetPointerState);

  function triggerPokeCombo() {
    const now = performance.now();
    if (now > pokeComboExpiresAt) {
      pokeComboCount = 0;
    }
    pokeComboCount += 1;
    pokeComboExpiresAt = now + 3000;

    let mood = "happy";
    if (pokeComboCount >= 6) {
      mood = pokeComboCount % 2 === 0 ? "angry" : "surprised";
    } else if (pokeComboCount >= 3) {
      mood = pokeComboCount % 2 === 0 ? "laughing" : "shy";
      bot?.sparkles?.(512, 390, { n: 5, r0: 190, r1: 300 });
    } else {
      const mild = ["happy", "playful", "curious"];
      mood = mild[Math.floor(Math.random() * mild.length)];
    }
    bot?.hop(0.48);
    void invoke("trigger_pet_toy", { toy: "poke_mood", mood });
    void invoke("report_pet_interaction", { action: "poke" });
  }

  svg.addEventListener("click", () => {
    markActive();
    if (performance.now() < suppressClickUntil) return;
    if (menuOpen) {
      void invoke("close_pet_menu");
      return;
    }
    if (notifyBadgeActive) {
      notifyBadgeActive = false;
      bot?.setNotifyBadge?.(false);
      bot?.stop?.("notifying");
    }
    triggerPokeCombo();
  });

  svg.addEventListener("dblclick", (e) => {
    e.preventDefault();
    markActive();
    if (performance.now() < suppressClickUntil) return;
    bot?.spinOnce();
    bot?.burst?.(12, "confetti");
    void invoke("report_pet_interaction", { action: "poke" });
  });

  svg.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    markActive();
    clearPressTimers();
    clearHoverTimers();
    if (isDragging || isPetSuppressedByDock()) return;
    void invoke("open_pet_menu", { mode: "context" });
  });

  svg.addEventListener("pointerenter", () => {
    if (petIslandMode !== "hover" || isDragging || menuOpen || isPetSuppressedByDock()) return;
    if (hoverHideTimer !== null) {
      window.clearTimeout(hoverHideTimer);
      hoverHideTimer = null;
    }
    if (hoverShowTimer !== null) window.clearTimeout(hoverShowTimer);
    hoverShowTimer = window.setTimeout(() => {
      hoverShowTimer = null;
      if (!isDragging && !menuOpen && !pointerState) {
        void invoke("hover_show_pet_island");
      }
    }, 380);
  });

  svg.addEventListener("pointerleave", () => {
    if (hoverShowTimer !== null) {
      window.clearTimeout(hoverShowTimer);
      hoverShowTimer = null;
    }
    if (hoverHideTimer !== null) window.clearTimeout(hoverHideTimer);
    hoverHideTimer = window.setTimeout(() => {
      hoverHideTimer = null;
      void invoke("hover_hide_pet_island", { force: false });
    }, 260);
  });

  // Notify Rust after two painted frames so showing the window has zero flash.
  nativeRaf(() => {
    nativeRaf(() => {
      void invoke("pet_ready");
    });
  });
}

main().catch((err) => {
  console.error("[hanbao-pet] init error:", err);
});

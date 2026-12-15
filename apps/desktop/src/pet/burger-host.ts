import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { loadBurgerRuntime, type BurgerCharacterInstance } from "../shared/burger-loader";
import { icon } from "../shared/icons";
import {
  applyBurgerTheme,
  resolveEffectivePalette,
  subscribeUiTheme,
} from "../shared/theme";
import { createOrbitRingController } from "./orbit-ring";
import type {
  AiAgentHudPayload,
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
let shakeHappyUntil = 0;
let lastShakeTriggerAt = 0;
let shookDuringDrag = false;
let shakeMoodToggle = false;
let shakeFinishTimer: number | null = null;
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

function isPetSuppressedByDock(): boolean {
  return docked && !coexistenceMode;
}

// Throttle rAF when idle > 30s to save CPU/battery.
const nativeRaf = window.requestAnimationFrame.bind(window);
let lastSteppedAt = 0;

window.requestAnimationFrame = (cb: FrameRequestCallback): number => {
  return nativeRaf((ts) => {
    const idleForMs = ts - lastActivityMs;
    const isIdleWindow =
      !isDragging &&
      !isPetSuppressedByDock() &&
      currentMood === "idle" &&
      currentForm === "full" &&
      idleForMs > 30_000;
    if (isIdleWindow && targetIdleFps < 60) {
      const minInterval = 1000 / Math.max(10, targetIdleFps);
      if (ts - lastSteppedAt < minInterval - 1) {
        window.requestAnimationFrame(cb);
        return;
      }
    }
    lastSteppedAt = ts;
    cb(ts);
  });
};

function markActive() {
  lastActivityMs = performance.now();
}

function resetShakeState() {
  shakePrevSignX = 0;
  shakePrevSignY = 0;
  shakeFlipTimes = [];
  shakeHappyUntil = 0;
  lastShakeTriggerAt = 0;
  shookDuringDrag = false;
}

async function main() {
  subscribeUiTheme(() => {});

  const BurgerCharacter = await loadBurgerRuntime();
  const svg = document.getElementById("bot") as unknown as SVGSVGElement;
  const stage = document.getElementById("stage") as HTMLElement;
  const bubbleStackEl = document.getElementById("pet-bubble-stack") as HTMLElement;
  const gameBadgesEl = document.getElementById("pet-game-badges") as HTMLElement;
  const gameToastEl = document.getElementById("pet-game-toast") as HTMLElement;
  const orbitLayerEl = document.getElementById("orbit-layer") as HTMLElement;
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

  let bot: BurgerCharacterInstance | null = null;
  let hoverShowTimer: number | null = null;
  let hoverHideTimer: number | null = null;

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
    const health = enabledModules.has("health-reminder")
      ? (moduleData["health-reminder"] as HealthReminderPayload | undefined)
      : undefined;
    if (
      health &&
      (Boolean(health.active_reminder) ||
        (Boolean(health.water_pending) && health.water_remind_enabled !== false) ||
        (Boolean(health.sedentary_pending) && health.sedentary_remind_enabled !== false))
    ) {
      return true;
    }
    const pomo = enabledModules.has("pomodoro-focus")
      ? (moduleData["pomodoro-focus"] as PomodoroFocusPayload | undefined)
      : undefined;
    if (pomo?.active_reminder) {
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
    } else if (prevHasModuleNotif && !nowHas) {
      notifyBadgeActive = false;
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

  function renderAmbientBubble() {
    if (!petVisible || isPetSuppressedByDock() || menuOpen) {
      bubbleStackEl.hidden = true;
      bubbleStackEl.innerHTML = "";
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
      bubbleStackEl.hidden = true;
      bubbleStackEl.innerHTML = "";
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
        const remaining = Math.max(0, AGENT_TERMINAL_REMINDER_MS - (nowMs - sess.updated_at_ms));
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
    if (health?.water_pending && health.water_remind_enabled !== false) {
      pills.push(
        `<button type="button" class="pet-bubble" data-bubble-action="water" title="点击记录喝水并重新计时"><span class="dot"></span>${icon("droplet", 11)}<span>点我喝水</span></button>`
      );
    }
    if (health?.sedentary_pending && health.sedentary_remind_enabled !== false) {
      pills.push(
        `<button type="button" class="pet-bubble" data-bubble-action="stand" title="点击记录起身活动并重新计时"><span class="dot"></span>${icon("chair", 11)}<span>点我起身</span></button>`
      );
    }

    if (pills.length === 0) {
      const pomo = enabledModules.has("pomodoro-focus")
        ? (moduleData["pomodoro-focus"] as PomodoroFocusPayload | undefined)
        : undefined;
      if (pomo?.active_reminder) {
        pills.push(
          `<button type="button" class="pet-bubble" data-bubble-action="pomo_ack_reminder" title="点击关闭番茄钟提醒"><span class="dot"></span><span>${escapeHtml(pomo.active_reminder.slice(0, 12))}</span></button>`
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
        if (crit) {
          pills.push(
            `<button type="button" class="pet-bubble is-warn" data-bubble-action="none"><span class="dot"></span><span>⚡ ${crit.percent}%</span></button>`
          );
        }
      }
    }

    if (pills.length === 0) {
      bubbleStackEl.hidden = true;
      bubbleStackEl.innerHTML = "";
      return;
    }

    bubbleStackEl.innerHTML = pills.join("");
    bubbleStackEl.hidden = false;
  }

  bubbleStackEl.addEventListener("pointerdown", (e) => {
    e.stopPropagation();
  });
  bubbleStackEl.addEventListener("click", (e) => {
    e.stopPropagation();
    const target = (e.target as HTMLElement | null)?.closest<HTMLElement>("[data-bubble-action]");
    if (!target) return;
    const action = target.dataset.bubbleAction;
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
      void invoke("pomodoro_action", { action: "ack_reminder" });
    } else if (action === "water") {
      void invoke("health_action", { action: "confirm_water" });
    } else if (action === "stand") {
      void invoke("health_action", { action: "confirm_sedentary" });
    } else if (action === "pomo_toggle") {
      const pomo = moduleData["pomodoro-focus"] as PomodoroFocusPayload | undefined;
      void invoke("pomodoro_action", { action: pomo?.running ? "pause" : "start" });
    }
  });

  function applyForm(form: PetForm) {
    currentForm = form;
    markActive();
    orbitRing.setForm(form);
    syncGameVisualLayers();
    if (!bot) return;
    if (form === "dot") {
      stage.classList.add("is-snap-preview");
      bot.setForm("dot");
    } else if (form === "pip") {
      stage.classList.remove("is-snap-preview");
      bot.setForm("replica");
    } else {
      stage.classList.remove("is-snap-preview");
      bot.setForm(form);
    }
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
    if (clearSpecialty && gameSnapshot && gameSnapshot.equipped.palette !== "none") {
      delete stage.dataset.palette;
      bot?.setPalette(palette);
      applyBurgerTheme(palette);
      void invoke<PetGameSnapshot>("pet_game_equip_item", {
        slot: "palette",
        itemId: "none",
      })
        .then((snap) => {
          gameSnapshot = snap;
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
  let headLiftLayer: SVGGElement | null = null;
  let lowerDropLayer: SVGGElement | null = null;
  let dailyStackLayer: SVGGElement | null = null;
  let hatLayer: SVGGElement | null = null;
  let lettuceRefG: SVGGElement | null = null;
  let lastHatId = "";
  let lastStackLayers = -1;

  function ensureGameSvgLayers() {
    if (headLiftLayer && lowerDropLayer && dailyStackLayer && hatLayer) return;
    const SVG_NS = "http://www.w3.org/2000/svg";
    const rootG = svg.querySelector<SVGGElement>('g[id^="root"]');
    const headG = svg.querySelector<SVGGElement>('g[id^="headG"]');
    if (!rootG || !headG) return;

    if (!headLiftLayer) {
      const lift = document.createElementNS(SVG_NS, "g");
      lift.setAttribute("data-layer", "head-lift");
      rootG.insertBefore(lift, headG);
      lift.appendChild(headG);
      headLiftLayer = lift;
    }
    if (!lowerDropLayer) {
      const drop = document.createElementNS(SVG_NS, "g");
      drop.setAttribute("data-layer", "lower-drop");
      rootG.insertBefore(drop, headLiftLayer);
      const bottomG = svg.querySelector<SVGGElement>('g[id^="bottomG"]');
      const lettuceG = svg.querySelector<SVGGElement>('g[id^="lettuceG"]');
      const contactShadow = svg.querySelector<SVGElement>('[id^="contactShadow"]');
      if (bottomG) drop.appendChild(bottomG);
      if (lettuceG) {
        drop.appendChild(lettuceG);
        lettuceRefG = lettuceG;
      }
      if (contactShadow) drop.appendChild(contactShadow);
      lowerDropLayer = drop;
    }
    if (!dailyStackLayer) {
      const stack = document.createElementNS(SVG_NS, "g");
      stack.setAttribute("data-layer", "daily-stack");
      rootG.insertBefore(stack, headLiftLayer);
      dailyStackLayer = stack;
    }
    if (!hatLayer) {
      const hat = document.createElementNS(SVG_NS, "g");
      hat.setAttribute("data-layer", "hat");
      headG.appendChild(hat);
      hatLayer = hat;
    }
  }

  function hatSvgMarkup(hatId: string): string {
    switch (hatId) {
      case "hat_chef":
        return `
          <g transform="translate(512 246)">
            <path d="M-86 14 C-112 -18 -102 -64 -62 -68 C-46 -98 46 -98 62 -68 C102 -64 112 -18 86 14 Z" fill="#FFFDF6" stroke="#2D3748" stroke-width="6" stroke-linejoin="round"/>
            <rect x="-76" y="6" width="152" height="28" rx="8" fill="#F4EFE2" stroke="#2D3748" stroke-width="6"/>
            <line x1="-26" y1="-44" x2="-22" y2="-4" stroke="#D5CDBB" stroke-width="5" stroke-linecap="round"/>
            <line x1="26" y1="-44" x2="22" y2="-4" stroke="#D5CDBB" stroke-width="5" stroke-linecap="round"/>
          </g>`;
      case "hat_crown":
        return `
          <g transform="translate(512 242)">
            <path d="M-74 22 L-84 -42 L-36 -8 L0 -58 L36 -8 L84 -42 L74 22 Z" fill="#F6C445" stroke="#5A3909" stroke-width="6" stroke-linejoin="round"/>
            <rect x="-76" y="14" width="152" height="18" rx="7" fill="#E39D1E" stroke="#5A3909" stroke-width="6"/>
            <circle cx="0" cy="-16" r="9" fill="#EF4444" stroke="#5A3909" stroke-width="4"/>
            <circle cx="-46" cy="0" r="7" fill="#38BDF8" stroke="#5A3909" stroke-width="3.5"/>
            <circle cx="46" cy="0" r="7" fill="#38BDF8" stroke="#5A3909" stroke-width="3.5"/>
          </g>`;
      case "hat_headphones":
        return `
          <g>
            <path d="M188 476 C188 188 836 188 836 476" fill="none" stroke="#1E293B" stroke-width="24" stroke-linecap="round"/>
            <path d="M214 456 C214 212 810 212 810 456" fill="none" stroke="#38BDF8" stroke-width="7" stroke-linecap="round" opacity="0.85"/>
            <rect x="148" y="438" width="52" height="104" rx="24" fill="#1E293B" stroke="#38BDF8" stroke-width="6"/>
            <rect x="824" y="438" width="52" height="104" rx="24" fill="#1E293B" stroke="#38BDF8" stroke-width="6"/>
          </g>`;
      default:
        return "";
    }
  }

  function dailyStackSvgMarkup(layers: number): string {
    const parts: string[] = [];
    if (layers >= 1) {
      // Double patty tinted with the active collar/lettuce palette variables
      parts.push(
        `<rect x="208" y="618" width="608" height="44" rx="22" fill="var(--let2, #6F3C24)" stroke="var(--letshade, #3E1E11)" stroke-width="5"/>` +
          `<path d="M244 634 Q320 648 402 632 T566 636 T774 632" fill="none" stroke="var(--let1, #8C5133)" stroke-width="6" stroke-linecap="round" opacity="0.78"/>`
      );
    }
    if (layers >= 2) {
      // Sunny-side fried egg
      parts.push(
        `<path d="M236 604 C236 584 334 578 450 586 C560 594 686 576 786 602 C806 608 790 626 754 626 C640 626 360 630 264 624 C240 622 236 614 236 604 Z" fill="#FFFDF7" stroke="#D9C7A3" stroke-width="4"/>` +
          `<ellipse cx="628" cy="598" rx="46" ry="20" fill="#F59E0B" stroke="#D97706" stroke-width="4"/>`
      );
    }
    if (layers >= 3) {
      // Crispy bacon strip
      parts.push(
        `<path d="M216 568 C302 550 378 588 478 566 C578 544 666 584 806 562 L806 584 C666 604 578 566 478 588 C378 610 302 572 216 590 Z" fill="#B91C1C" stroke="#7F1D1D" stroke-width="4"/>` +
          `<path d="M236 576 C316 560 388 594 482 574 C578 554 664 588 786 570" fill="none" stroke="#FCA5A5" stroke-width="5" stroke-linecap="round" opacity="0.8"/>`
      );
    }
    if (layers >= 4) {
      // Golden onion rings
      parts.push(
        `<ellipse cx="366" cy="548" rx="108" ry="20" fill="none" stroke="#FBBF24" stroke-width="18"/>` +
          `<ellipse cx="366" cy="548" rx="108" ry="20" fill="none" stroke="#B45309" stroke-width="4"/>` +
          `<ellipse cx="648" cy="546" rx="108" ry="20" fill="none" stroke="#FBBF24" stroke-width="18"/>` +
          `<ellipse cx="648" cy="546" rx="108" ry="20" fill="none" stroke="#B45309" stroke-width="4"/>`
      );
    }
    return parts.join("");
  }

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
    if (!gameSnapshot || !petVisible || isPetSuppressedByDock() || menuOpen) {
      gameBadgesEl.hidden = true;
      gameBadgesEl.innerHTML = "";
      return;
    }
    const items: string[] = [];
    if (gameSnapshot.pending_offline_coins > 0) {
      items.push(
        `<button type="button" class="pet-game-badge" data-game-action="claim_offline" title="点击一键领取离线挂机收益">🧀 +${gameSnapshot.pending_offline_coins}</button>`
      );
    }
    if (gameSnapshot.unopened_chests > 0) {
      items.push(
        `<button type="button" class="pet-game-badge is-chest" data-game-action="open_chest" title="点击开启汉堡盲盒">🎁 ×${gameSnapshot.unopened_chests}</button>`
      );
    }
    if (items.length === 0) {
      gameBadgesEl.hidden = true;
      gameBadgesEl.innerHTML = "";
      return;
    }
    gameBadgesEl.innerHTML = items.join("");
    gameBadgesEl.hidden = false;
  }

  let lastGameLayersVisible: boolean | null = null;

  function isFullBurgerVisualVisible(inst?: BurgerCharacterInstance | null): boolean {
    if (currentForm !== "full") return false;
    const activeBot = inst ?? bot;
    if (!activeBot || activeBot.formKind !== "full") return false;
    const stateName = activeBot.state ?? "";
    if (stateName === "spawning") return false;
    const stateTableForm = (
      window as unknown as {
        BURGER_TABLES?: { STATES?: Record<string, { form?: string }> };
      }
    ).BURGER_TABLES?.STATES?.[stateName]?.form;
    if (stateTableForm && stateTableForm !== "full") return false;
    return true;
  }

  function syncStackMorphFrame(inst?: BurgerCharacterInstance | null) {
    if (!gameSnapshot) return;
    const isFull = isFullBurgerVisualVisible(inst);
    const layers = isFull ? Math.max(0, Math.min(4, gameSnapshot.daily_stack_layers || 0)) : 0;
    if (layers <= 0) {
      headLiftLayer?.removeAttribute("transform");
      lowerDropLayer?.removeAttribute("transform");
      if (dailyStackLayer) {
        dailyStackLayer.setAttribute("opacity", "0");
        dailyStackLayer.removeAttribute("transform");
      }
      return;
    }

    const lettuceG = lettuceRefG ?? svg.querySelector<SVGGElement>('g[id^="lettuceG"]');
    if (lettuceG && !lettuceRefG) lettuceRefG = lettuceG;
    const letTransform = lettuceG?.getAttribute("transform") || "";
    const parsedOp = Number.parseFloat(lettuceG?.getAttribute("opacity") ?? "1");
    const reveal = Number.isFinite(parsedOp) ? Math.max(0, Math.min(1, parsedOp)) : 1;

    // Split vertical expansion: top bun lifts up while collar + bottom bun shift slightly down.
    const headLift = -layers * 15 * reveal;
    const lowerDrop = layers * 7 * reveal;
    if (headLiftLayer) {
      if (reveal > 0.001) {
        headLiftLayer.setAttribute("transform", `translate(0 ${headLift.toFixed(2)})`);
      } else {
        headLiftLayer.removeAttribute("transform");
      }
    }
    if (lowerDropLayer) {
      if (reveal > 0.001) {
        lowerDropLayer.setAttribute("transform", `translate(0 ${lowerDrop.toFixed(2)})`);
      } else {
        lowerDropLayer.removeAttribute("transform");
      }
    }
    if (dailyStackLayer) {
      dailyStackLayer.setAttribute("opacity", reveal.toFixed(3));
      const stackTransform = `translate(0 ${lowerDrop.toFixed(2)}) ${letTransform}`.trim();
      if (stackTransform) {
        dailyStackLayer.setAttribute("transform", stackTransform);
      } else {
        dailyStackLayer.removeAttribute("transform");
      }
    }
  }

  function syncGameVisualLayers(inst?: BurgerCharacterInstance | null) {
    if (!gameSnapshot) return;
    const gamePal = gameSnapshot.equipped.palette;
    if (gamePal && gamePal !== "none") {
      stage.dataset.palette = gamePal;
    } else {
      delete stage.dataset.palette;
    }
    const effectivePalette = resolveEffectivePalette(currentBasePalette, gamePal);
    applyBurgerTheme(effectivePalette);
    const activeBot = inst ?? bot;
    if (activeBot && activeBot.paletteId !== effectivePalette) {
      activeBot.setPalette(effectivePalette);
    }
    stage.classList.toggle("is-sizzle-fever", Boolean(gameSnapshot.is_fever));
    ensureGameSvgLayers();

    const isFull = isFullBurgerVisualVisible(inst);
    lastGameLayersVisible = isFull;
    const layers = isFull ? Math.max(0, Math.min(4, gameSnapshot.daily_stack_layers || 0)) : 0;
    if (dailyStackLayer && lastStackLayers !== layers) {
      lastStackLayers = layers;
      dailyStackLayer.innerHTML = layers > 0 ? dailyStackSvgMarkup(layers) : "";
    }
    syncStackMorphFrame(inst);
    const hatId = isFull ? gameSnapshot.equipped.hat || "hat_none" : "hat_none";
    if (hatLayer && lastHatId !== hatId) {
      lastHatId = hatId;
      hatLayer.innerHTML = hatSvgMarkup(hatId);
    }
    if (hatLayer) {
      hatLayer.setAttribute("opacity", isFull && hatId !== "hat_none" ? "1" : "0");
    }
    renderGameBadges();
  }

  function applyGameSnapshot(snap: PetGameSnapshot) {
    gameSnapshot = snap;
    syncGameVisualLayers();
  }

  gameBadgesEl.addEventListener("pointerdown", (e) => {
    e.stopPropagation();
  });
  gameBadgesEl.addEventListener("click", async (e) => {
    e.stopPropagation();
    const btn = (e.target as HTMLElement | null)?.closest<HTMLElement>("[data-game-action]");
    if (!btn) return;
    markActive();
    const action = btn.dataset.gameAction;
    if (action === "claim_offline") {
      try {
        const snap = await invoke<PetGameSnapshot>("pet_game_claim_offline");
        applyGameSnapshot(snap);
        bot?.hop(0.45);
        bot?.emote("heart");
      } catch (err) {
        console.warn("[hanbao-pet] claim offline failed:", err);
      }
    } else if (action === "open_chest") {
      try {
        const res = await invoke<ChestOpenResult>("pet_game_open_chest");
        applyGameSnapshot(res.snapshot);
        bot?.hop(0.55);
        bot?.burst?.(14, "confetti");
        showGameToast("盲盒开启！", res.item_name);
      } catch (err) {
        console.warn("[hanbao-pet] open chest failed:", err);
      }
    }
  });

  function updatePauseState() {
    bot?.setPaused(!petVisible || isPetSuppressedByDock() || document.hidden);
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
            shakeMoodToggle = !shakeMoodToggle;
            if (shakeFinishTimer !== null) {
              window.clearTimeout(shakeFinishTimer);
              shakeFinishTimer = null;
            }
            if (shakeMoodToggle) {
              shakeHappyUntil = now + 2400;
              bot?.play("celebrate", { hold: 2400, force: true });
            } else {
              shakeHappyUntil = now + 2200;
              bot?.play("dizzy", { hold: 2100, force: true });
              shakeFinishTimer = window.setTimeout(() => {
                shakeFinishTimer = null;
                if (!bot || !petVisible) return;
                bot.hop(0.42);
                bot.burst?.(16, "confetti");
                bot.fx?.sparkles?.(512, 390, { n: 6, r0: 190, r1: 310 });
              }, 1800);
            }
          }

          if (now < shakeHappyUntil && bot?.body?.dragMotion) {
            bot.body.dragMotion(vx, vy);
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
          resetDragState();
        }
        updatePauseState();
        break;
      case "dock_state_changed":
        docked = ev.payload.docked;
        if (isPetSuppressedByDock()) {
          resetDragState();
        } else {
          stage.classList.remove("is-snap-preview");
        }
        orbitRing.onDockStateChanged(ev.payload);
        updatePauseState();
        break;
      case "config_updated":
        targetIdleFps = ev.payload.config.pet.idle_fps || 30;
        coexistenceMode = Boolean(ev.payload.config.general.coexistence_mode);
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
        bot.pointer = { x: pet_gx, y: pet_gy, at: performance.now() };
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
  applyBurgerTheme(snapshot.config.pet.palette);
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

  bot = new BurgerCharacter(svg, {
    state: willBootSpawn ? "spawning" : currentMood,
    palette: snapshot.config.pet.palette,
    followPointer: true,
    nativeDrag: true,
    paused: !petVisible || isPetSuppressedByDock(),
    pauseOffscreen: true,
    onFrame: (_ms, inst) => {
      if (notifyBadgeActive && inst.engine?.notify) {
        inst.engine.notify.t = 1;
      }
      const gameLayersVisible = isFullBurgerVisualVisible(inst);
      if (gameLayersVisible !== lastGameLayersVisible) {
        lastGameLayersVisible = gameLayersVisible;
        syncGameVisualLayers(inst);
      } else {
        syncStackMorphFrame(inst);
      }
    },
  });

  if (willBootSpawn) {
    bot.play("spawning", { hold: 1800 });
    bot.setMood(currentMood);
  } else if (currentForm !== "full") {
    applyForm(currentForm);
  }

  ensureGameSvgLayers();

  void (async () => {
    try {
      const snap = await invoke<PetGameSnapshot>("pet_game_get_state");
      applyGameSnapshot(snap);
    } catch {
      // pet-game feature disabled or unavailable
    }
  })();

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
      bot.formKind !== "full" ||
      AMBIENT_FX_BLOCKED_MOODS.has(currentMood)
    ) {
      return;
    }
    markActive();
    const roll = Math.random();
    if (roll < 0.35) {
      const count = 14 + Math.floor(Math.random() * 10);
      bot.hop(0.42);
      bot.burst?.(count, "confetti");
      bot.fx?.sparkles?.(512, 390, { n: 5, r0: 190, r1: 310 });
    } else if (roll < 0.6) {
      const count = 6 + Math.floor(Math.random() * 4);
      bot.fx?.sparkles?.(512, 400, { n: count, r0: 180, r1: 320 });
      bot.emote(Math.random() < 0.5 ? "sparkle" : "heart");
      bot.hop(0.3);
    } else if (roll < 0.8) {
      const count = 10 + Math.floor(Math.random() * 8);
      bot.spinOnce(Math.random() < 0.5 ? 1 : -1);
      bot.burst?.(count, "confetti");
    } else if (roll < 0.92) {
      if (currentMood === "idle") {
        bot.play("celebrate", { hold: 2600 });
      } else {
        bot.burst?.(14, "confetti");
        bot.fx?.sparkles?.(512, 395, { n: 5, r0: 190, r1: 310 });
      }
    } else {
      bot.wiggle();
      bot.fx?.sparkles?.(512, 410, { n: 5, r0: 200, r1: 300 });
    }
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
      bot?.fx?.sparkles?.(512, 390, { n: 5, r0: 190, r1: 300 });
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

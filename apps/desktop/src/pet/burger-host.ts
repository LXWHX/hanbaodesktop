import { Channel, invoke } from "@tauri-apps/api/core";
import { loadBurgerRuntime, type BurgerCharacterInstance } from "../shared/burger-loader";
import { applyBurgerTheme, subscribeUiTheme } from "../shared/theme";
import type {
  AppEvent,
  AppSnapshot,
  HealthReminderPayload,
  PaletteId,
  PetForm,
  PomodoroFocusPayload,
  WirelessBatteryPayload,
} from "../shared/types";

let targetIdleFps = 30;
let lastActivityMs = performance.now();
let isDragging = false;
let shakePrevSignX = 0;
let shakePrevSignY = 0;
let shakeFlipTimes: number[] = [];
let shakeHappyUntil = 0;
let lastShakeTriggerAt = 0;
let shookDuringDrag = false;
let shakeMoodToggle = false;
let currentMood = "idle";
let currentForm: PetForm = "full";
let petVisible = true;
let docked = false;
let coexistenceMode = false;
let hoverIslandEnabled = true;
let ambientBubbleEnabled = true;
let menuOpen = false;
let moduleData: Record<string, unknown> = {};
let enabledModules = new Set<string>();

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
  const bubbleEl = document.getElementById("pet-bubble") as HTMLButtonElement;

  let bot: BurgerCharacterInstance | null = null;
  let hoverShowTimer: number | null = null;
  let hoverHideTimer: number | null = null;
  let bubbleAction: { kind: "water" | "stand" | "pomo_toggle" | "none" } = { kind: "none" };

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

  function renderAmbientBubble() {
    if (!ambientBubbleEnabled || !petVisible || isPetSuppressedByDock() || menuOpen) {
      bubbleEl.hidden = true;
      bubbleAction = { kind: "none" };
      return;
    }
    const health = enabledModules.has("health-reminder")
      ? (moduleData["health-reminder"] as HealthReminderPayload | undefined)
      : undefined;
    if (health?.water_pending && health.water_remind_enabled !== false) {
      bubbleAction = { kind: "water" };
      bubbleEl.classList.remove("is-warn");
      bubbleEl.innerHTML = `<span class="dot"></span><span>💧 点我喝水</span>`;
      bubbleEl.hidden = false;
      return;
    }
    if (health?.sedentary_pending && health.sedentary_remind_enabled !== false) {
      bubbleAction = { kind: "stand" };
      bubbleEl.classList.remove("is-warn");
      bubbleEl.innerHTML = `<span class="dot"></span><span>🧘 点我起身</span>`;
      bubbleEl.hidden = false;
      return;
    }
    const pomo = enabledModules.has("pomodoro-focus")
      ? (moduleData["pomodoro-focus"] as PomodoroFocusPayload | undefined)
      : undefined;
    if (pomo?.active_reminder) {
      bubbleAction = { kind: "none" };
      bubbleEl.classList.remove("is-warn");
      bubbleEl.innerHTML = `<span class="dot"></span><span>${pomo.active_reminder.slice(0, 12)}</span>`;
      bubbleEl.hidden = false;
      return;
    }
    if (pomo?.running) {
      bubbleAction = { kind: "pomo_toggle" };
      bubbleEl.classList.remove("is-warn");
      const tag = pomo.phase === "focus" ? "🍅" : "☕";
      bubbleEl.innerHTML = `<span class="dot"></span><span>${tag} ${formatMmSs(pomo.remaining_secs)}</span>`;
      bubbleEl.hidden = false;
      return;
    }
    const bat = enabledModules.has("wireless-battery")
      ? (moduleData["wireless-battery"] as WirelessBatteryPayload | undefined)
      : undefined;
    const crit = bat?.devices?.find((d) => d.connected && !d.charging && d.percent <= 10);
    if (crit) {
      bubbleAction = { kind: "none" };
      bubbleEl.classList.add("is-warn");
      bubbleEl.innerHTML = `<span class="dot"></span><span>⚡ ${crit.percent}%</span>`;
      bubbleEl.hidden = false;
      return;
    }
    bubbleAction = { kind: "none" };
    bubbleEl.hidden = true;
  }

  bubbleEl.addEventListener("pointerdown", (e) => {
    e.stopPropagation();
  });
  bubbleEl.addEventListener("click", (e) => {
    e.stopPropagation();
    markActive();
    if (bubbleAction.kind === "water") {
      void invoke("health_action", { action: "drink_water" });
    } else if (bubbleAction.kind === "stand") {
      void invoke("health_action", { action: "stand_up" });
    } else if (bubbleAction.kind === "pomo_toggle") {
      const pomo = moduleData["pomodoro-focus"] as PomodoroFocusPayload | undefined;
      void invoke("pomodoro_action", { action: pomo?.running ? "pause" : "start" });
    }
  });

  function applyForm(form: PetForm) {
    currentForm = form;
    markActive();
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

  function applyPalette(palette: PaletteId) {
    markActive();
    applyBurgerTheme(palette);
    bot?.setPalette(palette);
  }

  function updatePauseState() {
    bot?.setPaused(!petVisible || isPetSuppressedByDock() || document.hidden);
    renderAmbientBubble();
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
        applyMood(ev.payload.mood, ev.payload.transient);
        break;
      case "pet_form_requested":
        applyForm(ev.payload.form);
        break;
      case "pet_drag_motion": {
        const now = performance.now();
        isDragging = ev.payload.active;
        markActive();
        if (ev.payload.active) {
          const vx = ev.payload.vx;
          const vy = ev.payload.vy;
          const signX = Math.abs(vx) >= 0.38 ? Math.sign(vx) : 0;
          const signY = Math.abs(vy) >= 0.38 ? Math.sign(vy) : 0;
          if (
            (signX !== 0 && shakePrevSignX !== 0 && signX !== shakePrevSignX) ||
            (signY !== 0 && shakePrevSignY !== 0 && signY !== shakePrevSignY)
          ) {
            shakeFlipTimes.push(now);
          }
          if (signX !== 0) shakePrevSignX = signX;
          if (signY !== 0) shakePrevSignY = signY;
          shakeFlipTimes = shakeFlipTimes.filter((t) => now - t <= 900);

          if (shakeFlipTimes.length >= 3 && now - lastShakeTriggerAt >= 1200) {
            lastShakeTriggerAt = now;
            shakeHappyUntil = now + 1800;
            shookDuringDrag = true;
            shakeFlipTimes = [];
            shakeMoodToggle = !shakeMoodToggle;
            const mood = shakeMoodToggle ? "laughing" : "happy";
            bot?.play(mood, { hold: 2000, force: true });
            bot?.emote(mood === "laughing" ? "sparkle" : "heart");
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
            bot?.hop(0.55);
            bot?.emote("heart");
            void invoke("trigger_pet_toy", { toy: "poke_mood", mood: "happy" });
            void invoke("report_pet_interaction", { action: "poke" });
          }
          if (pointerState?.startedDrag) {
            suppressClickUntil = now + 450;
          }
        }
        break;
      }
      case "pet_palette_changed":
        applyPalette(ev.payload.palette);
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
        updatePauseState();
        break;
      case "config_updated":
        targetIdleFps = ev.payload.config.pet.idle_fps || 30;
        coexistenceMode = Boolean(ev.payload.config.general.coexistence_mode);
        hoverIslandEnabled = ev.payload.config.pet.hover_island_enabled !== false;
        ambientBubbleEnabled = ev.payload.config.pet.ambient_bubble_enabled !== false;
        applyPalette(ev.payload.config.pet.palette);
        updatePauseState();
        break;
      case "pet_action_requested":
        applyPetAction(ev.payload.action, ev.payload.arg, ev.payload.value);
        break;
      case "pet_menu_state_changed":
        menuOpen = ev.payload.open;
        if (menuOpen) clearHoverTimers();
        renderAmbientBubble();
        break;
      case "pet_drag_drop_hover":
        stage.classList.toggle("is-drop-target", ev.payload.hovering);
        break;
      case "module_data_updated":
        moduleData[ev.payload.module_id] = ev.payload.payload;
        renderAmbientBubble();
        break;
      case "module_state_changed":
        if (ev.payload.enabled) enabledModules.add(ev.payload.module_id);
        else {
          enabledModules.delete(ev.payload.module_id);
          delete moduleData[ev.payload.module_id];
        }
        renderAmbientBubble();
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
  targetIdleFps = snapshot.config.pet.idle_fps || 30;
  currentMood = snapshot.mood || "idle";
  currentForm = snapshot.form || "full";
  petVisible = snapshot.pet_visible;
  docked = snapshot.docked;
  coexistenceMode = Boolean(snapshot.config.general.coexistence_mode);
  hoverIslandEnabled = snapshot.config.pet.hover_island_enabled !== false;
  ambientBubbleEnabled = snapshot.config.pet.ambient_bubble_enabled !== false;
  moduleData = { ...(snapshot.module_data || {}) };
  enabledModules = new Set(snapshot.modules.filter((m) => m.enabled).map((m) => m.manifest.id));
  applyBurgerTheme(snapshot.config.pet.palette);
  renderAmbientBubble();

  const willBootSpawn = petVisible && !isPetSuppressedByDock() && currentForm === "full";

  bot = new BurgerCharacter(svg, {
    state: willBootSpawn ? "spawning" : currentMood,
    palette: snapshot.config.pet.palette,
    followPointer: true,
    nativeDrag: true,
    paused: !petVisible || isPetSuppressedByDock(),
    pauseOffscreen: true,
  });

  if (willBootSpawn) {
    bot.play("spawning", { hold: 1800 });
    bot.setMood(currentMood);
  } else if (currentForm !== "full") {
    applyForm(currentForm);
  }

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

  function resetDragState() {
    clearPressTimers();
    if (!pointerState) {
      isDragging = false;
      resetShakeState();
      return;
    }
    const wasDragging = pointerState.startedDrag;
    const wasLongPress = pointerState.longPressTriggered;
    pointerState = null;
    isDragging = false;
    resetShakeState();
    if (wasDragging || wasLongPress) {
      suppressClickUntil = performance.now() + 450;
    }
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
    resetDragState();
  };

  window.addEventListener("pointerup", endDrag);
  window.addEventListener("pointercancel", endDrag);
  svg.addEventListener("lostpointercapture", resetDragState);
  window.addEventListener("blur", resetDragState);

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
    triggerPokeCombo();
  });

  svg.addEventListener("dblclick", (e) => {
    e.preventDefault();
    markActive();
    if (performance.now() < suppressClickUntil) return;
    bot?.spinOnce();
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
    if (!hoverIslandEnabled || isDragging || menuOpen || isPetSuppressedByDock()) return;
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

import type { PetRenderer } from "./renderer-contract";

export interface LiveBehaviorPayload {
  keys: number;
  clicks: number;
  audio_active: boolean;
  audio_level: number;
}

export interface LiveBehaviorContext {
  bot: PetRenderer | null;
  suppressed: boolean;
}

export interface LiveBehaviorFxController {
  onBehavior(payload: LiveBehaviorPayload, ctx: LiveBehaviorContext): void;
  clear(): void;
}

const MAX_PARTICLES = 18;

const KEYCAP_SVG = `<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="2" y="4.5" width="20" height="16.5" rx="4" fill="var(--burger-lettuce, #588C54)"/><path d="M2 15.2L4.8 13.8H19.2L22 15.2V17A4 4 0 0 1 18 21H6A4 4 0 0 1 2 17Z" fill="rgba(0,0,0,0.24)"/><path d="M2 8.5A4 4 0 0 1 6 4.5L4.8 13.8L2 15.2Z" fill="rgba(255,255,255,0.18)"/><path d="M22 8.5A4 4 0 0 0 18 4.5L19.2 13.8L22 15.2Z" fill="rgba(0,0,0,0.14)"/><rect x="4.5" y="3.5" width="15" height="11" rx="2.6" fill="var(--burger-bun, #FFE082)" stroke="rgba(255,255,255,0.5)" stroke-width="0.9"/><rect x="6" y="4.7" width="12" height="7.8" rx="1.8" fill="rgba(255,255,255,0.18)"/><rect x="9.5" y="10.4" width="5" height="1.4" rx="0.7" fill="var(--burger-lettuce, #588C54)" opacity="0.85"/><rect x="2" y="4.5" width="20" height="16.5" rx="4" fill="none" stroke="rgba(15,23,42,0.42)" stroke-width="1.1"/></svg>`;
const KEY_SPARK_SVG = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 2L14.5 9.2L22 12L14.5 14.8L12 22L9.5 14.8L2 12L9.5 9.2Z" fill="var(--burger-lettuce, #FFB347)" stroke="var(--burger-bun, #FFF4DE)" stroke-width="1.2"/></svg>`;
const MOUSE_STAR_SVG = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 2L15 8.8L22 9.8L17 14.6L18.2 21.5L12 18.2L5.8 21.5L7 14.6L2 9.8L9 8.8Z" fill="currentColor"/></svg>`;
const NOTE_SINGLE_SVG = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3V14.4A3.6 3.6 0 1 0 14 17.6V7.5L19 6.2V3.2L12 5Z" fill="currentColor"/></svg>`;
const NOTE_DOUBLE_SVG = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M9 5V14.6A3.2 3.2 0 1 0 11 17.5V8.6L18 6.8V12.8A3.2 3.2 0 1 0 20 15.7V3L9 5.8Z" fill="currentColor"/></svg>`;

function rand(min: number, max: number): number {
  return min + Math.random() * (max - min);
}

export function createLiveBehaviorFxController(opts: {
  layerEl: HTMLElement;
  stageEl: HTMLElement;
}): LiveBehaviorFxController {
  const { layerEl, stageEl } = opts;
  const reduceMotion =
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  let activeCount = 0;
  let lastKeyHopAt = 0;
  let lastKeyWiggleAt = 0;
  let lastClickHopAt = 0;
  let lastClickSparklesAt = 0;
  let lastNoteAt = 0;
  let lastAudioHopAt = 0;
  let lastMistAt = 0;
  let silentActiveSince = 0;
  let grooving = false;

  function setGrooving(active: boolean, level = 0) {
    if (active) {
      const clamped = Math.max(0.05, Math.min(1, level));
      const beatScale = (1 + clamped * 0.045).toFixed(3);
      stageEl.style.setProperty("--audio-beat", beatScale);
      if (!grooving) {
        grooving = true;
        stageEl.classList.add("is-audio-grooving");
      }
    } else if (grooving) {
      grooving = false;
      stageEl.classList.remove("is-audio-grooving");
      stageEl.style.removeProperty("--audio-beat");
    }
  }

  function clear() {
    setGrooving(false);
    silentActiveSince = 0;
    layerEl.innerHTML = "";
    activeCount = 0;
  }

  function spawn(className: string, markup: string, vars: Record<string, string>, ttlMs: number) {
    if (reduceMotion) return;
    while (activeCount >= MAX_PARTICLES && layerEl.firstElementChild) {
      layerEl.firstElementChild.remove();
      activeCount = Math.max(0, activeCount - 1);
    }

    const el = document.createElement("span");
    el.className = `live-fx-item ${className}`;
    if (markup) el.innerHTML = markup;
    for (const [k, v] of Object.entries(vars)) {
      el.style.setProperty(k, v);
    }

    let removed = false;
    const cleanup = () => {
      if (removed) return;
      removed = true;
      el.remove();
      activeCount = Math.max(0, activeCount - 1);
    };

    const timer = window.setTimeout(cleanup, ttlMs + 120);
    el.addEventListener(
      "animationend",
      () => {
        window.clearTimeout(timer);
        cleanup();
      },
      { once: true }
    );

    layerEl.appendChild(el);
    activeCount += 1;
  }

  function onBehavior(payload: LiveBehaviorPayload, ctx: LiveBehaviorContext) {
    const { bot, suppressed } = ctx;
    if (suppressed || !bot) {
      clear();
      return;
    }

    const now = performance.now();
    const { keys, clicks, audio_active: audioActive, audio_level: audioLevel } = payload;
    const hasInput = keys > 0 || clicks > 0;

    // 1. Keyboard: crisp mini keycap / amber spark particles + micro-hop + burst wiggle
    if (keys > 0) {
      const count = Math.min(3, Math.max(1, Math.ceil(keys / 2)));
      for (let i = 0; i < count; i++) {
        const side = Math.random() < 0.5 ? -1 : 1;
        const startX = 50 + side * rand(18, 30);
        const startY = rand(38, 62);
        const dx = side * rand(18, 42);
        const dy = -rand(24, 52);
        const rot = rand(-28, 28);
        const useKeycap = i === 0 || Math.random() < 0.45;
        const size = useKeycap ? rand(15, 19) : rand(12, 16);
        spawn(
          useKeycap ? "is-key" : "is-key-spark",
          useKeycap ? KEYCAP_SVG : KEY_SPARK_SVG,
          {
            "--fx-x": `${startX.toFixed(1)}%`,
            "--fx-y": `${startY.toFixed(1)}%`,
            "--fx-dx": `${dx.toFixed(1)}px`,
            "--fx-dy": `${dy.toFixed(1)}px`,
            "--fx-rot": `${rot.toFixed(0)}deg`,
            "--fx-size": `${size.toFixed(1)}px`,
          },
          720
        );
      }

      if (!reduceMotion && now - lastKeyHopAt >= 380) {
        lastKeyHopAt = now;
        const power = Math.min(0.28, 0.16 + keys * 0.022);
        bot.hop(power);
      }
      if (!reduceMotion && keys >= 5 && now - lastKeyWiggleAt >= 2200) {
        lastKeyWiggleAt = now;
        bot.wiggle();
      }
    }

    // 2. Mouse: accent crystal ripple ring + star + light hop + occasional sparkles
    if (clicks > 0) {
      const ringX = 50 + rand(-18, 18);
      const ringY = 50 + rand(-14, 14);
      spawn(
        "is-click-ring",
        "",
        {
          "--fx-x": `${ringX.toFixed(1)}%`,
          "--fx-y": `${ringY.toFixed(1)}%`,
          "--fx-size": `${rand(34, 46).toFixed(0)}px`,
        },
        620
      );

      const starSide = Math.random() < 0.5 ? -1 : 1;
      spawn(
        "is-click-star",
        MOUSE_STAR_SVG,
        {
          "--fx-x": `${(50 + starSide * rand(16, 28)).toFixed(1)}%`,
          "--fx-y": `${rand(30, 56).toFixed(1)}%`,
          "--fx-dx": `${(starSide * rand(12, 30)).toFixed(1)}px`,
          "--fx-dy": `${(-rand(20, 44)).toFixed(1)}px`,
          "--fx-rot": `${rand(-45, 45).toFixed(0)}deg`,
          "--fx-size": `${rand(11, 15).toFixed(1)}px`,
        },
        680
      );

      if (!reduceMotion && now - lastClickHopAt >= 420) {
        lastClickHopAt = now;
        const power = Math.min(0.22, 0.14 + clicks * 0.025);
        bot.hop(power);
      }
      if (!reduceMotion && now - lastClickSparklesAt >= 1200) {
        lastClickSparklesAt = now;
        bot.sparkles?.(512, 410, { n: 3, r0: 170, r1: 250, scale: 0.78 });
      }
    }

    // 3. Audio: steady beat groove + floating music notes + strong-peak gentle hop
    if (audioActive) {
      silentActiveSince = 0;
      setGrooving(true, audioLevel);

      const noteInterval = audioLevel > 0.28 ? 480 : 680;
      if (now - lastNoteAt >= noteInterval) {
        lastNoteAt = now;
        const side = Math.random() < 0.5 ? -1 : 1;
        const isDouble = Math.random() < 0.4;
        const palette = ["#38bdf8", "#a78bfa", "#34d399", "#f472b6"];
        const color = palette[Math.floor(Math.random() * palette.length)];
        spawn(
          "is-note",
          isDouble ? NOTE_DOUBLE_SVG : NOTE_SINGLE_SVG,
          {
            "--fx-x": `${(50 + side * rand(14, 28)).toFixed(1)}%`,
            "--fx-y": `${rand(34, 52).toFixed(1)}%`,
            "--fx-dx": `${(side * rand(14, 34)).toFixed(1)}px`,
            "--fx-dy": `${(-rand(44, 68)).toFixed(1)}px`,
            "--fx-rot": `${rand(-18, 18).toFixed(0)}deg`,
            "--fx-size": `${rand(13, 18).toFixed(1)}px`,
            "--fx-color": color,
          },
          1350
        );
      }

      if (!reduceMotion && audioLevel > 0.28 && now - lastAudioHopAt >= 950) {
        lastAudioHopAt = now;
        bot.hop(0.15);
      }
    } else {
      // 4. Silent active: stop grooving; emit calm stardust mist after 8s of silent work
      setGrooving(false);
      if (hasInput) {
        if (silentActiveSince === 0) {
          silentActiveSince = now;
        } else if (now - silentActiveSince >= 8000 && now - lastMistAt >= 6000) {
          lastMistAt = now;
          spawn(
            "is-mist",
            "",
            {
              "--fx-x": `${rand(34, 66).toFixed(1)}%`,
              "--fx-y": `${rand(56, 72).toFixed(1)}%`,
              "--fx-dx": `${rand(-14, 14).toFixed(1)}px`,
              "--fx-dy": `${(-rand(26, 44)).toFixed(1)}px`,
              "--fx-size": `${rand(16, 26).toFixed(0)}px`,
            },
            2400
          );
        }
      }
    }
  }

  return { onBehavior, clear };
}

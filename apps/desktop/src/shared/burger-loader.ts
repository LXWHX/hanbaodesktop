const BURGER_SCRIPT_ORDER = [
  "/burger-motion/src/math.js",
  "/burger-motion/src/tables.js",
  "/burger-motion/src/burger/palette.js",
  "/burger-motion/src/grok/geometry-data.js",
  "/burger-motion/src/grok/math.js",
  "/burger-motion/src/grok/tables.js",
  "/burger-motion/src/grok/pose.js",
  "/burger-motion/src/grok/tricks.js",
  "/burger-motion/src/grok/fx.js",
  "/burger-motion/src/grok/eyes.js",
  "/burger-motion/src/burger/art.js",
  "/burger-motion/src/burger/face-map.js",
  "/burger-motion/src/grok/engine.js",
  "/burger-motion/src/decor.js",
  "/burger-motion/src/tricks.js",
  "/burger-motion/src/burger/body-pose.js",
  "/burger-motion/src/burger/body-dynamics.js",
  "/burger-motion/src/scheduler.js",
  "/burger-motion/src/fx.js",
  "/burger-motion/src/character.js",
];

export interface BurgerPaletteDef {
  label: string;
  bg?: [string, string];
  bun?: [string, string];
  bunShade?: string;
  lettuce?: [string, string];
  lettuceShade?: string;
  ink?: string;
  blush?: string;
  hl?: number;
  dark?: boolean;
}

export interface BurgerCharacterInstance {
  formE: number;
  formKind: string;
  formDur: number;
  paletteId: string;
  state: string;
  sched: {
    base: string;
    current: string;
    temp: unknown[];
    force: unknown;
  };
  setMood(name: string): boolean;
  play(name: string, opts?: { hold?: number; force?: boolean }): boolean;
  stop?(name: string): boolean;
  engine?: {
    notify?: { x: number; v: number; t: number };
  };
  setPalette(id: string): void;
  setForm(name: "full" | "orb" | "dot" | "replica", opts?: { immediate?: boolean }): BurgerCharacterInstance;
  setPaused(v: boolean): void;
  setFollowPointer(v: boolean): void;
  setGazeTarget(target: "pointer" | { x: number; y: number } | null): BurgerCharacterInstance;
  pointer?: { x: number; y: number; at: number };
  body?: { dragMotion?: (vx: number, vy: number) => void };
  setExternalDrag(active: boolean, vx?: number, vy?: number): BurgerCharacterInstance;
  setProgress(v: number | null): void;
  hop(power?: number): void;
  spinOnce(dir?: number): void;
  wiggle(): void;
  munch?(): BurgerCharacterInstance;
  emote(kind: string, opts?: { hold?: number }): void;
  burst?(n?: number, kind?: "confetti" | "puff"): void;
  fx?: {
    confetti?(x: number, y: number, opts?: { n?: number; power?: number }): void;
    sparkles?(
      cx: number,
      cy: number,
      opts?: { n?: number; r0?: number; r1?: number; a0?: number; a1?: number; scale?: number }
    ): void;
    swirl?(cx: number, cy: number, opts?: { n?: number }): void;
  };
  on(event: string, cb: (...args: unknown[]) => void): () => void;
  destroy(): void;
}

export interface BurgerCharacterConstructor {
  new (
    svg: SVGSVGElement,
    opts?: {
      state?: string;
      palette?: string;
      followPointer?: boolean;
      nativeDrag?: boolean;
      paused?: boolean;
      pauseOffscreen?: boolean;
      onFrame?: (ms: number, bot: BurgerCharacterInstance) => void;
    }
  ): BurgerCharacterInstance;
}

declare global {
  interface Window {
    BurgerCharacter?: BurgerCharacterConstructor;
    BURGER_TABLES?: {
      STATES: Record<string, { label?: string; form?: string }>;
      PALETTES: Record<string, BurgerPaletteDef>;
    };
  }
}

const EXTRA_BURGER_PALETTES: Record<string, BurgerPaletteDef> = {};

/**
 * Registers extra burger-motion palette definitions at runtime (used by private overlays).
 */
export function registerBurgerPalettes(palettes: Record<string, BurgerPaletteDef>): void {
  Object.assign(EXTRA_BURGER_PALETTES, palettes);
  if (window.BURGER_TABLES?.PALETTES) {
    Object.assign(window.BURGER_TABLES.PALETTES, palettes);
  }
}

function applyExtraBurgerPalettes(): void {
  if (window.BURGER_TABLES?.PALETTES) {
    Object.assign(window.BURGER_TABLES.PALETTES, EXTRA_BURGER_PALETTES);
  }
}

let loadPromise: Promise<BurgerCharacterConstructor> | null = null;

function loadScript(src: string): Promise<void> {
  return new Promise((resolve, reject) => {
    const el = document.createElement("script");
    el.src = src;
    el.async = false;
    el.onload = () => resolve();
    el.onerror = () => reject(new Error(`Failed to load burger-motion script: ${src}`));
    document.head.appendChild(el);
  });
}

export function loadBurgerRuntime(): Promise<BurgerCharacterConstructor> {
  if (window.BurgerCharacter) {
    applyExtraBurgerPalettes();
    return Promise.resolve(window.BurgerCharacter);
  }
  if (!loadPromise) {
    loadPromise = (async () => {
      for (const src of BURGER_SCRIPT_ORDER) {
        await loadScript(src);
      }
      if (!window.BurgerCharacter) {
        throw new Error("BurgerCharacter global not found after loading 20 scripts");
      }
      applyExtraBurgerPalettes();
      return window.BurgerCharacter;
    })();
  }
  return loadPromise;
}

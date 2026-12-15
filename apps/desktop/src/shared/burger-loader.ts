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
      PALETTES: Record<
        string,
        {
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
      >;
    };
  }
}

const SPECIALTY_BURGER_PALETTES = {
  lava_truffle: {
    label: "熔岩黑松露 / lava truffle",
    bg: ["#1E1A24", "#121018"] as [string, string],
    bun: ["#18181F", "#0E0E14"] as [string, string],
    bunShade: "#07070B",
    lettuce: ["#FF5E3A", "#D93025"] as [string, string],
    lettuceShade: "#991B1B",
    ink: "#FFB84D",
    blush: "#FF8A65",
    hl: 0.2,
    dark: true,
  },
  matcha: {
    label: "宇治抹茶 / matcha",
    bg: ["#2E543A", "#1F3D29"] as [string, string],
    bun: ["#E2F3CE", "#BFE09A"] as [string, string],
    bunShade: "#98C270",
    lettuce: ["#3D9956", "#246E3C"] as [string, string],
    lettuceShade: "#184D2A",
    ink: "#1F5632",
    blush: "#F29CA8",
    hl: 0.34,
    dark: false,
  },
  mango_sunset: {
    label: "芒果夕阳 / mango sunset",
    bg: ["#6E2C28", "#4F1E1B"] as [string, string],
    bun: ["#FFE382", "#FFB830"] as [string, string],
    bunShade: "#E08E16",
    lettuce: ["#FF6B6B", "#E03E52"] as [string, string],
    lettuceShade: "#AD2238",
    ink: "#8C2D19",
    blush: "#FF9472",
    hl: 0.38,
    dark: false,
  },
  cyber: {
    label: "赛博霓虹 / cyber",
    bg: ["#161A38", "#0E1126"] as [string, string],
    bun: ["#1D2247", "#11142E"] as [string, string],
    bunShade: "#090B1C",
    lettuce: ["#00F5D4", "#00BBF9"] as [string, string],
    lettuceShade: "#0081B4",
    ink: "#6FFFE9",
    blush: "#FF3CAC",
    hl: 0.24,
    dark: true,
  },
};

function registerSpecialtyPalettes() {
  if (window.BURGER_TABLES?.PALETTES) {
    Object.assign(window.BURGER_TABLES.PALETTES, SPECIALTY_BURGER_PALETTES);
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
    registerSpecialtyPalettes();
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
      registerSpecialtyPalettes();
      return window.BurgerCharacter;
    })();
  }
  return loadPromise;
}

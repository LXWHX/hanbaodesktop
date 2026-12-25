import { loadBurgerRuntime, type BurgerCharacterInstance } from "../shared/burger-loader";
import type { PetForm } from "../shared/types";
import type { CreatePetRendererFn, PetRenderer, PetRendererInit } from "./renderer-contract";

export type { CreatePetRendererFn, PetRenderer, PetRendererInit } from "./renderer-contract";

export interface BurgerRendererHooks {
  kind?: "basic" | "pro";
  onCreated?: (ctx: { bot: BurgerCharacterInstance; svg: SVGSVGElement }) => void;
  onFrame?: (ms: number, bot: BurgerCharacterInstance) => void;
  onSetForm?: (form: PetForm, bot: BurgerCharacterInstance) => void;
  onSetPaused?: (paused: boolean, bot: BurgerCharacterInstance) => void;
  onApplyGameVisuals?: (snapshot: unknown, bot: BurgerCharacterInstance) => void;
}

export async function createBurgerRenderer(
  init: PetRendererInit,
  hooks: BurgerRendererHooks = {}
): Promise<PetRenderer> {
  const BurgerCharacter = await loadBurgerRuntime();
  const { svg } = init;

  let notifyBadgeActive = false;

  const bot = new BurgerCharacter(svg, {
    state: init.state,
    palette: init.palette,
    followPointer: init.followPointer,
    nativeDrag: init.nativeDrag,
    paused: init.paused,
    pauseOffscreen: init.pauseOffscreen ?? true,
    onFrame: (ms, inst) => {
      if (notifyBadgeActive && inst.engine?.notify) {
        inst.engine.notify.t = 1;
      }
      hooks.onFrame?.(ms, inst);
    },
  });

  if (init.initialForm && init.initialForm !== "full") {
    bot.setForm(init.initialForm === "pip" ? "replica" : init.initialForm, {
      immediate: true,
    });
  }

  hooks.onCreated?.({ bot, svg });

  const renderer: PetRenderer = {
    kind: hooks.kind ?? "basic",
    get formKind() {
      return bot.formKind;
    },
    get paletteId() {
      return bot.paletteId;
    },
    setMood(name: string) {
      return bot.setMood(name);
    },
    play(name: string, opts?: { hold?: number; force?: boolean }) {
      return bot.play(name, opts);
    },
    stop(name?: string) {
      return bot.stop ? bot.stop(name || "") : false;
    },
    setPalette(id: string) {
      bot.setPalette(id);
    },
    setForm(name: PetForm, opts?: { immediate?: boolean }) {
      bot.setForm(name === "pip" ? "replica" : name, opts);
      hooks.onSetForm?.(name, bot);
    },
    setPaused(paused: boolean) {
      bot.setPaused(paused);
      hooks.onSetPaused?.(paused, bot);
    },
    setFollowPointer(enabled: boolean) {
      bot.setFollowPointer(enabled);
    },
    setGazeTarget(target: "pointer" | { x: number; y: number } | null) {
      if (target && typeof target === "object") {
        bot.pointer = {
          x: (target.x - 512) / 340,
          y: (target.y - 505) / 260,
          at: performance.now(),
        };
      }
      bot.setGazeTarget(target);
    },
    setExternalDrag(active: boolean, vx = 0, vy = 0) {
      bot.setExternalDrag(active, vx, vy);
    },
    updateDragMotion(vx: number, vy: number) {
      bot.body?.dragMotion?.(vx, vy);
    },
    setProgress(v: number | null) {
      bot.setProgress(v);
    },
    hop(power?: number) {
      bot.hop(power);
    },
    spinOnce(dir?: number) {
      bot.spinOnce(dir);
    },
    wiggle() {
      bot.wiggle();
    },
    munch() {
      bot.munch?.();
    },
    emote(kind: string, opts?: { hold?: number }) {
      bot.emote(kind, opts);
    },
    burst(n?: number, kind?: "confetti" | "puff") {
      bot.burst?.(n, kind);
    },
    sparkles(cx, cy, opts) {
      bot.fx?.sparkles?.(cx, cy, opts);
    },
    setNotifyBadge(active: boolean) {
      notifyBadgeActive = active;
    },
    triggerAmbientFx(currentMood: string) {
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
    },
    applyGameVisuals(snapshot: unknown) {
      hooks.onApplyGameVisuals?.(snapshot, bot);
    },
    destroy() {
      bot.destroy();
    },
  };

  return renderer;
}

/**
 * Default open-source `community` PetRenderer backed by the base `burger-motion` engine.
 */
export function ensureExtraPalettesRegistered(): void {}

export function mountIslandSocialBar(
  _el: HTMLElement,
  _onLayoutChanged: () => void
): () => void {
  return () => {};
}

export const createPetRenderer: CreatePetRendererFn = (init) =>
  createBurgerRenderer(init, { kind: "basic" });

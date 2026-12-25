import type { PetForm } from "../shared/types";

export interface PetRendererInit {
  svg: SVGSVGElement;
  state: string;
  palette: string;
  followPointer: boolean;
  nativeDrag: boolean;
  paused?: boolean;
  pauseOffscreen?: boolean;
  stageEl?: HTMLElement;
  initialForm?: PetForm;
  initialGameSnapshot?: unknown;
}

export interface PetRenderer {
  readonly kind: "basic" | "pro";
  readonly formKind?: string;
  readonly paletteId?: string;
  setMood(name: string): boolean;
  play(name: string, opts?: { hold?: number; force?: boolean }): boolean;
  stop?(name: string): boolean;
  setPalette(id: string): void;
  setForm(name: PetForm, opts?: { immediate?: boolean }): void;
  setPaused(paused: boolean): void;
  setFollowPointer(enabled: boolean): void;
  setGazeTarget(target: "pointer" | { x: number; y: number } | null): void;
  setExternalDrag(active: boolean, vx?: number, vy?: number): void;
  updateDragMotion?(vx: number, vy: number): void;
  setProgress(v: number | null): void;
  hop(power?: number): void;
  spinOnce(dir?: number): void;
  wiggle(): void;
  munch?(): void;
  emote(kind: string, opts?: { hold?: number }): void;
  burst?(n?: number, kind?: "confetti" | "puff"): void;
  sparkles?(
    cx: number,
    cy: number,
    opts?: { n?: number; r0?: number; r1?: number; a0?: number; a1?: number; scale?: number }
  ): void;
  setNotifyBadge?(active: boolean): void;
  triggerAmbientFx?(currentMood: string): void;
  applyGameVisuals?(snapshot: unknown): void;
  destroy(): void;
}

export type CreatePetRendererFn = (init: PetRendererInit) => Promise<PetRenderer>;

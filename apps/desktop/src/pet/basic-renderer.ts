import { getPaletteCoreColors } from "../shared/theme";
import type { PetForm } from "../shared/types";
import type { CreatePetRendererFn, PetRenderer, PetRendererInit } from "./renderer-contract";

export type { CreatePetRendererFn, PetRenderer, PetRendererInit } from "./renderer-contract";

const SVG_NS = "http://www.w3.org/2000/svg";

function el<K extends keyof SVGElementTagNameMap>(
  tag: K,
  attrs: Record<string, string | number> = {}
): SVGElementTagNameMap[K] {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) {
    node.setAttribute(k, String(v));
  }
  return node;
}

const EMOTE_SYMBOL: Record<string, string> = {
  heart: "❤",
  sparkle: "✦",
  question: "?",
  exclaim: "!",
  note: "♪",
  zzz: "Zzz",
};

/**
 * Lightweight, zero-dependency SVG pet renderer for the open-source `community` variant.
 * Provides breathing, blinking, cursor gaze tracking, drag tilt, and spring click feedback.
 */
export const createPetRenderer: CreatePetRendererFn = async (
  init: PetRendererInit
): Promise<PetRenderer> => {
  const { svg } = init;
  svg.setAttribute("viewBox", "0 0 1024 1024");

  let currentPalette = init.palette || "teal";
  let currentMood = init.state || "idle";
  let currentForm: PetForm = "full";
  let paused = Boolean(init.paused);
  let followPointer = init.followPointer;
  let dragging = false;
  let dragVx = 0;
  let dragVy = 0;
  let gazeTargetX = 0;
  let gazeTargetY = 0;
  let gazeCurX = 0;
  let gazeCurY = 0;
  let hopOffsetY = 0;
  let hopVelY = 0;
  let spinDeg = 0;
  let spinVel = 0;
  let wiggleAmp = 0;
  let munchUntil = 0;
  let tempMoodUntil = 0;
  let tempMood = "";
  let progressVal: number | null = null;
  let emoteTimer: number | null = null;
  let destroyed = false;

  const rootG = el("g", { transform: "translate(512 520)" });
  const bodyG = el("g");
  const shadow = el("ellipse", {
    cx: 0,
    cy: 256,
    rx: 250,
    ry: 34,
    fill: "rgba(15, 23, 42, 0.22)",
  });

  const bottomBun = el("path", {
    d: "M-240 120 C-240 205 -165 232 0 232 C165 232 240 205 240 120 L236 92 L-236 92 Z",
    stroke: "#23252C",
    "stroke-width": 16,
    "stroke-linejoin": "round",
  });

  const patty = el("rect", {
    x: -252,
    y: 44,
    width: 504,
    height: 62,
    rx: 31,
    fill: "#6B3B28",
    stroke: "#23252C",
    "stroke-width": 14,
  });

  const cheese = el("path", {
    d: "M-244 48 L244 48 L210 78 L112 52 L16 90 L-96 52 L-198 84 Z",
    fill: "#F7C948",
    stroke: "#23252C",
    "stroke-width": 12,
    "stroke-linejoin": "round",
  });

  const lettuce = el("path", {
    d: "M-266 36 Q-215 6 -160 36 T-54 36 T52 36 T158 36 T266 36 Q278 58 248 64 Q190 54 136 68 Q72 52 0 68 Q-72 52 -136 68 Q-190 54 -248 64 Q-278 58 -266 36 Z",
    stroke: "#23252C",
    "stroke-width": 14,
    "stroke-linejoin": "round",
  });

  const topBun = el("path", {
    d: "M-248 28 C-248 -155 -150 -238 0 -238 C150 -238 248 -155 248 28 C248 48 228 54 0 54 C-228 54 -248 48 -248 28 Z",
    stroke: "#23252C",
    "stroke-width": 16,
    "stroke-linejoin": "round",
  });

  const highlight = el("path", {
    d: "M-165 -140 C-110 -190 -30 -202 38 -195",
    fill: "none",
    stroke: "rgba(255,255,255,0.52)",
    "stroke-width": 18,
    "stroke-linecap": "round",
  });

  const sesamePositions = [
    [-92, -148, -16],
    [12, -166, 8],
    [108, -138, 22],
    [-42, -110, -8],
    [62, -102, 14],
  ];
  const sesameNodes = sesamePositions.map(([x, y, rot]) =>
    el("ellipse", {
      cx: x,
      cy: y,
      rx: 13,
      ry: 7,
      fill: "#FFF8E1",
      opacity: 0.85,
      transform: `rotate(${rot} ${x} ${y})`,
    })
  );

  const faceG = el("g", { transform: "translate(0 -52)" });
  const eyeLeftG = el("g", { transform: "translate(-78 0)" });
  const eyeRightG = el("g", { transform: "translate(78 0)" });

  const eyeLeft = el("ellipse", { cx: 0, cy: 0, rx: 22, ry: 26, fill: "#1F2329" });
  const eyeRight = el("ellipse", { cx: 0, cy: 0, rx: 22, ry: 26, fill: "#1F2329" });
  const pupilLeft = el("circle", { cx: -5, cy: -7, r: 7.5, fill: "#FFFFFF" });
  const pupilRight = el("circle", { cx: -5, cy: -7, r: 7.5, fill: "#FFFFFF" });
  const sleepLidLeft = el("path", {
    d: "M-22 2 Q0 14 22 2",
    fill: "none",
    stroke: "#1F2329",
    "stroke-width": 10,
    "stroke-linecap": "round",
    opacity: 0,
  });
  const sleepLidRight = el("path", {
    d: "M-22 2 Q0 14 22 2",
    fill: "none",
    stroke: "#1F2329",
    "stroke-width": 10,
    "stroke-linecap": "round",
    opacity: 0,
  });

  eyeLeftG.append(eyeLeft, pupilLeft, sleepLidLeft);
  eyeRightG.append(eyeRight, pupilRight, sleepLidRight);

  const blushLeft = el("ellipse", { cx: -126, cy: 26, rx: 24, ry: 13, fill: "#FF8A9A", opacity: 0.52 });
  const blushRight = el("ellipse", { cx: 126, cy: 26, rx: 24, ry: 13, fill: "#FF8A9A", opacity: 0.52 });
  const mouth = el("path", {
    d: "M-22 28 Q0 46 22 28",
    fill: "none",
    stroke: "#1F2329",
    "stroke-width": 10,
    "stroke-linecap": "round",
  });

  faceG.append(blushLeft, blushRight, eyeLeftG, eyeRightG, mouth);

  const orbCircle = el("circle", {
    cx: 0,
    cy: 0,
    r: 170,
    stroke: "#23252C",
    "stroke-width": 16,
    opacity: 0,
  });

  const progressTrack = el("circle", {
    cx: 0,
    cy: 0,
    r: 286,
    fill: "none",
    stroke: "rgba(148, 163, 184, 0.25)",
    "stroke-width": 16,
    opacity: 0,
  });
  const progressArc = el("circle", {
    cx: 0,
    cy: 0,
    r: 286,
    fill: "none",
    stroke: "#38BDF8",
    "stroke-width": 16,
    "stroke-linecap": "round",
    "stroke-dasharray": "1797",
    "stroke-dashoffset": "1797",
    transform: "rotate(-90)",
    opacity: 0,
  });

  const notifyDot = el("circle", {
    cx: 210,
    cy: -210,
    r: 28,
    fill: "#EF4444",
    stroke: "#FFFFFF",
    "stroke-width": 8,
    opacity: 0,
  });

  const emoteText = el("text", {
    x: 205,
    y: -195,
    "text-anchor": "middle",
    "font-size": 74,
    "font-weight": "700",
    fill: "#F59E0B",
    stroke: "#23252C",
    "stroke-width": 4,
    opacity: 0,
  });

  bodyG.append(
    bottomBun,
    patty,
    cheese,
    lettuce,
    topBun,
    highlight,
    ...sesameNodes,
    faceG,
    orbCircle
  );
  rootG.append(shadow, progressTrack, progressArc, bodyG, notifyDot, emoteText);
  svg.replaceChildren(rootG);

  function syncColors() {
    const c = getPaletteCoreColors(currentPalette);
    topBun.setAttribute("fill", c.bun);
    bottomBun.setAttribute("fill", c.bun);
    lettuce.setAttribute("fill", c.lettuce);
    orbCircle.setAttribute("fill", c.lettuce);
    progressArc.setAttribute("stroke", c.accent);
  }

  function syncFormVisuals() {
    const isOrbOrDot = currentForm === "orb" || currentForm === "dot";
    const fullVisible = !isOrbOrDot;
    const elements = [bottomBun, patty, cheese, lettuce, topBun, highlight, ...sesameNodes, faceG];
    for (const node of elements) {
      node.setAttribute("opacity", fullVisible ? "1" : "0");
    }
    orbCircle.setAttribute("opacity", isOrbOrDot ? "1" : "0");
    orbCircle.setAttribute("r", currentForm === "dot" ? "88" : "165");
    shadow.setAttribute("rx", currentForm === "dot" ? "96" : currentForm === "orb" ? "165" : "250");
    const scale = currentForm === "pip" ? 0.86 : 1;
    bodyG.dataset.baseScale = String(scale);
  }

  function syncMoodFace(now: number, blinking: boolean) {
    const activeMood = now < tempMoodUntil && tempMood ? tempMood : currentMood;
    const isSleeping = activeMood === "sleeping" || activeMood === "powering-down" || activeMood === "drowsy";
    const isChewing = now < munchUntil;

    if (isSleeping || blinking) {
      eyeLeft.setAttribute("opacity", "0");
      eyeRight.setAttribute("opacity", "0");
      pupilLeft.setAttribute("opacity", "0");
      pupilRight.setAttribute("opacity", "0");
      sleepLidLeft.setAttribute("opacity", "1");
      sleepLidRight.setAttribute("opacity", "1");
    } else {
      eyeLeft.setAttribute("opacity", "1");
      eyeRight.setAttribute("opacity", "1");
      pupilLeft.setAttribute("opacity", "1");
      pupilRight.setAttribute("opacity", "1");
      sleepLidLeft.setAttribute("opacity", "0");
      sleepLidRight.setAttribute("opacity", "0");
    }

    if (isChewing) {
      const open = 6 + Math.abs(Math.sin(now * 0.025)) * 14;
      mouth.setAttribute("d", `M-18 26 Q0 ${28 + open} 18 26`);
    } else if (activeMood === "happy" || activeMood === "laughing" || activeMood === "celebrate" || activeMood === "excited") {
      mouth.setAttribute("d", "M-26 24 Q0 52 26 24");
    } else if (activeMood === "angry" || activeMood === "sad" || activeMood === "alerting" || activeMood === "scared") {
      mouth.setAttribute("d", "M-22 38 Q0 22 22 38");
    } else if (isSleeping) {
      mouth.setAttribute("d", "M-10 30 Q0 36 10 30");
    } else {
      mouth.setAttribute("d", "M-20 28 Q0 42 20 28");
    }
  }

  syncColors();
  syncFormVisuals();

  let rafId = 0;
  let lastTs = performance.now();

  function tick(ts: number) {
    if (destroyed) return;
    const dt = Math.min(0.05, Math.max(0.001, (ts - lastTs) / 1000));
    lastTs = ts;

    if (!paused) {
      // Spring physics for hop & spin
      hopVelY += -hopOffsetY * 260 * dt;
      hopVelY *= Math.exp(-10 * dt);
      hopOffsetY += hopVelY * dt;
      if (Math.abs(hopOffsetY) < 0.2 && Math.abs(hopVelY) < 0.5) {
        hopOffsetY = 0;
        hopVelY = 0;
      }

      spinDeg += spinVel * dt;
      spinVel *= Math.exp(-6.5 * dt);
      if (Math.abs(spinVel) < 4 && Math.abs(spinDeg % 360) < 4) {
        spinDeg = 0;
        spinVel = 0;
      }

      wiggleAmp *= Math.exp(-5.5 * dt);
      if (wiggleAmp < 0.2) wiggleAmp = 0;

      // Smooth gaze interpolation
      gazeCurX += (gazeTargetX - gazeCurX) * Math.min(1, dt * 14);
      gazeCurY += (gazeTargetY - gazeCurY) * Math.min(1, dt * 14);
      eyeLeftG.setAttribute("transform", `translate(${(-78 + gazeCurX * 14).toFixed(1)} ${(gazeCurY * 10).toFixed(1)})`);
      eyeRightG.setAttribute("transform", `translate(${(78 + gazeCurX * 14).toFixed(1)} ${(gazeCurY * 10).toFixed(1)})`);

      const breathe = Math.sin(ts * 0.0026);
      const bobY = breathe * 7 + hopOffsetY;
      const sx = (Number(bodyG.dataset.baseScale || "1")) * (1 + breathe * 0.014);
      const sy = (Number(bodyG.dataset.baseScale || "1")) * (1 - breathe * 0.014);
      const dragTilt = dragging ? Math.max(-14, Math.min(14, dragVx * 10)) : 0;
      const wiggleRot = wiggleAmp > 0 ? Math.sin(ts * 0.04) * wiggleAmp : 0;
      const totalRot = dragTilt + wiggleRot + spinDeg;

      bodyG.setAttribute(
        "transform",
        `translate(0 ${bobY.toFixed(2)}) rotate(${totalRot.toFixed(2)}) scale(${sx.toFixed(4)} ${sy.toFixed(4)})`
      );

      const blinkCycle = ts % 4200;
      const blinking = blinkCycle > 4060;
      syncMoodFace(ts, blinking);
    }

    rafId = window.requestAnimationFrame(tick);
  }

  rafId = window.requestAnimationFrame(tick);

  const renderer: PetRenderer = {
    kind: "basic",
    get formKind() {
      return currentForm;
    },
    get paletteId() {
      return currentPalette;
    },
    setMood(name: string) {
      currentMood = name || "idle";
      return true;
    },
    play(name: string, opts?: { hold?: number }) {
      tempMood = name;
      tempMoodUntil = performance.now() + (opts?.hold ?? 1800);
      return true;
    },
    stop(name?: string) {
      if (!name || name === "notifying") {
        notifyDot.setAttribute("opacity", "0");
      }
      if (!name || name === tempMood) {
        tempMood = "";
        tempMoodUntil = 0;
      }
      return true;
    },
    setPalette(id: string) {
      currentPalette = id || "teal";
      syncColors();
    },
    setForm(name: PetForm) {
      currentForm = name;
      syncFormVisuals();
    },
    setPaused(nextPaused: boolean) {
      paused = nextPaused;
    },
    setFollowPointer(enabled: boolean) {
      followPointer = enabled;
      if (!enabled) {
        gazeTargetX = 0;
        gazeTargetY = 0;
      }
    },
    setGazeTarget(target: "pointer" | { x: number; y: number } | null) {
      if (!followPointer || !target || target === "pointer") {
        gazeTargetX = 0;
        gazeTargetY = 0;
        return;
      }
      gazeTargetX = Math.max(-1, Math.min(1, (target.x - 512) / 340));
      gazeTargetY = Math.max(-1, Math.min(1, (target.y - 505) / 260));
    },
    setExternalDrag(active: boolean, vx = 0, vy = 0) {
      dragging = active;
      dragVx = vx;
      dragVy = vy;
      void dragVy;
    },
    setProgress(v: number | null) {
      progressVal = v;
      if (progressVal === null || !Number.isFinite(progressVal)) {
        progressTrack.setAttribute("opacity", "0");
        progressArc.setAttribute("opacity", "0");
        return;
      }
      const clamped = Math.max(0, Math.min(1, progressVal));
      const circumference = 2 * Math.PI * 286;
      progressTrack.setAttribute("opacity", "1");
      progressArc.setAttribute("opacity", "1");
      progressArc.setAttribute("stroke-dashoffset", String(circumference * (1 - clamped)));
    },
    hop(power = 0.6) {
      hopVelY = -520 * Math.max(0.2, Math.min(1.5, power));
    },
    spinOnce(dir = 1) {
      spinVel = (dir >= 0 ? 1 : -1) * 760;
    },
    wiggle() {
      wiggleAmp = 14;
    },
    munch() {
      munchUntil = performance.now() + 900;
    },
    emote(kind: string, opts?: { hold?: number }) {
      const sym = EMOTE_SYMBOL[kind] ?? "✦";
      emoteText.textContent = sym;
      emoteText.setAttribute("opacity", "1");
      if (emoteTimer !== null) window.clearTimeout(emoteTimer);
      emoteTimer = window.setTimeout(() => {
        emoteTimer = null;
        emoteText.setAttribute("opacity", "0");
      }, opts?.hold ?? 1400);
    },
    setNotifyBadge(active: boolean) {
      notifyDot.setAttribute("opacity", active ? "1" : "0");
    },
    triggerAmbientFx() {
      if (currentMood === "idle") {
        wiggleAmp = 8;
      }
    },
    destroy() {
      destroyed = true;
      if (rafId) window.cancelAnimationFrame(rafId);
      if (emoteTimer !== null) window.clearTimeout(emoteTimer);
      svg.replaceChildren();
    },
  };

  return renderer;
};

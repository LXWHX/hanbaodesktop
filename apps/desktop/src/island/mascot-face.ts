export type MascotState =
  | "awake"
  | "curious"
  | "focused"
  | "music"
  | "working"
  | "worried"
  | "dozing";

export type MascotReaction = "happy" | "wink" | "blush";

interface EyePose {
  height: number; // vertical openness (0.6 = line, 6.2 = wide)
  spread: number; // horizontal width factor
  curve: number; // + = happy arch up, - = worried dip
  y: number; // center y offset
  tilt: number; // radians
}

interface DualEyePose {
  left: EyePose;
  right: EyePose;
}

const SVG_NS = "http://www.w3.org/2000/svg";

const BASE_POSES: Record<MascotState, DualEyePose> = {
  awake: {
    left: { height: 4.8, spread: 3.1, curve: 0.2, y: 0, tilt: 0 },
    right: { height: 4.8, spread: 3.1, curve: 0.2, y: 0, tilt: 0 },
  },
  curious: {
    left: { height: 5.8, spread: 3.4, curve: 0.5, y: -0.6, tilt: -0.08 },
    right: { height: 5.0, spread: 3.2, curve: 0.3, y: 0.2, tilt: 0.08 },
  },
  focused: {
    left: { height: 2.9, spread: 3.5, curve: -0.1, y: 0.3, tilt: 0.14 },
    right: { height: 2.9, spread: 3.5, curve: -0.1, y: 0.3, tilt: -0.14 },
  },
  music: {
    left: { height: 2.2, spread: 3.6, curve: 2.3, y: 0.4, tilt: -0.05 },
    right: { height: 2.2, spread: 3.6, curve: 2.3, y: 0.4, tilt: 0.05 },
  },
  working: {
    left: { height: 3.2, spread: 3.4, curve: 0.1, y: 0.1, tilt: 0.12 },
    right: { height: 3.2, spread: 3.4, curve: 0.1, y: 0.1, tilt: -0.12 },
  },
  worried: {
    left: { height: 3.8, spread: 3.2, curve: -1.1, y: 0.5, tilt: -0.26 },
    right: { height: 3.8, spread: 3.2, curve: -1.1, y: 0.5, tilt: 0.26 },
  },
  dozing: {
    left: { height: 0.5, spread: 3.8, curve: -0.4, y: 1.4, tilt: 0.04 },
    right: { height: 0.5, spread: 3.8, curve: -0.4, y: 1.4, tilt: -0.04 },
  },
};

function clonePose(p: DualEyePose): DualEyePose {
  return {
    left: { ...p.left },
    right: { ...p.right },
  };
}

function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

function clamp(v: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, v));
}

function buildEyePath(cx: number, cy: number, eye: EyePose, blinkScale: number): string {
  const h = Math.max(0.45, eye.height * blinkScale);
  const w = eye.spread;
  const curve = eye.curve * (0.4 + 0.6 * blinkScale);

  // When curved strongly (happy / music / dozing), draw an expressive crescent arc.
  if (Math.abs(curve) > 1.2 || h < 1.1) {
    const x0 = cx - w;
    const x1 = cx + w;
    const cpY = cy - curve * 1.4;
    const cos = Math.cos(eye.tilt);
    const sin = Math.sin(eye.tilt);
    const rot = (x: number, y: number) => {
      const dx = x - cx;
      const dy = y - cy;
      return `${(cx + dx * cos - dy * sin).toFixed(2)},${(cy + dx * sin + dy * cos).toFixed(2)}`;
    };
    return `M ${rot(x0, cy)} Q ${rot(cx, cpY)} ${rot(x1, cy)}`;
  }

  // Capsule-like pill eye (vertical stroke rounded cap)
  const halfH = h * 0.5;
  const tiltDx = Math.sin(eye.tilt) * halfH;
  const topX = cx - tiltDx;
  const topY = cy - halfH;
  const botX = cx + tiltDx;
  const botY = cy + halfH;
  return `M ${topX.toFixed(2)},${topY.toFixed(2)} L ${botX.toFixed(2)},${botY.toFixed(2)}`;
}

/**
 * Lightweight procedural mascot face rendered into an SVG element (`viewBox="0 0 32 22"`).
 * Automatically adapts to NASApunk light/console tokens via CSS variables.
 */
export class MascotFace {
  private svg: SVGSVGElement;
  private leftEye: SVGPathElement;
  private rightEye: SVGPathElement;
  private leftCheek: SVGCircleElement;
  private rightCheek: SVGCircleElement;
  private propGroup: SVGGElement;

  private state: MascotState = "awake";
  private reaction: { kind: MascotReaction; until: number } | null = null;
  private current: DualEyePose = clonePose(BASE_POSES.awake);
  private gazeX = 0;
  private gazeY = 0;
  private targetGazeX = 0;
  private targetGazeY = 0;
  private lastGazeUpdateAt = 0;
  private hovered = false;
  private paused = false;

  private rafId: number | null = null;
  private lastTick = 0;
  private blinkPhase = 0; // 0 = open, >0 = blinking timer
  private nextBlinkAt = 0;
  private nextRandomExprAt = 0;

  constructor(svg: SVGSVGElement) {
    this.svg = svg;
    this.svg.setAttribute("viewBox", "0 0 32 22");
    this.svg.innerHTML = "";

    const bgGlow = document.createElementNS(SVG_NS, "rect");
    bgGlow.setAttribute("x", "1");
    bgGlow.setAttribute("y", "1");
    bgGlow.setAttribute("width", "30");
    bgGlow.setAttribute("height", "20");
    bgGlow.setAttribute("rx", "9.5");
    bgGlow.setAttribute("fill", "var(--np-bg-well)");
    bgGlow.setAttribute("stroke", "var(--burger-lettuce)");
    bgGlow.setAttribute("stroke-width", "1.35");

    this.leftCheek = document.createElementNS(SVG_NS, "circle");
    this.leftCheek.setAttribute("cx", "6.8");
    this.leftCheek.setAttribute("cy", "14.5");
    this.leftCheek.setAttribute("r", "2.1");
    this.leftCheek.setAttribute("fill", "var(--np-warn)");
    this.leftCheek.setAttribute("opacity", "0");

    this.rightCheek = document.createElementNS(SVG_NS, "circle");
    this.rightCheek.setAttribute("cx", "25.2");
    this.rightCheek.setAttribute("cy", "14.5");
    this.rightCheek.setAttribute("r", "2.1");
    this.rightCheek.setAttribute("fill", "var(--np-warn)");
    this.rightCheek.setAttribute("opacity", "0");

    this.leftEye = document.createElementNS(SVG_NS, "path");
    this.leftEye.setAttribute("fill", "none");
    this.leftEye.setAttribute("stroke", "var(--np-ink-strong)");
    this.leftEye.setAttribute("stroke-linecap", "round");
    this.leftEye.setAttribute("stroke-linejoin", "round");

    this.rightEye = document.createElementNS(SVG_NS, "path");
    this.rightEye.setAttribute("fill", "none");
    this.rightEye.setAttribute("stroke", "var(--np-ink-strong)");
    this.rightEye.setAttribute("stroke-linecap", "round");
    this.rightEye.setAttribute("stroke-linejoin", "round");

    this.propGroup = document.createElementNS(SVG_NS, "g");

    this.svg.append(
      bgGlow,
      this.leftCheek,
      this.rightCheek,
      this.leftEye,
      this.rightEye,
      this.propGroup
    );

    const now = performance.now();
    this.nextBlinkAt = now + 2600 + Math.random() * 2400;
    this.nextRandomExprAt = now + 18000 + Math.random() * 10000;
    this.startLoop();
  }

  setState(next: MascotState) {
    this.state = next;
  }

  setHovered(hovered: boolean) {
    if (hovered && !this.hovered && !this.reaction && this.state === "awake") {
      // Gentle playful wink/blush occasionally on hover
      if (Math.random() < 0.35) {
        this.react(Math.random() < 0.5 ? "wink" : "blush", 1200);
      }
    }
    this.hovered = hovered;
  }

  setGaze(gx: number, gy: number) {
    this.targetGazeX = clamp(gx, -2.8, 2.8);
    this.targetGazeY = clamp(gy, -1.35, 1.45);
    this.lastGazeUpdateAt = performance.now();
  }

  react(kind: MascotReaction, durationMs = 1700) {
    this.reaction = { kind, until: performance.now() + durationMs };
  }

  setPaused(paused: boolean) {
    this.paused = paused;
    if (!paused && this.rafId === null) {
      this.startLoop();
    }
  }

  destroy() {
    if (this.rafId !== null) {
      window.cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
  }

  private getTargetPose(now: number): DualEyePose {
    if (this.reaction && now < this.reaction.until) {
      if (this.reaction.kind === "happy") {
        return {
          left: { height: 2.0, spread: 3.4, curve: 2.6, y: 0.4, tilt: 0 },
          right: { height: 2.0, spread: 3.4, curve: 2.6, y: 0.4, tilt: 0 },
        };
      }
      if (this.reaction.kind === "wink") {
        return {
          left: { height: 5.0, spread: 3.1, curve: 0.2, y: 0, tilt: 0 },
          right: { height: 0.7, spread: 3.4, curve: 2.1, y: 0.4, tilt: 0.08 },
        };
      }
      if (this.reaction.kind === "blush") {
        return {
          left: { height: 4.1, spread: 3.0, curve: 0.8, y: 0.2, tilt: -0.05 },
          right: { height: 4.1, spread: 3.0, curve: 0.8, y: 0.2, tilt: 0.05 },
        };
      }
    } else if (this.reaction && now >= this.reaction.until) {
      this.reaction = null;
    }

    const effective: MascotState =
      this.hovered && this.state === "awake" ? "curious" : this.state;
    return BASE_POSES[effective];
  }

  private renderProps(now: number, effectiveState: MascotState) {
    const activeReaction = this.reaction && now < this.reaction.until ? this.reaction.kind : null;
    if (activeReaction === "happy") {
      const pulse = 0.55 + 0.45 * Math.sin(now * 0.012);
      this.propGroup.innerHTML = `
        <path d="M4.5 5.5 L5.5 3.5 L6.5 5.5 L8.5 6.5 L6.5 7.5 L5.5 9.5 L4.5 7.5 L2.5 6.5 Z" fill="var(--np-accent)" opacity="${pulse.toFixed(2)}"/>
        <circle cx="27" cy="5.5" r="1.3" fill="var(--np-accent-2)" opacity="${pulse.toFixed(2)}"/>
      `;
      return;
    }

    if (effectiveState === "music") {
      const dy = Math.sin(now * 0.008) * 1.1;
      this.propGroup.innerHTML = `
        <g transform="translate(24.5 ${(4.8 + dy).toFixed(2)})" fill="none" stroke="var(--np-accent)" stroke-width="1.25" stroke-linecap="round">
          <path d="M2 5 V0.8 L5.2 0"/>
          <circle cx="1.2" cy="5.2" r="1.0" fill="var(--np-accent)"/>
        </g>
      `;
      return;
    }

    if (effectiveState === "worried") {
      const blink = 0.6 + 0.4 * Math.sin(now * 0.01);
      this.propGroup.innerHTML = `
        <g opacity="${blink.toFixed(2)}">
          <line x1="27.2" y1="4.2" x2="27.2" y2="8.2" stroke="var(--np-warn)" stroke-width="1.6" stroke-linecap="round"/>
          <circle cx="27.2" cy="10.4" r="0.9" fill="var(--np-warn)"/>
        </g>
      `;
      return;
    }

    if (effectiveState === "dozing") {
      const lift = ((now * 0.004) % 3.2);
      const op = 1 - lift / 3.2;
      this.propGroup.innerHTML = `
        <text x="24.2" y="${(8.2 - lift).toFixed(2)}" font-family="var(--font-mono)" font-size="5.5" font-weight="700" fill="var(--np-ink-muted)" opacity="${op.toFixed(2)}">z</text>
      `;
      return;
    }

    if (effectiveState === "focused" || effectiveState === "working") {
      const pulse = 0.45 + 0.55 * Math.abs(Math.sin(now * 0.005));
      this.propGroup.innerHTML = `
        <circle cx="27.2" cy="5.4" r="1.4" fill="var(--np-accent)" opacity="${pulse.toFixed(2)}"/>
      `;
      return;
    }

    if (this.propGroup.childNodes.length > 0) {
      this.propGroup.innerHTML = "";
    }
  }

  private startLoop() {
    this.lastTick = performance.now();
    const tick = (now: number) => {
      if (this.paused) {
        this.rafId = null;
        return;
      }

      const dt = Math.min(0.05, Math.max(0.001, (now - this.lastTick) / 1000));
      this.lastTick = now;

      // Occasional idle expression in awake state
      if (
        this.state === "awake" &&
        !this.hovered &&
        !this.reaction &&
        now >= this.nextRandomExprAt
      ) {
        this.nextRandomExprAt = now + 22000 + Math.random() * 11000;
        this.react(Math.random() < 0.6 ? "wink" : "blush", 1350);
      }

      // Natural blink every ~4.5-6.5s unless sleeping or singing
      if (
        this.state !== "dozing" &&
        this.state !== "music" &&
        (!this.reaction || this.reaction.kind === "blush")
      ) {
        if (this.blinkPhase <= 0 && now >= this.nextBlinkAt) {
          this.blinkPhase = 0.18;
          this.nextBlinkAt = now + 4200 + Math.random() * 2400;
        }
      }
      if (this.blinkPhase > 0) {
        this.blinkPhase = Math.max(0, this.blinkPhase - dt);
      }

      const blinkScale =
        this.blinkPhase > 0 ? Math.abs((this.blinkPhase / 0.18) * 2 - 1) : 1;

      const target = this.getTargetPose(now);
      const rate = 1 - Math.exp(-14 * dt);

      (["left", "right"] as const).forEach((side) => {
        this.current[side].height = lerp(this.current[side].height, target[side].height, rate);
        this.current[side].spread = lerp(this.current[side].spread, target[side].spread, rate);
        this.current[side].curve = lerp(this.current[side].curve, target[side].curve, rate);
        this.current[side].y = lerp(this.current[side].y, target[side].y, rate);
        this.current[side].tilt = lerp(this.current[side].tilt, target[side].tilt, rate);
      });

      const gazeFactor =
        this.state === "dozing" || this.state === "music"
          ? 0
          : this.state === "focused"
            ? 0.25
            : 1;
      const gazeActive = this.hovered || now - this.lastGazeUpdateAt < 4000;
      const idleWanderX =
        !gazeActive && this.state === "awake" ? Math.sin(now * 0.0011) * 0.85 : 0;
      const gxTarget = gazeActive ? this.targetGazeX : idleWanderX;
      const gyTarget = gazeActive ? this.targetGazeY : 0;

      this.gazeX = lerp(this.gazeX, gxTarget * gazeFactor, rate);
      this.gazeY = lerp(this.gazeY, gyTarget * gazeFactor, rate);

      const leftCx = 10.6 + this.gazeX;
      const rightCx = 21.4 + this.gazeX;
      const leftCy = 11.2 + this.current.left.y + this.gazeY;
      const rightCy = 11.2 + this.current.right.y + this.gazeY;

      const isCurved =
        Math.abs(this.current.left.curve) > 1.2 || this.current.left.height < 1.1;
      this.leftEye.setAttribute(
        "stroke-width",
        isCurved ? "1.8" : "2.7"
      );
      const isRightCurved =
        Math.abs(this.current.right.curve) > 1.2 || this.current.right.height < 1.1;
      this.rightEye.setAttribute(
        "stroke-width",
        isRightCurved ? "1.8" : "2.7"
      );

      this.leftEye.setAttribute(
        "d",
        buildEyePath(leftCx, leftCy, this.current.left, blinkScale)
      );
      this.rightEye.setAttribute(
        "d",
        buildEyePath(rightCx, rightCy, this.current.right, blinkScale)
      );

      const showBlush =
        this.reaction?.kind === "blush" || this.reaction?.kind === "happy";
      const blushOp = showBlush ? "0.45" : "0";
      this.leftCheek.setAttribute("opacity", blushOp);
      this.rightCheek.setAttribute("opacity", blushOp);

      const effectiveState: MascotState =
        this.hovered && this.state === "awake" ? "curious" : this.state;
      this.renderProps(now, effectiveState);

      this.rafId = window.requestAnimationFrame(tick);
    };
    this.rafId = window.requestAnimationFrame(tick);
  }
}

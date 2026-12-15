/* L3 — hamburger body dynamics.
   The Grok engine stays the driver for eyes, overlay, particles, zoom and the
   replica shrink; this file owns everything the burger body does to itself:
   springs, the 22 pose prototypes, pose blending, hop physics, tricks, drag and
   pointer lean. Ported from burger-motion-pre-1to1-2026-12-01/src/character.js.

   body.step() is called from character._update BEFORE the engine paints; it
   returns a single frame object that character mirrors back into the engine
   (spin/tx/ty/squash .x) and turns into the shared root transform. `turn` is a
   face-longitude channel (phi = yaw + turn), NOT a root rotation: the root only
   carries spin + trickRoll. */
(function (g) {
  const M = g.BURGER_MATH;
  const T = g.BURGER_TABLES;
  const P = g.BURGER_BODY_POSE;
  const TR = g.BURGER_TRICKS;
  const { clamp, lerp, rand, spring, stepSpring, smoothstep } = M;
  const G = T.GEO;
  const TAU = Math.PI * 2;

  class BodyDynamics {
    constructor(opts = {}) {
      this.reduce = !!opts.reduce;
      this.groundY = opts.groundY ?? G.groundY;
      this.cx = opts.cx ?? G.cx;

      /* springs (old character.js body subset) */
      this.spin = spring(0);
      this.tx = spring(0);
      this.ty = spring(0);
      this.squash = spring(1);
      this.headY = spring(0);
      this.yaw = spring(0);
      this.pitch = spring(0);
      this.turn = spring(0);
      this.scaleS = spring(1);
      this.alphaS = spring(1);
      this.lx = spring(1);
      this.ly = spring(1);
      this.wob = spring(0);
      this.dragX = spring(0);
      this.dragY = spring(0);

      /* plain fields */
      this.stretch = 0;
      this.stretchTilt = 0;
      this.stretchGain = 1;
      this.stretchAngle = -Math.PI / 2;
      this.wobAngle = -Math.PI / 2;
      this.leanX = 0;
      this.leanY = 0;
      this.squashPulse = 0;
      this.turnOffset = 0;
      this.jumpY = 0;
      this.jumpV = 0;
      this.hopAt = 0;
      this.hopPower = 1;
      this.launchPower = 0;
      this.landImpact = 0;
      this.poseSpin = 0;
      this.poseHead = 0;

      this.trick = null;
      this.trickRoll = 0;
      this.trickSwayX = 0;
      this.trickBobY = 0;
      this.trickLidMul = 1;
      this.trickWide = 1;
      this.trickGaze = { x: 0, y: 0 };

      this.state = "idle";
      this.stateAt = 0;
      this.ctx = {
        nodAt: 0,
        nodEnd: 0,
        drag: { angle: 0, vel: 0, vx: 0, vy: 0, dx: 0, dy: 0, desktop: false },
      };
      this._dragStretchTarget = 0;
      this._lastDragVx = 0;
      this._lastDragVy = 0;
      this.lastPose = null;
      this.fromPose = null;
      this.blendAt = 0;
      this.blendDur = 440;

      this.frame = this._frameFor(null, 0, 0, 0);
    }

    /* ------------------------------ state ------------------------------ */

    setState(id, meta, now, opts = {}) {
      const changed = id !== this.state;
      this.state = id;
      this.stateAt = now;
      if (changed && this.lastPose && !opts.immediate) {
        this.fromPose = { ...this.lastPose };
        this.blendAt = now;
        this.blendDur = opts.blend ?? 440;
        this.squash.v -= 0.22;
        this.lx.v += 0.1;
        this.ly.v -= 0.12;
      } else if (opts.immediate) {
        this.fromPose = null;
      }
      this.ctx.nodAt = now + rand(700, 1600);
      this.ctx.nodEnd = 0;
      void meta;
    }

    shift(delta) {
      if (!delta || delta <= 0) return;
      if (this.stateAt) this.stateAt += delta;
      if (this.blendAt) this.blendAt += delta;
      if (this.hopAt) this.hopAt += delta;
      if (this.ctx.nodAt) this.ctx.nodAt += delta;
      if (this.ctx.nodEnd) this.ctx.nodEnd += delta;
      if (this.trick && this.trick.at) this.trick.at += delta;
    }

    /* ----------------------------- actions ----------------------------- */

    hop(power = 1, gesture = null) {
      if (this.reduce || this.jumpY < -2) return;
      const now = performance.now();
      const gx = gesture || TR.rollHop(power);
      const p = gx.power;
      this.stretchGain = gx.gain;
      this.stretchTilt = gx.tilt;
      this.wobAngle = -Math.PI / 2 + gx.tilt * 0.8;
      this.wob.v -= rand(0.32, 0.62) * p;
      this.hopAt = now + 65;
      this.hopPower = p;
      this.squashPulse = -0.09 * p;
      this.spin.v += gx.sway * rand(0.8, 2.2);
    }

    spinOnce(dir = 1, gesture = null) {
      const gx = gesture || TR.rollSpin();
      const d = gx.dir || dir;
      if (this.reduce) return { variant: gx.variant || "plain", dir: d };
      if ((gx.variant || "plain") === "plain") {
        this.turnOffset += TAU * (d >= 0 ? 1 : -1);
        this.lx.v += 0.4;
        this.ly.v -= 0.5;
      } else {
        this.trick = TR.startTrick(this, gx.variant, d, gx);
        this.lx.v += 0.4;
        this.ly.v -= 0.5;
      }
      return { variant: gx.variant || "plain", dir: d };
    }

    wiggle(gesture = null) {
      if (this.reduce) return;
      const gx = gesture || TR.rollWiggle();
      const s = gx.dir;
      const power = gx.power;
      this.spin.v += s * rand(30, 52) * (0.75 + 0.25 * power);
      this.lx.v += rand(0.3, 0.6) * power;
      this.ly.v -= rand(0.35, 0.75) * power;
      this.headY.v -= rand(7, 16) * power;
      this.wobAngle = -Math.PI / 2 + s * rand(0.2, 0.66);
      this.wob.v += rand(1.4, 2.4) * power;
    }

    drag(d = {}) {
      const vx = clamp(d.vx ?? d.vel ?? 0, -1.8, 1.8);
      const vy = clamp(d.vy ?? 0, -1.8, 1.8);
      const spd = Math.hypot(vx, vy);
      this.ctx.drag.desktop = !!d.desktop;
      this.ctx.drag.angle = clamp(d.angle ?? 0, -24, 24);
      this.ctx.drag.vel = vx;
      this.ctx.drag.vx = vx;
      this.ctx.drag.vy = vy;
      this.ctx.drag.dx = clamp(d.dx ?? 0, -140, 140);
      this.ctx.drag.dy = clamp(d.dy ?? 0, -110, 110);
      if (d.desktop) {
        // Desktop pet window tracks cursor 1:1, so body uses bounded inertia lag & directional stretch.
        this.dragX.t = clamp(-vx * 24, -36, 36);
        this.dragY.t = clamp(-vy * 20, -30, 30);
        if (spd > 0.06) {
          this.stretchAngle = Math.atan2(vy, vx);
          this._dragStretchTarget = clamp(spd * 0.11, 0, 0.15);
        } else {
          this._dragStretchTarget = 0;
        }
        const dvx = vx - this._lastDragVx;
        const dvy = vy - this._lastDragVy;
        const accel = Math.hypot(dvx, dvy);
        if (accel > 0.18) {
          this.lx.v += clamp(Math.abs(dvx) * 0.45, 0, 0.38);
          this.ly.v -= clamp(Math.abs(dvy) * 0.45, 0, 0.38);
          this.headY.v -= clamp(dvy * 14, -14, 14);
        }
        this._lastDragVx = vx;
        this._lastDragVy = vy;
      } else {
        this.dragX.t = this.ctx.drag.dx;
        this.dragY.t = this.ctx.drag.dy;
        this._dragStretchTarget = clamp(spd * 0.08, 0, 0.11);
        if (spd > 0.06) this.stretchAngle = Math.atan2(vy, vx);
      }
    }

    dragMotion(vx = 0, vy = 0) {
      this.drag({ vx, vy, desktop: true });
    }

    releaseDrag() {
      const lastSpd = Math.hypot(this._lastDragVx || 0, this._lastDragVy || 0);
      if (lastSpd > 0.08) {
        this.wobAngle = Math.atan2(this._lastDragVy, this._lastDragVx);
        this.wob.v += clamp(lastSpd * 1.15, 0.3, 1.3);
      }
      this.squash.v -= 0.35;
      this.lx.v += 0.32;
      this.ly.v -= 0.38;
      this.dragX.t = 0;
      this.dragY.t = 0;
      this._dragStretchTarget = 0;
      this._lastDragVx = 0;
      this._lastDragVy = 0;
      this.ctx.drag.angle = 0;
      this.ctx.drag.vel = 0;
      this.ctx.drag.vx = 0;
      this.ctx.drag.vy = 0;
      this.ctx.drag.dx = 0;
      this.ctx.drag.dy = 0;
    }

    /* ------------------------------ step ------------------------------- */

    step(now, dt, env = {}) {
      const t = env.t ?? 0;
      const top = clamp(env.top ?? 0, 0, 1);
      const dtState = (now - this.stateAt) / 1000;
      const pointer = env.pointer || { x: 0, y: 0, at: -1e9 };
      const pActive = !this.reduce && !!env.followPointer && now - pointer.at < 2600;

      /* crouch -> launch */
      let launch = 0;
      if (this.hopAt && now >= this.hopAt) {
        this.hopAt = 0;
        launch = this.hopPower;
        TR.launch(this, this.hopPower);
        this.wob.x = 0;
        this.wob.v = 0;
        this.stretchAngle = -Math.PI / 2 + this.stretchTilt;
        this.headY.v += 12;
        this.lx.v -= 0.2;
        this.ly.v += 0.25;
      }

      /* ballistic jump + landing (spring kicks happen inside) */
      let land = 0;
      TR.stepJump(this, dt, (impact) => {
        land = impact;
        this._land(impact);
      });

      const isDragging = this.state === "dragging";
      if (isDragging && Math.abs(this.jumpV) < 1 && this.jumpY >= -0.5) {
        this.stretch += (this._dragStretchTarget - this.stretch) * Math.min(1, dt * 16);
      } else {
        const rising = this.jumpV < 0;
        const stretchBase = rising ? -Math.PI / 2 : Math.PI / 2;
        const stretchAim = stretchBase + this.stretchTilt * (rising ? 1 : -0.55);
        this.stretchAngle += (stretchAim - this.stretchAngle) * Math.min(1, dt * 16);
        const stretchTarget = clamp(Math.abs(this.jumpV) / 6200, 0, 0.125) * this.stretchGain;
        this.stretch += (stretchTarget - this.stretch) * Math.min(1, dt * 22);
      }
      this.squashPulse *= Math.exp(-dt * 6.5);
      this.wob.t = 0;

      /* pose + cross-blend */
      let pose = P.applyPose(this.state, t, dtState, now, this.ctx);
      if (this.fromPose) {
        const k = smoothstep((now - this.blendAt) / Math.max(1, this.blendDur));
        if (k >= 1) this.fromPose = null;
        else pose = P.blendPose(this.fromPose, pose, k);
      }
      if (this.trick) {
        pose.spin *= 0.22;
        pose.tx *= 0.5;
        pose.ty *= 0.3;
        pose.head *= 0.4;
        pose.squash = 1 + (pose.squash - 1) * 0.4;
      }
      if (this.reduce) pose = P.base();
      this.lastPose = pose;
      this.poseSpin = pose.spin;
      this.poseHead = pose.head || 0;

      /* pointer lean (suppressed during drag so grab point never overrides movement direction) */
      const leanActive = pActive && !isDragging;
      const leanTX = leanActive ? pointer.x * 13 : 0;
      const leanTY = leanActive ? pointer.y * 8 : 0;
      this.leanX += (leanTX - this.leanX) * Math.min(1, dt * 6.5);
      this.leanY += (leanTY - this.leanY) * Math.min(1, dt * 6.5);

      const em = clamp(env.emphasis ?? 0, 0, 1);
      this.yaw.t = (leanActive ? pointer.x * 0.34 : (pose.faceYaw || 0)) * (this.trick ? 0.3 : 1) * (1 - em * 0.6);
      this.pitch.t = leanActive ? -pointer.y * 0.2 : (pose.facePitch || 0);

      this.spin.t = pose.spin;
      this.tx.t = pose.tx + em * 6;
      this.ty.t = pose.ty;
      this.squash.t = pose.squash * (1 + this.squashPulse);
      this.scaleS.t = pose.scale ?? 1;
      this.alphaS.t = pose.alpha ?? 1;

      this.lx.t = 1 + Math.sin(t * 1.3) * 0.0035;
      this.ly.t = 1 - Math.sin(t * 1.3) * 0.003;
      this.headY.t = 0;

      stepSpring(this.spin, 5.0, 0.62, dt);
      stepSpring(this.tx, 6.0, 0.72, dt);
      stepSpring(this.ty, 6.0, 0.72, dt);
      stepSpring(this.squash, 9.5, 0.46, dt);
      stepSpring(this.scaleS, 6.0, 0.75, dt);
      stepSpring(this.alphaS, 6.0, 0.8, dt);
      stepSpring(this.lx, 4.2, 0.26, dt);
      stepSpring(this.ly, 4.6, 0.24, dt);
      stepSpring(this.headY, 4.6, 0.4, dt);
      stepSpring(this.wob, 10.5, 0.3, dt);
      stepSpring(this.yaw, 6.0, 0.72, dt);
      stepSpring(this.pitch, 6.0, 0.72, dt);
      stepSpring(this.dragX, 5.4, 0.7, dt);
      stepSpring(this.dragY, 5.4, 0.7, dt);

      /* trick turn channel (open loop, written straight into x) */
      if (this.trick) {
        const r = TR.evalTrick(this.trick, now);
        if (r.wantHop) this.hop(0.92, this.trick.hopG);
        const prev = this.turn.x;
        this.turn.x = r.done ? r.end : r.turn;
        this.turn.v = r.done ? 0 : (this.turn.x - prev) / dt;
        if (r.done) {
          this.turnOffset = r.end;
          this.trick = null;
          this.trickRoll = 0;
          this.trickSwayX = 0;
          this.trickBobY = 0;
          this.trickLidMul = 1;
          this.trickWide = 1;
          this.trickGaze.x = 0;
          this.trickGaze.y = 0;
        } else {
          this.trickRoll = r.roll;
          this.trickSwayX = r.swayX;
          this.trickBobY = r.bobY;
          this.trickLidMul = r.lidMul;
          this.trickWide = r.wide;
          this.trickGaze.x = r.gazeX;
          this.trickGaze.y = r.gazeY;
        }
      } else {
        this.turn.t = this.turnOffset;
        stepSpring(this.turn, 5.4, 1.02, dt);
      }

      this.launchPower = launch;
      this.landImpact = land;
      this.frame = this._frameFor(pose, top, launch, land);
      return this.frame;
    }

    _land(impact) {
      const k = clamp(impact / 1400, 0.2, 1);
      this.squashPulse = -0.21 * k;
      this.squash.v -= 0.45 * k;
      this.lx.v += 0.55 * k;
      this.ly.v -= 0.7 * k;
      this.headY.v -= 26 * k;
      this.wobAngle = -Math.PI / 2 + clamp(this.stretchTilt * 0.8 + rand(-0.1, 0.1), -0.95, 0.95);
      this.wob.v += rand(0.9, 1.7) * k;
      this.spin.v += (this.stretchTilt >= 0 ? 1 : -1) * rand(1.5, 4.5) * k;
      // hard landings get a small rebound (old character.js _land)
      if (impact > 780) {
        this.jumpV = -impact * 0.1;
        this.jumpY = -0.5;
      }
    }

    /* ----------------------------- compose ----------------------------- */

    _frameFor(pose, top, launch, land) {
      const p = pose || P.base();
      /* old _render: squash/stretch/wob matrix straight from character.js */
      const sq = clamp(this.squash.x, 0.6, 1.5);
      // old body rig: `turn` bends the face around the bun, not the whole root
      const phi = this.yaw.x + this.turn.x;
      const kRaw = this.stretch + this.wob.x;
      const k = clamp(kRaw, -0.19, 0.26);
      const kScale = Math.abs(kRaw) > 1e-6 ? k / kRaw : 1;
      const ax = Math.cos(this.stretchAngle);
      const ay = Math.sin(this.stretchAngle);
      const wx = Math.cos(this.wobAngle);
      const wy = Math.sin(this.wobAngle);
      const kf = this.stretch * kScale;
      const kw = this.wob.x * kScale;
      const flat = 1 - 0.45 * k;
      const sinPhi = Math.sin(phi);
      const narrow = 1 - 0.22 * Math.abs(sinPhi);
      const a11 = sq * narrow * (flat + 1.45 * (kf * ax * ax + kw * wx * wx));
      const a22 = sq * (1 + 0.05 * (1 - narrow)) * (flat + 1.45 * (kf * ay * ay + kw * wy * wy));
      const a12 = sq * 1.45 * (kf * ax * ay + kw * wx * wy);

      /* top view: disc has no floor/front, so the matrix folds to a pulse */
      const lift = clamp(-this.jumpY / 640, 0, 1);
      const uni = (a11 + a22) / 2;
      const m11 = lerp(a11, uni, top);
      const m22 = lerp(a22, uni, top);
      const m12 = a12 * (1 - top);
      const spinY = lerp(552, 505, top);
      const pivotY = lerp(this.groundY, 505, top);

      const scale = clamp(this.scaleS.x, 0.2, 1.4) * (1 + 0.5 * lift * top);
      const alpha = clamp(this.alphaS.x, 0.05, 1);
      const tx = this.tx.x + this.leanX + this.trickSwayX + this.dragX.x;
      const ty = this.ty.x + this.leanY + (this.jumpY + this.trickBobY) * (1 - top) + this.dragY.x;
      /* the root only spins + trick-rolls; `turn` rides the face longitude above */
      const rot = this.spin.x + this.trickRoll;

      return {
        pose: p,
        spin: this.spin.x,
        tx,
        ty,
        squash: this.squash.x,
        rot,
        scale,
        alpha,
        m11,
        m12,
        m22,
        pivotY,
        spinY,
        top,
        jumpY: this.jumpY,
        jumpV: this.jumpV,
        // face channels for art.paint (orbit) and the Grok eye ring
        phi,
        pitch: this.pitch.x,
        trickGaze: { ...this.trickGaze },
        turn: this.turn.x,
        turnV: this.turn.v,
        headY: this.headY.x,
        leanX: this.leanX,
        leanY: this.leanY,
        lx: this.lx.x,
        ly: this.ly.x,
        lyV: this.ly.v,
        amp: 1.5 + clamp(Math.abs(this.ly.v) * 0.7, 0, 6) + clamp(Math.abs(this.turn.v) * 2.2, 0, 5),
        leafPhi: phi,
        sinPhi,
        lift,
        poseSpin: this.poseSpin,
        poseHead: this.poseHead,
        trickRoll: this.trickRoll,
        trickSwayX: this.trickSwayX,
        trickBobY: this.trickBobY,
        trickLidMul: this.trickLidMul,
        trickWide: this.trickWide,
        launched: launch,
        landImpact: land,
      };
    }

    snapshot() {
      const f = this.frame;
      return {
        spin: f.spin,
        tx: f.tx,
        ty: f.ty,
        squash: f.squash,
        jumpY: f.jumpY,
        jumpV: f.jumpV,
        turn: f.turn,
        top: f.top,
        pivotY: f.pivotY,
        spinY: f.spinY,
        scale: f.scale,
        m11: f.m11,
        m12: f.m12,
        m22: f.m22,
      };
    }
  }

  g.BURGER_BODY_DYNAMICS = { BodyDynamics };
})(window);
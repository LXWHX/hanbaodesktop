/* L2 — GrokEngine: the animation driver vendored from grok-icon-study-main
   (replica/src/character.js, symbols $_t / sd). All timing, springs, pose,
   eyes, overlay and trick behaviour is copied unchanged; only the body paint
   is handed to a `skin` (the burger art), because the burger keeps its own
   silhouette and colours.

   Skin contract:
     svg                    the outer <svg>
     shape                  synthetic shape in Grok native units:
                            { path, face, top, bottom, radius, beltRadius, tiltScale }
     faceTune               optional FACE_TUNE override
     uniformEyes            boolean (default true)
     eyeTopology            boolean (false for the burger: flat face)
     eyeScaleProp           number
     pose, poseHome         pose objects (identity for the burger)
     eyeEls                 [path, path] living under the Grok bridge
     badgeEl                <circle> living under the Grok bridge
     attachOverlay(fx)      append fx layers into the Grok bridge
     paintBody(ctx)         draw the burger body for this frame
     setViewBox(zoom)       camera zoom (viewBox around the disc)
     setEyePose(transform)  apply the body pose transform to the eye group

   Optional skin hooks (all neutral by default — the vendored replica runs the
   flat-face path unchanged):
     faceTurn()             longitude used by the eye turn projection (null = off)
     facePitch()            pitch for the eye parallax / squash (default 0)
     faceRing()             closed polygon (Grok units) the eyes wrap around;
                            only requested when faceTurn() is non-null
     faceDepth              groove depth for the pitch parallax (Grok units)
     gazeScale              multiplier on the scheduled gaze fed to paintEyes
     notifyEyePush          multiplier on the vendored badge look-away eye kick
                            (default 1; burger sets 0 to keep the face anchored)
     eyeSizes(state)        per-eye size multipliers (burger-only, see below)
     particleSpin()         rotation (radians) fed to the ribbon emitter; null
                            keeps the vendored spin/spinTurn/ovSpin choice
     repeatCelebrate        false = celebrate's spinWild fires once instead of
                            every 6.2 s (default true, replica unchanged)
*/
(function (g) {
  const M = g.GROK_MATH;
  const T = g.GROK_TABLES;
  const { applyPose, nextGaze } = g.GROK_POSE;
  const TR = g.GROK_TRICKS;
  const EY = g.GROK_EYES;
  const FX = g.GROK_FX;
  const {
    spring, stepSpring, springSteps, clamp, rand, sign, K2, Dke, lerpPoly, relRot, mapPointer, Rn,
  } = M;
  const {
    GROUPS, EYE_PLAYLIST, EYE_HOLD_MS, BLINK_MS,
    ONBOARDING, ONBOARDING_MS, onboardMood,
    SPRINGS, FACE_TUNE, UNIFORM_EYES,
    V_T, B_T, WINK_STATES, overlayViewZoom,
    VIEW_HALF, VIEW_MID,
  } = T;

  const Re = g.GROK_GEO.Re;

  class GrokEngine {
    constructor(svg, skin, opts = {}) {
      this.svg = svg;
      this.skin = skin;
      this.state = opts.state || "idle";
      this.reduceMotion = opts.reduceMotion ?? (typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches);
      this.followPointer = !!opts.followPointer;
      this.gazeTarget = opts.gazeTarget || null;
      this.paused = !!opts.paused;
      this.onChange = opts.onChange || (() => {});
      this.onUpdate = opts.onUpdate || null;
      this.onFrame = opts.onFrame || null;
      this.faceTune = skin.faceTune ?? FACE_TUNE;
      this.badgeColor = skin.badgeColor || "var(--stage-accent2, var(--let2))";
      this.pose = { ...(skin.pose || { turn: 0, tilt: 0, roll: 0, scale: 1 }) };
      this.poseHome = skin.poseHome || { turn: 0, tilt: 0, roll: 0 };
      this.uniformEyes = skin.uniformEyes ?? UNIFORM_EYES;
      this.eyeTopology = skin.eyeTopology ?? false;
      this.eyeScaleProp = skin.eyeScaleProp ?? 1;
      this.emphasis = false;

      this.spin = spring(0);
      this.tx = spring(0);
      this.ty = spring(0);
      this.squash = spring(1);
      this.blink = spring(1);
      this.eyeScale = spring(1);
      this.gazeX = spring(0);
      this.gazeY = spring(0);
      this.eyeMorph = spring(1);
      this.overlay = spring(0);
      this.overlayMix = spring(1);
      this.notify = spring(0);
      this.humDots = spring(0);
      this.shapeSpring = spring(1);
      this.overlayTurn = spring(0);
      this.emphasisBlend = 0;

      this.eyeFrom = 0;
      this.eyeTo = 0;
      this.eyeStiffness = 7;
      this.eyeIdx = 0;
      this._fromPolys = null;

      this.t0 = performance.now();
      this.stateAt = this.t0;
      this.last = this.t0;
      this.eyeUntil = this.t0 + rand(...EYE_HOLD_MS.idle);
      this.blinkUntil = this.t0 + rand(1500, 7000);
      this.gazeUntil = this.t0 + 800;
      this.blinkQueue = [];
      this.winkAt = -1e9;
      this.winkEye = 0;
      this.winkUntil = this.t0 + rand(3000, 8000);
      this.spinTurn = null;
      this.trick = null;
      this.hopAt = -1;
      this.trickAt = this.t0 + rand(2500, 5000);
      this.trickCycle = Math.floor(rand(0, 5));
      this.wildWide = false;
      this.ovSpin = 0;
      this.ovTurnAcc = 0;
      this.ovOn = false;
      this.ovTurnDir = 1;
      this.pointer = { x: 0, y: 0, tx: 0, ty: 0 };
      this.pointerRaw = null;
      this.rectCache = null;
      this.rectAt = -1e9;
      this.prevShape = "blob";
      this.ctx = this._freshCtx(this.t0);
      this.ovKind = null;
      this.ovPrev = null;
      this.ovTarget = null;
      this.ovRest = false;
      this.ovRestAt = 0;
      this.pxW = 190;
      this.pxAt = 0;
      this.partScale = 1;
      this.celebrateAt = -1;
      this.extras = { turn: null, Kr: 0, yi: 0, ki: 0, Yr: 0, Zr: 0, wi: 0, hop: 0 };

      this.eyeEls = skin.eyeEls;
      this.badge = skin.badgeEl;
      this.fx = new FX.OverlayLayer();
      this.fx.circlePath = FX.circlePathOf(Re);
      this.fx.pencilPath = FX.capsule(30, 88, Re);
      this.fx.bangPath = FX.taper(30, 17, 96, Re);
      skin.attachOverlay(this.fx);
      this.particles = FX.createParticles({
        back: this.fx.back,
        front: this.fx.front,
        idPrefix: this.fx.uid,
        getRadius: () => {
          let je = skin.shape.beltRadius ?? Re;
          if (this.state === "loading") je += (52 - je) * clamp(this.overlay.x, 0, 1);
          return je;
        },
        // burger skin supplies a silhouette-shaped ring for bursts (null =
        // replica's disc ring)
        getBurstSpawn: () => skin.shape.burstSpawn ?? null,
        // burger skin hands over its own palette; null keeps the vendored
        // module defaults. Per-instance so mixed-palette pages never cross-talk.
        colors: skin.fxColors ?? null,
      });

      this.setState(this.state, { resetEyes: true });
      this._bindPointer();
      this._paint(this.t0);
      this._raf = requestAnimationFrame((t) => this._tick(t));
    }

    destroy() {
      // The flag must be set *before* cancelling: destroy() can be called from
      // inside a frame (e.g. an onState callback that unmounts the character),
      // in which case `_raf` names the frame already executing. Without the
      // flag the tail of `_tick` schedules a new frame and the engine keeps
      // running forever on a detached skin.
      this.destroyed = true;
      cancelAnimationFrame(this._raf);
      this._raf = 0;
      this._unbindPointer();
      this.particles?.clear();
    }

    _freshCtx(now) {
      return {
        nodUntil: now + 1800,
        nodEnd: 0,
        angryShakeUntil: 0,
        impulseAt: now + rand(500, 1200),
        tyKick: 0,
        spinKick: 0,
        forceSleepEye: false,
        wakeEye: null,
        wakeBlink: false,
        wakingBlinked: false,
        slumpAt: 0,
        stAt: now + rand(6000, 10000),
        wantPn: null,
        wantBlink: false,
        dragCycle: -1,
        notifyPop: false,
        wantBurst: null,
        wakingBurst: false,
      };
    }

    setPaused(v) {
      this.paused = !!v;
      if (!v) this.last = performance.now();
    }

    setEmphasis(v) {
      this.emphasis = !!v;
    }

    setFollowPointer(v) {
      this.followPointer = !!v;
      if (!v) {
        this.pointerRaw = null;
        this.gazeTarget = null;
      }
    }

    setGazeTarget(pt) {
      this.gazeTarget = pt;
    }

    setState(name, { resetEyes = false, at = performance.now() } = {}) {
      if (!EYE_PLAYLIST[name]) return false;
      this.state = name;
      this.stateAt = at;
      const list = EYE_PLAYLIST[name];
      this.eyeIdx = 0;
      if (resetEyes) {
        this.eyeFrom = list[0];
        this.eyeTo = list[0];
        this._fromPolys = null;
        this.eyeMorph.x = 1;
        this.eyeMorph.t = 1;
        this.eyeMorph.v = 0;
      } else if (name !== "sleeping" && name !== "waking") {
        this._morphEyes(list[0], name === "excited" ? 10 : 8);
      }
      this.eyeUntil = this.stateAt + rand(...EYE_HOLD_MS[name]);
      const blink = BLINK_MS[name];
      this.blinkUntil = blink ? this.stateAt + rand(1500, 7000) : Infinity;
      this.gazeUntil = this.stateAt + rand(500, 1400);
      this.winkUntil = this.stateAt + rand(3000, 8000);
      this.ctx = this._freshCtx(this.stateAt);
      this.ctx.stAt = this.stateAt + (
        name === "excited" ? rand(400, 1100)
        : name === "searching" ? rand(800, 1600)
        : name === "working" ? rand(1200, 2400)
        : rand(6000, 10000)
      );
      this.celebrateAt = name === "celebrate" ? this.stateAt + 140 : -1;
      this.trick = null;
      this.spinTurn = null;
      this.hopAt = -1;
      this.wildWide = false;
      this.fx?.resetInk();
      if (name !== "waking" && name !== "sleeping" && name !== "drowsy") {
        EY.queueBlink(this.blinkQueue, this.stateAt);
      }
      try {
        this.onChange(this.snapshot());
      } catch (_) { /* host UI may not be ready */ }
      return true;
    }

    snapshot() {
      return {
        state: this.state,
        eyeFrom: this.eyeFrom,
        eyeTo: this.eyeTo,
        spin: this.spin.x,
        tx: this.tx.x,
        ty: this.ty.x,
        squash: this.squash.x,
        blink: this.blink.x,
        overlayX: this.overlay.x,
        overlay: this.ovKind,
        overlayMix: this.overlayMix.x,
        zoom: this.zoom ?? 1,
        viewBox: this.svg.getAttribute("viewBox"),
      };
    }

    setEyePreview(index) {
      if (index == null) {
        this.eyePreview = null;
        return;
      }
      if (!g.GROK_GEO.eyes[index]) return;
      this.eyePreview = index;
      this._morphEyes(index, 8);
      this.eyeUntil = Infinity;
    }

    spinOnce(turns = 1, dir = sign()) {
      this._pn(turns, dir);
    }

    bounceOnce() {
      this._hop(performance.now());
    }

    burstOnce() {
      if (!this.reduceMotion) this.particles.burst(22, 1.1, 0.3);
    }

    _bindPointer() {
      this._onMove = (e) => {
        if (!this.followPointer) return;
        this.pointerRaw = { x: e.clientX, y: e.clientY };
      };
      this._onLeave = () => {
        if (this.followPointer) this.pointerRaw = null;
      };
      window.addEventListener("pointermove", this._onMove, { passive: true });
      document.documentElement.addEventListener("pointerleave", this._onLeave);
    }

    _unbindPointer() {
      window.removeEventListener("pointermove", this._onMove);
      document.documentElement.removeEventListener("pointerleave", this._onLeave);
    }

    _morphEyes(index, stiffness = 7) {
      if (index === this.eyeTo && this.eyeMorph.t === 1) return;
      const t = clamp(this.eyeMorph.x, 0, 1);
      this.eyeFrom = this.eyeTo;
      this._fromPolys = this._currentPolys(t);
      this.eyeTo = index;
      this.eyeMorph.x = 0;
      this.eyeMorph.v = 0;
      this.eyeMorph.t = 1;
      this.eyeStiffness = stiffness;
    }

    _currentPolys(t) {
      const eyes = g.GROK_GEO.eyes;
      const from = this._fromPolys || eyes[this.eyeFrom];
      const to = eyes[this.eyeTo];
      return [lerpPoly(from[0], to[0], t), lerpPoly(from[1], to[1], t)];
    }

    _pn(turns = 1, dir = sign()) {
      if (this.reduceMotion || this.paused || this.spinTurn) return;
      this.spinTurn = TR.makeSpinTurn(turns, dir);
    }

    _hop(now) {
      if (this.hopAt < 0) this.hopAt = now;
    }

    _cycleShapeTrick() {
      if (this.reduceMotion || this.paused) return;
      this.trickCycle = (this.trickCycle + 1) % 5;
      this.wildWide = false;
      if (this.trickCycle === 0) this._pn(1);
      else if (this.trickCycle === 1) {
        this.wildWide = true;
        this._pn(2);
      } else if (this.trickCycle === 2) this.trick = TR.startTrick("spinBounce", this.reduceMotion);
      else if (this.trickCycle === 3) this.trick = TR.startTrick("spinDizzy", this.reduceMotion);
      else {
        this._pn(1);
        this.particles.burst(16, 0.95, 0.3);
      }
    }

    _stepOverlay(now) {
      const want = FX.MAP[this.state] || null;
      if (want !== this.ovTarget) {
        this.ovTarget = want;
        this.fx.overlayAt = now;
        this.ovRest = false;
        this.ovRestAt = 0;
      }
      let on = want != null;
      if (want && FX.CYCLE.has(this.state)) {
        if (!this.ovRest && now - this.fx.overlayAt > (FX.CYCLE_ON[this.state] || 2500)) {
          this.ovRest = true;
          this.ovRestAt = now;
        } else if (this.ovRest && now - this.ovRestAt > FX.CYCLE_OFF) {
          this.ovRest = false;
          this.fx.overlayAt = now;
        }
        on = !this.ovRest;
      }
      this.overlay.t = on ? 1 : 0;
      if (on !== this.ovOn) {
        if (!this.reduceMotion) {
          if (on) this.ovTurnDir = sign();
          this.ovTurnAcc += Math.PI * this.ovTurnDir;
          this.overlayTurn.t = this.ovTurnAcc;
        }
        this.ovOn = on;
      }
      if (want && want !== this.ovKind) {
        if (this.ovKind && this.overlay.x > 0.02) {
          this.ovPrev = this.ovKind;
          this.overlayMix.x = 0;
          this.overlayMix.v = 0;
          this.overlayMix.t = 1;
        } else {
          this.ovPrev = null;
          this.overlayMix.x = 1;
          this.overlayMix.v = 0;
          this.overlayMix.t = 1;
        }
        this.ovKind = want;
        this.fx.overlayAt = now;
        if (want !== "pencil") this.fx.resetInk();
      }
      if (!want && this.overlay.x < 0.004) {
        this.ovKind = null;
        this.ovPrev = null;
      }
      if (this.overlayMix.x > 0.996) this.ovPrev = null;
    }

    _updatePointer(now) {
      const src = this.gazeTarget || (this.followPointer ? this.pointerRaw : null);
      if (src && this.svg.getBoundingClientRect) {
        if (now - this.rectAt > 200) {
          this.rectCache = this.svg.getBoundingClientRect();
          this.rectAt = now;
        }
        const rect = this.rectCache;
        if (rect && rect.width > 0) {
          const mapped = this.gazeTarget ? src : mapPointer(rect, src);
          this.pointer.tx = clamp((mapped.x - (rect.left + rect.width / 2)) / rect.width, -0.6, 0.6) * 22;
          this.pointer.ty = clamp((mapped.y - (rect.top + rect.height / 2)) / rect.height, -0.6, 0.6) * 14;
        }
      } else {
        this.pointer.tx = 0;
        this.pointer.ty = 0;
      }
      const z = Rn(0.16);
      this.pointer.x += (this.pointer.tx - this.pointer.x) * z;
      this.pointer.y += (this.pointer.ty - this.pointer.y) * z;
    }

    _tick = (now) => {
      if (this.destroyed) return;
      const workAt = performance.now();
      const dt = Math.min((now - this.last) / 1000, 0.1);
      this.last = now;

      if (this.paused) {
        this._raf = requestAnimationFrame((t) => this._tick(t));
        return;
      }

      const mt = (now - this.t0) / 1000;
      const dtState = (now - this.stateAt) / 1000;
      const pose = applyPose(this.state, mt, dtState, now, this.ctx, {
        eyeTo: this.eyeTo,
        eyeMorphX: this.eyeMorph.x,
        blinkX: this.blink.x,
      });
      this.spin.t = pose.spin;
      this.tx.t = pose.tx;
      this.ty.t = pose.ty;
      this.squash.t = pose.squash;
      this.eyeScale.t = pose.eyeBoost;
      if (this.ctx.tyKick) {
        this.ty.v += this.ctx.tyKick;
        this.ctx.tyKick = 0;
      }
      if (this.ctx.spinKick) {
        this.spin.v += this.ctx.spinKick;
        this.ctx.spinKick = 0;
      }
      if (this.ctx.forceSleepEye) {
        this.ctx.forceSleepEye = false;
        this._morphEyes(13, 11);
      }
      if (this.ctx.wakeEye) {
        this._morphEyes(this.ctx.wakeEye[0], this.ctx.wakeEye[1]);
        this.ctx.wakeEye = null;
      }
      if (this.ctx.wakeBlink && !this.ctx.wakingBlinked && this.blinkQueue.length === 0) {
        EY.queueBlink(this.blinkQueue, now);
        this.ctx.wakingBlinked = true;
      }
      this.ctx.wakeBlink = false;
      if (this.ctx.wantBlink) {
        EY.queueBlink(this.blinkQueue, now);
        this.ctx.wantBlink = false;
      }
      if (this.ctx.wantPn) {
        this._pn(...this.ctx.wantPn);
        this.ctx.wantPn = null;
      }
      if (this.ctx.wantBurst) {
        this.particles.burst(this.ctx.wantBurst[0], this.ctx.wantBurst[1]);
        this.ctx.wakingBurst = true;
        this.ctx.wantBurst = null;
      }

      this._stepOverlay(now);

      if (this.celebrateAt > 0 && now >= this.celebrateAt && !this.trick && !this.spinTurn) {
        this.trick = TR.startTrick("spinWild", this.reduceMotion);
        // 汉堡的 celebrate 是单次整身 wild 旋转（ribbon 只起一波），vendored
        // 的 6.2 s 复触发只会让看不见的 Grok 身体再转一次、飘带再起一波，
        // 和人物对不上；skin 用 repeatCelebrate:false 关掉它。
        this.celebrateAt = this.skin.repeatCelebrate === false ? -1 : now + 6200;
      }

      if (now >= this.trickAt) {
        if ((V_T.has(this.state) || B_T.has(this.state)) && !this.spinTurn && this.hopAt < 0 && !this.trick) {
          const z = Math.random();
          if (V_T.has(this.state)) {
            if (z < 0.55) this._pn(1);
            else this.trick = TR.startTrick("spinBounce", this.reduceMotion);
          } else if (z < 0.34) this.trick = TR.startTrick("spinBounce", this.reduceMotion);
          else if (z < 0.62) this._hop(now);
          else if (z < 0.86) this.trick = TR.startTrick("spinDizzy", this.reduceMotion);
          else this._pn(1);
        }
        this.trickAt = now + rand(9000, 18000);
      }

      const tf = TR.evalTrick(this.trick, now);
      if (tf.wantHop) this._hop(now);
      if (tf.done) this.trick = null;
      let hop = TR.hopY(this.hopAt, now);
      if (hop == null) {
        this.hopAt = -1;
        hop = 0;
      }
      let turn = tf.turn;
      if (this.spinTurn) {
        turn = (turn ?? 0) + this.spinTurn.x;
        if (TR.spinTurnSettled(this.spinTurn)) this.spinTurn = null;
      }
      this.extras = { ...tf, turn, hop };

      if (this.extras.eyeBoost != null) this.eyeScale.t = this.extras.eyeBoost;

      if (this.eyePreview == null && this.state !== "waking" && this.state !== "sleeping" && now >= this.eyeUntil) {
        const list = EYE_PLAYLIST[this.state];
        this.eyeIdx = (this.eyeIdx + 1 + Math.floor(rand(0, list.length - 1))) % list.length;
        const stiff = this.state === "searching" || this.state === "excited" ? 10 : 6;
        this._morphEyes(list[this.eyeIdx], stiff);
        this.eyeUntil = now + rand(...EYE_HOLD_MS[this.state]);
      }

      const blinkCadence = BLINK_MS[this.state];
      if (blinkCadence && now >= this.blinkUntil) {
        EY.queueBlink(this.blinkQueue, now);
        this.blinkUntil = now + rand(...blinkCadence);
      }
      const blinkKey = EY.consumeBlink(this.blinkQueue, now);
      this.blink.t = blinkKey ?? (this.blinkQueue.length ? this.blink.t : (this.extras.lidMul ?? pose.lid));

      if (now >= this.gazeUntil) {
        const gz = nextGaze(this.state);
        this.gazeX.t = gz.x;
        this.gazeY.t = gz.y;
        this.gazeUntil = now + rand(...gz.hold);
      }

      if (WINK_STATES.has(this.state) && now >= this.winkUntil) {
        this.winkAt = now;
        this.winkEye = Math.random() < 0.5 ? 0 : 1;
        this.winkUntil = now + rand(4500, 10000);
      }

      this.emphasisBlend += ((this.emphasis ? 1 : 0) - this.emphasisBlend) * Rn(0.12);

      if (this.emphasis) {
        this.eyeScale.t = Math.max(this.eyeScale.t, 1.32);
        this.blink.t = Math.max(this.blink.t, 1.18);
      }

      const humming = this.state === "humming";
      const loading = this.state === "loading";
      if ((humming || loading) && !this.reduceMotion) {
        const Zt = dtState;
        const dn = loading ? 3 : 1.6;
        const on = Zt < 0.5 ? 7 * K2(Zt / 0.5) : Zt < 1.3 ? 7 + (dn - 7) * K2((Zt - 0.5) / 0.8) : dn + 0.3 * Math.sin(Zt * 0.5);
        this.ovSpin += on * dt;
      }

      if (this.reduceMotion) {
        this._morphEyes(EYE_PLAYLIST[this.state][0]);
        this.spin.t = 0; this.tx.t = 0; this.ty.t = 0;
        this.squash.t = 1; this.blink.t = 1; this.eyeScale.t = 1;
      }

      const nSteps = springSteps(dt);
      const step = dt / nSteps;
      for (let i = 0; i < nSteps; i++) {
        stepSpring(this.eyeMorph, this.eyeStiffness, 1, step);
        if (this.spinTurn) stepSpring(this.spinTurn, ...SPRINGS.spinTurn, step);
        stepSpring(this.spin, ...SPRINGS.spin, step);
        stepSpring(this.tx, ...SPRINGS.x, step);
        stepSpring(this.ty, ...SPRINGS.y, step);
        stepSpring(this.squash, ...SPRINGS.squash, step);
        stepSpring(this.blink, ...SPRINGS.blink, step);
        stepSpring(this.eyeScale, ...SPRINGS.eyeScale, step);
        stepSpring(this.notify, ...SPRINGS.notify, step);
        stepSpring(this.humDots, ...SPRINGS.humDots, step);
        stepSpring(this.gazeX, ...SPRINGS.gazeX, step);
        stepSpring(this.gazeY, ...SPRINGS.gazeY, step);
        stepSpring(this.overlay, ...SPRINGS.overlay, step);
        stepSpring(this.overlayMix, ...SPRINGS.overlayMix, step);
        stepSpring(this.shapeSpring, ...SPRINGS.shape, step);
        stepSpring(this.overlayTurn, ...SPRINGS.overlayTurn, step);
      }
      if (this.reduceMotion) {
        this.overlayMix.x = 1;
        this.overlayTurn.x = this.overlayTurn.t;
        this.overlay.x = this.overlay.t;
      }
      this.notify.t = this.state === "notifying" ? 1 : 0;
      this.humDots.t = this.state === "humming" ? 1 : 0;

      // A skin may hand over the *actual* body rotation for the ribbon emitter.
      // The burger does this while its own trick (wild/dizzy) drives the visible
      // spin, so the belts seed off the same 7-turn curve instead of the
      // vendored spinWild (9 turns) running invisibly in parallel.
      const skinSpin = this.skin.particleSpin ? this.skin.particleSpin() : null;
      let spinAngle = 0;
      if (skinSpin != null) spinAngle = skinSpin;
      else if (this.spinTurn) spinAngle = this.spinTurn.x;
      else if (this.extras.turn != null) spinAngle = this.extras.turn;
      else if (humming || loading) spinAngle = this.ovSpin;
      if (now - this.pxAt > 500 && this.svg.getBoundingClientRect) {
        const w = this.svg.getBoundingClientRect().width;
        if (w > 0) {
          this.pxW = w;
          this.partScale = clamp(Math.pow(340 / w, 0.7), 1, 2.6);
        }
        this.pxAt = now;
      }
      this.particles.update(now, dt, {
        spinAngle,
        // skin may widen the belt band to its body ratio (burger silhouette)
        sizeScale: this.partScale * (this.skin.shape.beltScale ?? 1),
        wideStyle: this.trick?.kind === "spinWild" || this.wildWide || humming,
        sustainBelts: humming || loading,
      });

      this._updatePointer(now);
      this.onUpdate?.(now, dt);
      this._paint(now);
      this.onFrame?.(performance.now() - workAt);
      this._raf = requestAnimationFrame((t) => this._tick(t));
    };

    _paint(now) {
      const shape = this.skin.shape;
      const yl = clamp(this.overlay.x, 0, 1);
      const mix = clamp(this.overlayMix.x, 0, 1);
      this.fx._reduce = this.reduceMotion;
      const ov = this.fx.extras(now, this.stateAt, this.ovKind, this.ovPrev, yl, mix);
      const bodyW = 1 - yl;
      const ex = this.extras;
      const tx = this.tx.x * bodyW + ex.yi * bodyW + ov.yre * yl;
      const ty = (this.ty.x + ex.hop) * bodyW + ex.ki * bodyW - ov.rX.lift * ov.Lee + ov.aX * yl;
      const rot = (this.spin.x * bodyW + ex.Kr * bodyW) * (shape.tiltScale || 1) + (ex.Yr || 0) * bodyW + ov.wl * yl;
      const sx = bodyW + ov.wre * yl;
      const sy = this.squash.x * bodyW + ov.wre * yl;

      const bodyCtx = {
        now, state: this.state, yl, mix, ov, extras: ex,
        tx, ty, rot, sx, sy, bodyW, reduce: this.reduceMotion,
        spinAngle: this.ovSpin,
      };
      this.skin.paintBody(bodyCtx);

      this.fx.paint(now, this.stateAt, this.ovKind, this.ovPrev, yl, mix, Re, this.reduceMotion);

      const pScale = 1;
      const zCur = overlayViewZoom(this.ovKind, pScale);
      const zPrev = overlayViewZoom(this.ovPrev, pScale);
      const zoom = 1 + (zCur * mix + zPrev * (1 - mix) - 1) * yl;
      this.zoom = zoom;
      this.skin.setViewBox(zoom);

      const morphT = clamp(this.eyeMorph.x, 0, 1);
      const polys = this._currentPolys(morphT);
      const cr = this.eyeTopology ? relRot(this.pose, this.poseHome) : null;
      // Flat-face default: no 3D turn projection. A skin may opt in with
      // faceTurn(); the burger then drives the same projection from its own
      // bun-ellipse ring (faceRing) instead of Grok's disc silhouette.
      const cyl = this.skin.faceTurn ? this.skin.faceTurn() : null;
      const facePitch = this.skin.facePitch ? this.skin.facePitch() : 0;
      const gs = this.skin.gazeScale ?? 1;
      const hasPtr = !!(this.gazeTarget || (this.followPointer && this.pointerRaw));
      // burger skin hooks (optional): the disc↔burger morph wants the eyes to
      // pop in on the same frame as the mouth, so the skin may take over the
      // overlay visibility gate and supply a reveal multiplier. Replica keeps
      // the vendored overlay.x gate / no reveal.
      const eyeOverlayX = this.skin.eyeOverlayX ? this.skin.eyeOverlayX() : this.overlay.x;
      const eyeReveal = this.skin.eyeReveal ? this.skin.eyeReveal() : null;
      EY.paintEyes({
        now,
        polys,
        morphT,
        shape,
        face: shape.face,
        faceTune: this.faceTune,
        uniformEyes: this.uniformEyes,
        eyeScaleProp: this.eyeScaleProp,
        eyeSizes: this.skin.eyeSizes ? this.skin.eyeSizes(this.state) : null,
        blinkX: this.blink.x,
        eyeBoostX: this.eyeScale.x,
        gazeX: this.gazeX.x * gs,
        gazeY: this.gazeY.x * gs,
        // burger skin can neutralise the vendored "look away from the badge"
        // eye kick so the face stays anchored (replica keeps it at 1)
        notifyEyePush: this.skin.notifyEyePush ?? 1,
        winkAt: this.winkAt,
        winkEye: this.winkEye,
        turn: cyl,
        faceRing: cyl != null && this.skin.faceRing ? this.skin.faceRing() : null,
        pitch: facePitch,
        pitchSquash: 1 - 0.06 * Math.abs(Math.sin(facePitch)),
        faceDepth: this.skin.faceDepth ?? 0,
        cr,
        pointer: hasPtr ? this.pointer : null,
        notifyX: this.notify.x,
        overlayX: eyeOverlayX,
        reveal: eyeReveal,
        eyeEls: this.eyeEls,
        badgeEl: this.badge,
        badgeColor: this.badgeColor,
        // burger skin can move the badge off the disc-top anchor (null = replica)
        badgePos: this.skin.badgePos ? this.skin.badgePos() : null,
        Re,
        G9e: g.GROK_GEO.G9e,
        VJt: g.GROK_GEO.VJt,
        extras: ex,
        ringHint: null,
        badgeRing: null,
        top: shape.top,
        bottom: shape.bottom,
        emphasisBlend: this.emphasisBlend,
      });

      // Eyes ride the same pose transform as the body. The eye group wraps the
// Grok bridge, so this transform must be written in BURGER units around the
// disc centre (512,505) — the same space the skin paints the body in.
      const K = this.skin.K ?? (232 / Re);
      const cx = this.skin.cx ?? 512;
      const cy = this.skin.cy ?? 505;
      this.skin.setEyePose(
        `translate(${(cx + tx * K).toFixed(2)} ${(cy + ty * K).toFixed(2)}) rotate(${rot.toFixed(2)}) scale(${sx.toFixed(4)} ${sy.toFixed(4)}) translate(${-cx} ${-cy})`
      );

      const hum = clamp(this.humDots.x, 0, 1);
      if (hum > 0.01) {
        for (let i = 0; i < 2; i++) {
          const el = this.fx.parts[3 + i];
          if (!el) continue;
          const Gn = this.ovSpin * 0.85 + i * Math.PI;
          const Ti = shape.radius * 1.3;
          const Ui = Math.cos(Gn);
          const Si = 0.55 + 0.45 * clamp((Ui + 1) / 2, 0, 1);
          el.style.display = "";
          el.setAttribute("cx", (Re + Ti * Math.sin(Gn)).toFixed(1));
          el.setAttribute("cy", (Re - Ti * 0.38 * Math.cos(Gn) - 8).toFixed(1));
          el.setAttribute("r", (7.5 * Si * hum).toFixed(2));
          el.setAttribute("opacity", ((0.3 + 0.7 * Si) * hum).toFixed(3));
        }
      }
    }
  }

  g.GROK_ENGINE = { GrokEngine, Re, GROUPS, ONBOARDING, ONBOARDING_MS, onboardMood };
})(window);
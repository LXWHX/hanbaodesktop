/* L2 — BurgerCharacter facade.
   The animation driver is the vendored Grok engine (src/grok/engine.js); this
   file owns the burger skin, the palette, the burger-only decor (mouth/blush/
   emotes) and the public host API. */
(function (g) {
  const M = g.BURGER_MATH;
  const T = g.BURGER_TABLES;
  const ART = g.BURGER_ART;
  const PAL = g.BURGER_PALETTE;
  const FM = g.BURGER_FACE_MAP;
  const E = g.GROK_ENGINE;
  const BD = g.BURGER_BODY_DYNAMICS;
  const TR = g.BURGER_TRICKS;
  const FX = g.BURGER_FX;
  const DECOR = g.BURGER_DECOR;
  const SCHED = g.BURGER_SCHEDULER;
  const { clamp, lerp, rand, spring, stepSpring, smoothstep, easeInOutCubic } = M;
  const NS = "http://www.w3.org/2000/svg";
  const G = T.GEO;

  let UID = 0;
  const REDUCE = !!(g.matchMedia && g.matchMedia("(prefers-reduced-motion: reduce)").matches);
  const DETAILS = ["full", "stage", "lite", "icon"];

  // Burger skin hook: the vendored eye gaze is authored in Grok units, the old
  // body rig expected burger px. The eye path applies face.sx (1.7692×gap 1.18)
  // and the bridge K on top, so one gaze unit moves ≈ 0.95/(K·sx) old px.
  // Scaling the eye input by that factor makes one gaze unit = 0.95 burger px,
  // exactly the old eye gain — and the art orbit then takes the raw value as px
  // (the old mouth gain 0.12), so eyes and mouth stay anchored together.
  const GAZE_TO_BURGER = 0.95 / (FM.K * FM.FACE.sx * FM.FACE_TUNE.gap);

  // Burger skin hook — per-eye size multipliers, [screen-left, screen-right].
  // The bigger eye sits on the side the Grok pose already leans towards:
  // a simple "tilted head, paying attention on that side" read.
  const EYE_SIZES_BY_STATE = {
    listening: [0.9, 1.15],   // pose spin +8°  → head right
    curious: [0.9, 1.15],     // pose spin +10° → head right
    suspicious: [1.15, 0.9],  // pose spin -6°  → head left
    shy: [1.15, 0.9],         // pose spin -8°  → head left
  };
  function detailFor(width) {
    if (!width) return "full";
    if (width > 200) return "full";
    if (width >= 96) return "stage";
    if (width >= 48) return "lite";
    return "icon";
  }

  const HUB = {
    subs: new Set(),
    ready: false,
    init() {
      if (this.ready) return;
      this.ready = true;
      window.addEventListener("pointermove", (e) => {
        for (const fn of this.subs) fn(e);
      }, { passive: true });
      const dirty = () => {
        for (const fn of this.subs) fn(null);
      };
      window.addEventListener("scroll", dirty, { passive: true });
      window.addEventListener("resize", dirty);
    },
    add(fn) { this.init(); this.subs.add(fn); },
    remove(fn) { this.subs.delete(fn); },
  };

  const mk = (tag, attrs = {}, parent = null) => {
    const el = document.createElementNS(NS, tag);
    for (const k of Object.keys(attrs)) el.setAttribute(k, attrs[k]);
    if (parent) parent.appendChild(el);
    return el;
  };

  class BurgerCharacter {
    constructor(svg, opts = {}) {
      this.svg = svg;
      this.uid = "b" + ++UID;
      this.opts = opts;
      this.paletteId = opts.palette || "teal";
      this.followPointer = opts.followPointer !== false;
      this.paused = !!opts.paused;
      this.pauseOffscreen = opts.pauseOffscreen !== false;
      this._offscreen = false;
      this._docHidden = typeof document !== "undefined" && !!document.hidden;
      this._effectivePaused = this.paused || (this.pauseOffscreen && this._docHidden);
      this._pausedAt = 0;
      this._ioObs = null;
      this._onVis = null;
      this.onState = opts.onState || null;
      this.onFrame = opts.onFrame || null;
      this.destroyed = false;
      this.events = new Map();
      this.progress = null;
      this.eyeColor = null;
      this.emphasisOn = false;
      this.gazeTargetExternal = null;
      this.externalGaze = { x: 512, y: 505 };
      this.detail = "full";
      this.frameMs = 0;
      this._rect = null;
      this._rectDirty = true;
      this._liveTimer = 0;
      this._alertTimer = 0;
      this._sizeObs = null;
      this._emotes = [];
      this._drag = null;
      this._extDrag = false;
      this.nativeDrag = !!opts.nativeDrag;
      this._dragEndAt = 0;   // 最近一次拖拽松手的时刻：之后 500ms 内的 click/dblclick 一律忽略

      /* burger form morph (front bun ↔ round badge) */
      this.formKind = "full";
      this.formFromKind = "full";
      this.formE = 0;
      this.formFrom = 0;
      this.formTo = 0;
      this.formTarget = 0;
      this.formAt = 0;
      this.formDur = 1.30;
      this.formDir = 0;
      this.formFlowDir = 1;
      this.formSettle = null;
      this._morphBlinkFired = false;
      this._formBump = 0;

      /* burger-only decor springs */
      this.blush = spring(0);
      this.mouthFx = null;

      this.reduceMotion = REDUCE || opts.reduceMotion === true;
      this.pointer = { x: 0, y: 0, at: -1e9 };
      this.actAt = 0;
      this.actFn = null;

      this.t0 = performance.now();
      this.last = this.t0;
      if (this._effectivePaused) this._pausedAt = this.t0;

      this.art = new ART.BurgerArt(svg, this.uid);
      // the body layer owns the burger's own animation; the Grok engine drives
      // the eyes / overlay / FX and is mirrored from body.step() every frame
      this.body = new BD.BodyDynamics({
        reduce: this.reduceMotion,
        groundY: G.groundY,
        cx: G.cx,
      });
      this.bodyFrame = this.body.frame;
      this._eyeXform = "";
      this._buildBridge();
      this.setPalette(this.paletteId);
      this.mouthRig = new DECOR.MouthRig(this.art.el.mouthG);
      this.emoteLayer = new DECOR.EmoteLayer(this.art.el.emotes, G);
      this.fx = new FX.Particles(svg, this.art.fxHost);
      this.fx.density = 1;
      if (this.palette) this.fx.setPalette(this.palette, this.dustColor);
      this._ariaLive();

      this._bindPointer();
      this._bindTap();
      this._bindKeys();
      this._observeSize();

      const start = T.RESOLVE(opts.state) || "idle";
      const meta = T.STATES[start];
      this.state = start;
      this.formKind = meta.form || "full";
      this.formFromKind = this.formKind;
      this.formTarget = this.formKind === "full" ? 0 : 1;
      this.formE = this.formFrom = this.formTo = this.formTarget;

      this.sched = new SCHED.Scheduler(this.t0);
      this.sched.base = start;
      this.sched.current = start;
      this.sched.onChange = (next, from, m) => this._enter(next, from, m, { silent: true });

      const skin = this._makeSkin();
      this.engine = new E.GrokEngine(svg, skin, {
        state: start,
        followPointer: this.followPointer,
        paused: this._effectivePaused,
        reduceMotion: this.reduceMotion,
        onUpdate: (now, dt) => this._update(now, dt),
        onFrame: (ms) => {
          this.frameMs = this.frameMs * 0.9 + ms * 0.1;
          // documented host callback (see CLAUDE.md / README): report the
          // per-frame engine time; previously this was stored but never called
          this.onFrame?.(ms, this);
        },
        onChange: () => {},
      });
      this._bindReducedMotion();
      this._observeVisibility();
      this._enter(start, null, meta, { immediate: true, silent: true });
      this._renderDecor(performance.now(), 0);
    }

    /* ------------------------------ DOM --------------------------------- */

    _buildBridge() {
      const u = this.uid;
      const root = this.svg.querySelector(`#root${u}`);
      const ovBack = mk("g", { id: `grok-ov-back${u}`, transform: FM.BRIDGE, "aria-hidden": "true" });
      this.svg.insertBefore(ovBack, root);
      this.grok = { back: ovBack, front: null, eyePose: null, eyeBridge: null };

      const eyePose = mk("g", { id: `grok-eye-pose${u}` });
      const eyeBridge = mk("g", { id: `grok-eye-bridge${u}`, transform: FM.BRIDGE, "aria-hidden": "true" }, eyePose);
      const eyeEls = [0, 1].map(() => {
        const p = mk("path", { fill: "var(--eye-ink)", style: "display:none" }, eyeBridge);
        return p;
      });
      const badge = mk("circle", { r: "0", style: "display:none", fill: "var(--stage-accent2)" }, eyeBridge);
      this.svg.appendChild(eyePose);

      const ovFront = mk("g", { id: `grok-ov-front${u}`, transform: FM.BRIDGE, "aria-hidden": "true" });
      this.svg.appendChild(ovFront);
      this.grok.eyePose = eyePose;
      this.grok.eyeBridge = eyeBridge;
      this.grok.front = ovFront;
      this.grok.eyeEls = eyeEls;
      this.grok.badge = badge;
    }

    _ariaLive() {
      if (this._live) return;
      const live = document.createElement("div");
      live.className = "bc-live";
      live.setAttribute("aria-live", "polite");
      live.style.cssText = "position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0);white-space:nowrap";
      (this.svg.parentNode || document.body).appendChild(live);
      this._live = live;
    }

    _makeSkin() {
      const self = this;
      const shape = FM.makeShape();
      // Belt ribbons scale off the *visible* body radius: the vendored 116-Grok
      // ring is sized for the 114-radius disc, but the full burger's silhouette
      // is ~1.47× wider, so a disc ring pierces the bun. Follow the form morph.
      Object.defineProperty(shape, "beltRadius", {
        get: () => FM.beltRadiusFor(self.formE),
        enumerable: true,
        configurable: true,
      });
      // ribbon band thickness follows the same body ratio (Grok authored it
      // against the 114-radius disc)
      Object.defineProperty(shape, "beltScale", {
        get: () => FM.beltScaleFor(self.formE),
        enumerable: true,
        configurable: true,
      });
      return {
        svg: this.svg,
        K: FM.K,
        cx: 512,
        cy: 505,
        shape,
        faceTune: FM.FACE_TUNE,
        uniformEyes: true,
        eyeTopology: false,
        eyeScaleProp: FM.EYE_SCALE_PROP,
        eyeSizes(state) {
          return EYE_SIZES_BY_STATE[state] || null;
        },
        // Face-longitude channel: the old body rig wraps eyes/mouth around the
        // bun with phi = yaw + turn. Replica keeps the vendored flat-disc eyes,
        // but only while the disc is actually on screen. The mouth always sits
        // on the bun ellipse, so the eyes must join that same anchor as soon
        // as they are shown — otherwise they pop in on the flat disc grid and
        // sweep around the bun afterwards (worse with pointer follow, where
        // the mouth is already rotated by the mouse).
        faceTurn() {
          // During the 3D pitch-camera morph (formE > 0), the dome-surface matrix
          // on grok.eyePose owns eye placement; keep the 2D cylindrical turn off so
          // the two projections do not double-shift the eyes.
          if (self.formE > 0.0005) return null;
          // formE is the tier-morph position (0 = full, 1 = replica target),
          // so it measures the disc's presence in both directions.
          const replicaInvolved = self.formKind === "replica" || self.formFromKind === "replica";
          const replicaT = replicaInvolved ? self.formE : 0;
          // resting replica disc (no morph in flight): vendored flat placement
          if (replicaInvolved && self.formKind === self.formFromKind) return null;
          const lon = self.body.yaw.x + self.body.turn.x;
          // ramp the longitude in with the face reveal (the mouth shows at
          // faceAbstract 0.5, i.e. shrinkK 0.5): while the eyes are still
          // hidden the ramp is invisible, and on the frame they are shown they
          // are already on the mouth's anchor.
          const shrinkT = clamp((replicaT - 0.76) / 0.24, 0, 1);
          const shrinkK = 0.3 * shrinkT + 0.7 * smoothstep(shrinkT);
          return lon * smoothstep(clamp((1 - shrinkK) / 0.5, 0, 1));
        },
        // The disc↔burger morph hides the mouth while the bun is still "abstract"
        // (faceAbstract > 0.5). Hold the eyes on the same gate so the face does
        // not show eyes-only first; the resting replica keeps the vendored
        // overlay.x gate (eyes stay while the disc sits still).
        eyeOverlayX() {
          if (self._faceGate && self._faceHidden) return 1;
          return self.engine ? self.engine.overlay.x : 0;
        },
        // Eye opacity follows the mouth's reveal (face group opacity) during the
        // morph, so both features fade in on the same frame with the same weight.
        eyeReveal() {
          if (!self._faceGate) return 1;
          return clamp(1 - (self.art.faceAbstract || 0), 0, 1);
        },
        facePitch() {
          return self.body.pitch.x;
        },
        faceRing() {
          return FM.faceRingAt(self.art.faceD || 0);
        },
        // ribbon 飘带跟汉堡自己的旋转走：trick 期间（如 celebrate 的 wild）
        // 把身体的长经度通道直接交给粒子发射器，避免 vendored 自己那套
        // spinWild（9 圈）和汉堡身体（7 圈）各转各的、飘带对不上人物。
        particleSpin() {
          return self.body.trick ? self.body.turn.x : null;
        },
        // celebrate 是单次整身旋转：人物只转一次，飘带也只起一波
        repeatCelebrate: false,
        faceDepth: G.faceDepth / FM.K,
        gazeScale: GAZE_TO_BURGER,
        // the burger face keeps the eyes/mouth anchored; the Grok badge
        // look-away kick is a replica cue and would slide the eyes off the face
        notifyEyePush: 0,
        badgeColor: this.paletteOut?.fg || "var(--fg)",
        // FX colours are read once by GrokEngine.createParticles(); keep them
        // per instance instead of the vendored module-level singletons
        get fxColors() { return self.paletteOut?.fx || null; },
        // 通知小圆点落在头顶右上（bun 椭圆 45° 处），不再居中正头顶
        badgePos() {
          return FM.badgePosAt(self.art.faceD || 0);
        },
        pose: { turn: 0, tilt: 0, roll: 0, scale: 1 },
        poseHome: { turn: 0, tilt: 0, roll: 0 },
        eyeEls: this.grok.eyeEls,
        badgeEl: this.grok.badge,
        attachOverlay(fx) {
          const f = self.grok;
          for (const n of [fx.back, ...fx.dots, ...fx.rings, ...fx.parts, ...fx.glyphs]) f.back.appendChild(n);
          f.front.appendChild(fx.front);
        },
        paintBody(ctx) {
          self._paintBody(ctx);
        },
        setViewBox(zoom) {
          if (zoom > 1.0008) {
            const half = 512 / zoom;
            self.svg.setAttribute(
              "viewBox",
              `${(512 - half).toFixed(2)} ${(505 - half).toFixed(2)} ${(half * 2).toFixed(2)} ${(half * 2).toFixed(2)}`
            );
          } else {
            self.svg.setAttribute("viewBox", "0 0 1024 1024");
          }
          self.zoom = zoom;
        },
        setEyePose(/* engine string */) {
          // old body rig: the eye group rides B ∘ H ∘ (0 faceD). B is applied
          // once (root and eyes share it); the eyes add the head transform and
          // the camera-rise drop so they anchor with the mouth/blush.
          self.grok.eyePose.setAttribute("transform", self._eyeXform);
        },
      };
    }

    /* ----------------------------- palette ------------------------------ */

    setPalette(id, opts = {}) {
      const out = PAL.apply(this.svg, id, this.eyeColor);
      this.paletteId = T.PALETTES[id] ? id : "teal";
      this.palette = out.palette;
      this.paletteOut = out;
      this.dustColor = out.dust;
      this.shadowAlpha = 0.12 + 0.13 * (1 - M.luma(out.palette.bg[1]));
      this.art.shadowAlpha = this.shadowAlpha;
      // per-instance: the old global GROK_FX.setColors() recoloured every
      // character on the page (last mount won)
      this.engine?.particles?.setColors?.(out.fx);
      if (this.engine) this.engine.badgeColor = out.fg;
      if (this.fx) this.fx.setPalette(out.palette, out.dust);
      void opts;
      this.emit("palette", this.paletteId);
    }

    setEyeColor(hex) {
      this.eyeColor = hex || null;
      this.svg.style.setProperty("--eye-ink", hex || "var(--ink)");
    }

    /* --------------------------- reduced motion ------------------------- */

    _bindReducedMotion() {
      if (!g.matchMedia) return;
      const mq = g.matchMedia("(prefers-reduced-motion: reduce)");
      this._reduceMQ = mq;
      if (!mq.addEventListener) return;
      // follow live OS/browser changes instead of freezing the load-time value
      this._onReduceChange = (e) =>
        this.setReduceMotion(e.matches || this.opts.reduceMotion === true);
      mq.addEventListener("change", this._onReduceChange);
    }

    setReduceMotion(v) {
      v = !!v;
      if (v === this.reduceMotion) return;
      this.reduceMotion = v;
      if (this.engine) this.engine.reduceMotion = v;
      if (this.body) this.body.reduce = v;
      if (v) {
        // land an in-flight full ↔ replica morph now, and neutralise the morph
        // window so turning reduce back off later cannot replay it backwards
        const now = performance.now();
        this.formE = this.formFrom = this.formTo;
        this.formAt = now;
        this.formFromKind = this.formKind;
        this.formDir = 0;
        this._formBump = 0;
      }
      // turning reduce off does not restart anything: the normal loop simply
      // resumes from the current pose on the next tick
      this.emit("reduce", v);
    }

    setShape(name) {
      this.shape = name || "burger";
      return this.shape;
    }

    /* ----------------------------- state -------------------------------- */

    _enter(id, from, meta, opts = {}) {
      const now = opts.at ?? performance.now();
      const changed = id !== this.state;
      this.state = id;
      this.stateAt = now;
      this.actAt = 0;
      this.actFn = null;

      // body layer: pose blend + the impact kick the old character did here
      this.body?.setState(id, meta, now, {
        immediate: !!opts.immediate,
        blend: opts.blend,
      });

      const nextForm = meta.form && meta.form !== "full" ? 1 : 0;
      const changedForm = !opts.immediate && nextForm !== this.formTarget;
      const nextKind = meta.form || "full";
      if (changedForm) {
        const flowDir = nextForm > this.formE ? 1 : -1;
        this.formDur = meta.formDur ?? (flowDir > 0 ? (nextKind === "dot" ? 1.30 : 1.05) : 1.05);
      }
      const prevKind = this.formKind;
      if (opts.immediate) {
        this.formE = this.formFrom = this.formTo = this.formTarget = nextForm;
        this.formKind = nextKind;
        this.formFromKind = this.formKind;
        this.formDir = 0;
        this.formFlowDir = nextForm > 0 ? 1 : -1;
        this.formSettle = null;
        this._morphBlinkFired = false;
      } else if (changedForm) {
        this.formTarget = nextForm;
        this.formFrom = this.formE;
        this.formTo = nextForm;
        this.formAt = now;
        this.formFromKind = prevKind;
        this.formDir = nextForm > this.formE ? 1 : -1;
        this.formFlowDir = this.formDir;
        this.formKind = nextKind;
        this.formSettle = null;
        this._morphBlinkFired = false;
      } else {
        this.formKind = meta.form || this.formKind;
        this.formFromKind = this.formKind;
        this.formDir = 0;
      }

      if (this.engine) {
        if (changed) this.engine.setEyePreview(null);
        this.engine.setState(id, { resetEyes: !!opts.immediate, at: now });
      }

      this.mouthRig.set(meta.mouth);
      this.mouthFx = null;
      if (meta.mouthFx) {
        const fx = meta.mouthFx;
        const every = fx.every || [4200, 8000];
        this.mouthFx = {
          kind: fx.kind,
          dur: fx.dur ?? 1300,
          every,
          next: now + (fx.first ? rand(fx.first[0], fx.first[1]) : rand(every[0], every[1])),
          active: false,
          at: 0,
          until: 0,
        };
      }
      this._emotes = [];
      for (const em of meta.emotes || []) {
        this._emotes.push({
          kind: em.kind,
          hold: em.hold ?? 1600,
          every: em.every || null,
          next: em.at != null ? now + em.at : now + rand(400, 1400),
        });
      }
      if (this.emoteLayer && changed) this.emoteLayer.clear();
      this.blush.t = meta.blush ?? 0;

      clearTimeout(this._alertTimer);
      if (id === "alerting") {
        this._alertTimer = setTimeout(() => {
          if (this.state === "alerting") this.clearAlert();
        }, 6000);
      }

      // entry actions (old character.js act handler, 210 ms after the switch)
      const act = () => {
        if (id === "surprised") {
          this.hop(0.5, { power: 0.5, gain: 0.9, tilt: 0, sway: 1 });
          this.fx?.sparkles(512, 330, { n: 4, r0: 90, r1: 180, a0: -Math.PI * 0.8, a1: -Math.PI * 0.2 });
        } else if (id === "celebrate") {
          this.spinOnce(1, { dir: TR.dirSign(), variant: "wild", g: TR.rollHop(0.9) });
          this.burst(22, "confetti");
          this.fx?.sparkles(512, 430, { n: 6, r0: 220, r1: 330 });
        } else if (id === "happy") {
          this.body.squash.v += 1.6;
        } else if (id === "notifying") {
          this.fx?.sparkles(512, 400, { n: 3, r0: 200, r1: 300 });
        } else if (id === "waking") {
          this.fx?.puff(512, 872, { n: 3, power: 0.3 });
        } else if (id === "bouncing") {
          if (meta.form !== "replica") this.burst(8, "puff");
        } else if (id === "powering-down") {
          if (meta.form !== "replica") this.body.squash.v += 0.5;
        }
      };
      if (meta.enter?.hop) {
        this.actAt = now + 210;
        this.actFn = () => this.hop(meta.enter.hop);
      } else if (["surprised", "celebrate", "happy", "notifying", "waking", "bouncing", "powering-down"].includes(id)) {
        this.actAt = now + 210;
        this.actFn = act;
      }

      this._ariaFor(id);
      if (changed) {
        if (!opts.immediate) this.onState?.(id, this);
        this.emit("state", { state: id, from, meta });
      }
    }

    _ariaFor(id) {
      const meta = T.STATES[id];
      this.svg.setAttribute("aria-label", `汉堡小人正在${meta ? meta.label : id}`);
      this.svg.dataset.state = id;
    }

    _liveSay(text) {
      if (!this._live) return;
      this._live.textContent = text || "";
      clearTimeout(this._liveTimer);
      this._liveTimer = setTimeout(() => { this._live.textContent = ""; }, 6000);
    }

    /* request routing ---------------------------------------------------- */

    setMood(name) {
      const ok = this.sched.setBase(name, performance.now());
      if (ok) this.sched._resolve(performance.now());
      return ok;
    }
    play(name, opts = {}) {
      const ok = this.sched.play(name, opts);
      if (ok) this.sched._resolve(performance.now());
      return ok;
    }
    stop(name) {
      const id = T.RESOLVE(name);
      if (!id) return false;
      this.sched.temp = this.sched.temp.filter((t) => t.id !== id);
      if (this.sched.force && this.sched.force.id === id) {
        this.sched.force = null;
        this.sched.freeze = false;
      }
      this.sched._resolve(performance.now());
      return true;
    }
    clearAlert() {
      const ok = this.sched.clearForce("alerting", performance.now());
      if (ok) this.sched._resolve(performance.now());
      return ok;
    }
    clear() {
      this.sched.temp.length = 0;
      this.sched.force = null;
      this.sched.freeze = false;
      this.sched._resolve(performance.now());
      return this;
    }
    wake() {
      const ok = this.sched.wake(performance.now());
      if (ok) this.sched._resolve(performance.now());
      return ok;
    }
    sleep() {
      this.sched.sleep(performance.now());
      this.sched._resolve(performance.now());
    }

    setState(name, opts = {}) {
      const id = T.RESOLVE(name);
      if (!id) return false;
      const meta = T.STATES[id];
      if (id === "dragging") return this.play(id, { hold: Infinity, force: true });
      if (meta.priority >= 80) return this.play(id, { hold: opts.hold ?? 6000, force: true });
      const trans = meta.transient || opts.once;
      if (trans) {
        return this.play(id, {
          hold: opts.hold ?? meta.transient ?? 2400,
          at: opts.at,
          force: opts.force,
        });
      }
      if (opts.restart) this.sched.temp = [];
      return this.setMood(id);
    }

    setProgress(v) {
      this.progress = v == null ? null : clamp(v, 0, 1);
    }

    _badgeR() {
      const size = (ART.FORM_TIERS[this.formKind] || ART.FORM_TIERS.full).size || 1;
      return 232 * size;
    }

    _topK() {
      return smoothstep(clamp((this.formE - 0.02) / 0.80, 0, 1));
    }

    setForm(name, opts = {}) {
      const kind = ART.FORM_TIERS[name] ? name : "full";
      const next = kind === "full" ? 0 : 1;
      const now = performance.now();
      if (opts.immediate) {
        this.formE = this.formFrom = this.formTo = this.formTarget = next;
        this.formKind = this.formFromKind = kind;
        this.formDir = 0;
        this.formFlowDir = next > 0 ? 1 : -1;
        this.formSettle = null;
        this._morphBlinkFired = false;
      } else if (next !== this.formTarget) {
        this.formFrom = this.formE;
        this.formTo = next;
        this.formTarget = next;
        this.formAt = now;
        this.formFromKind = this.formKind;
        this.formKind = kind;
        this.formDir = next > this.formE ? 1 : -1;
        this.formFlowDir = this.formDir;
        this.formDur = opts.dur ?? (this.formDir > 0 ? (kind === "dot" ? 1.30 : 1.05) : 1.05);
        this.formSettle = null;
        this._morphBlinkFired = false;
      } else {
        this.formKind = kind;
        this.formFromKind = kind;
      }
      return this;
    }

    /* ------------------------------ actions ----------------------------- */

    hop(power = 1, gesture = null) {
      if (this.destroyed) return;
      // the takeoff dust fires from _update when body.step actually launches
      this.body.hop(power, gesture);
      this.emit("action", { type: "hop", power, gesture });
    }

    spinOnce(dir = 1, gesture = null) {
      if (this.destroyed) return;
      const d = gesture?.dir || dir;
      const r = this.body.spinOnce(d, gesture);
      // the Grok spin stays for the particles / overlay FX; the burger's own turn
      // spring sweeps the face across the bun (longitude), not the root
      this.engine?.spinOnce(1, r.dir);
      this.fx?.swirl(512, 512, { n: r.variant === "wild" ? 8 : r.variant === "plain" ? 3 : 4 });
      this.emit("action", { type: "spin", variant: r.variant, dir: r.dir });
    }

    wiggle(gesture = null) {
      if (this.destroyed) return;
      this.body.wiggle(gesture);
      this.fx?.shiver(512, 496, { n: 3 });
      this.emit("action", { type: "wiggle", power: gesture?.power ?? 1 });
    }

    burst(n = 18, kind = "confetti") {
      if (kind === "confetti") this.fx?.confetti(512, 250, { n, power: 1.15 });
      else this.fx?.puff(512, 870, { n, power: 0.9 });
    }

    emote(kind, opts = {}) {
      this.emoteLayer.show(kind, opts);
      this.emit("action", { type: "emote", kind });
    }

    /* ---------------------------- host sugar ---------------------------- */

    say(text, opts = {}) {
      this.play("notifying", { hold: opts.hold ?? 4400 });
      this._liveSay(text);
      this.emit("say", text);
      return this;
    }
    listen(on = true) { return on ? this.play("listening", { hold: Infinity }) : this.stop("listening"); }
    think(on = true) { return on ? this.play("thinking", { hold: Infinity }) : this.stop("thinking"); }
    search(on = true) { return on ? this.play("searching", { hold: Infinity }) : this.stop("searching"); }
    work(opts = {}) {
      if (opts.progress != null) this.setProgress(opts.progress);
      return this.play("progress", { hold: opts.hold ?? Infinity });
    }
    write(on = true) { return on ? this.play("writing", { hold: Infinity }) : this.stop("writing"); }
    send() { return this.play("sending"); }
    receive() { return this.play("receiving"); }
    upload(progress) {
      if (progress != null) this.setProgress(progress);
      return this.play("uploading", { hold: Infinity });
    }
    notify(text) {
      this.play("notifying");
      if (text) { this._liveSay(text); this.emit("say", text); }
      return this;
    }
    alert(text) {
      this.play("alerting", { hold: Infinity, force: true });
      if (text) { this._liveSay(text); this.emit("say", text); }
      return this;
    }
    celebrate() { return this.play("celebrate"); }
    succeed() { return this.play("celebrate"); }
    fail() {
      this.play("alerting", { hold: 900, force: true });
      setTimeout(() => { if (!this.destroyed) this.play("sad", { hold: 2600 }); }, 900);
      return this;
    }
    munch() {
      this.fx?.cheese(560, 556, { len: 170, max: 1.0 });
      if (this._topK() < 0.5) this.fx?.crumbs(512, 700, { n: 6 });
      this.emit("action", { type: "munch" });
      return this;
    }

    /* ----------------------------- settings ----------------------------- */

    setFollowPointer(v) {
      this.followPointer = !!v;
      this.engine?.setFollowPointer(this.followPointer);
    }
    setPaused(v) {
      this.paused = !!v;
      this._syncPaused();
    }
    _syncPaused() {
      const eff = this.paused || (this.pauseOffscreen && (this._offscreen || this._docHidden));
      if (eff === this._effectivePaused) return;
      this._effectivePaused = eff;
      if (eff) {
        this._pausedAt = performance.now();
        this.engine?.setPaused(true);
      } else {
        const now = performance.now();
        const delta = this._pausedAt > 0 ? Math.max(0, now - this._pausedAt) : 0;
        this._pausedAt = 0;
        if (delta > 0) this._rebaseClocks(delta);
        this.last = now;
        this.engine?.setPaused(false);
      }
    }
    _rebaseClocks(delta) {
      if (!delta || delta <= 0) return;
      this.t0 += delta;
      if (this.stateAt) this.stateAt += delta;
      if (this.formAt) this.formAt += delta;
      if (this.actAt) this.actAt += delta;
      if (this.mouthFx) {
        if (this.mouthFx.next) this.mouthFx.next += delta;
        if (this.mouthFx.at) this.mouthFx.at += delta;
        if (this.mouthFx.until) this.mouthFx.until += delta;
      }
      this.sched?.shift?.(delta);
      this.body?.shift?.(delta);
      const e = this.engine;
      if (e) {
        e.t0 += delta;
        e.stateAt += delta;
        if (Number.isFinite(e.eyeUntil)) e.eyeUntil += delta;
        if (Number.isFinite(e.blinkUntil)) e.blinkUntil += delta;
        if (Number.isFinite(e.gazeUntil)) e.gazeUntil += delta;
        if (Number.isFinite(e.winkUntil)) e.winkUntil += delta;
        if (Number.isFinite(e.trickAt)) e.trickAt += delta;
        if (e.celebrateAt >= 0) e.celebrateAt += delta;
        if (e.ctx && Number.isFinite(e.ctx.stAt)) e.ctx.stAt += delta;
      }
    }
    setDetail(level) {
      const next = level === "auto" ? detailFor(this.svg.getBoundingClientRect().width) : level;
      if (!DETAILS.includes(next) || next === this.detail) return this.detail;
      this.detail = next;
      this.svg.classList.toggle("detail-lite", next === "lite" || next === "icon");
      this.svg.classList.toggle("detail-icon", next === "icon");
      this.svg.dataset.detail = next;
      if (this.fx) this.fx.density = next === "full" ? 1 : next === "stage" ? 0.7 : next === "lite" ? 0.4 : 0;
      this.emoteLayer.detail = next;
      this.emit("detail", next);
      return next;
    }
    setGazeTarget(t) {
      if (t === "pointer") {
        this.gazeTargetExternal = "pointer";
        this.engine?.setGazeTarget(null);
        this.engine?.setFollowPointer(true);
      } else if (!t) {
        this.gazeTargetExternal = null;
        this.externalGaze = { x: 512, y: 505 };
        this.engine?.setGazeTarget(null);
      } else {
        this.gazeTargetExternal = "fixed";
        const vx = clamp(t.x, 0, 1024);
        const vy = clamp(t.y, 0, 1024);
        this.externalGaze = { x: vx, y: vy };
        // Engine gaze is in client coordinates. Convert through the *current*
        // viewBox so a zoomed camera still points at the requested spot.
        this.engine?.setGazeTarget(this._viewToClient(vx, vy));
      }
      return this;
    }

    _viewToClient(vx, vy) {
      const r = this.svg.getBoundingClientRect();
      const zoom = this.zoom || 1;
      const half = 512 / Math.max(zoom, 1);
      const minX = zoom > 1.0008 ? 512 - half : 0;
      const minY = zoom > 1.0008 ? 505 - half : 0;
      const size = zoom > 1.0008 ? half * 2 : 1024;
      return {
        x: r.left + ((vx - minX) / size) * r.width,
        y: r.top + ((vy - minY) / size) * r.height,
      };
    }
    setEmphasis(v) {
      this.emphasisOn = !!v;
      this.engine?.setEmphasis(this.emphasisOn);
    }
    setEyePreview(index) {
      this.engine?.setEyePreview(index);
      return this;
    }
    setMouth(preset) {
      this.mouthRig.set(preset);
      return this;
    }

    on(event, cb) {
      if (!this.events.has(event)) this.events.set(event, []);
      this.events.get(event).push(cb);
      return () => this.off(event, cb);
    }
    off(event, cb) {
      const list = this.events.get(event);
      if (!list) return;
      this.events.set(event, list.filter((f) => f !== cb));
    }
    emit(event, payload) {
      const list = this.events.get(event);
      if (list) for (const fn of list) fn(payload, this);
    }

    snapshot() {
      const s = this.engine ? this.engine.snapshot() : {};
      return {
        state: this.state,
        label: T.STATES[this.state]?.label || this.state,
        group: T.STATES[this.state]?.group,
        base: this.sched.base,
        temp: this.sched.temp.map((t) => t.id),
        force: this.sched.force?.id || null,
        progress: this.progress,
        eye: this.engine ? String(this.engine.eyeTo) : null,
        overlay: this.engine?.ovKind || null,
        overlayX: s.overlayX ?? 0,
        overlayMix: s.overlayMix ?? 1,
        zoom: this.zoom ?? 1,
        viewBox: this.svg.getAttribute("viewBox"),
        mouth: this.mouthRig.preset,
        detail: this.detail,
        palette: this.paletteId,
        form: this.formKind,
        squash: s.squash ?? 1,
        spin: s.spin ?? 0,
        turn: this.body ? this.body.turn.x : (this.engine?.spinTurn?.x ?? 0),
        gazeX: this.engine?.gazeX?.x ?? 0,
        frameMs: this.frameMs,
        body: this.body ? this.body.snapshot() : null,
      };
    }

    destroy() {
      this.destroyed = true;
      this.engine?.destroy();
      HUB.remove(this._onMove);
      window.removeEventListener("resize", this._ro);
      clearTimeout(this._clickTimer);
      clearTimeout(this._alertTimer);
      clearTimeout(this._liveTimer);
      // listeners bound to the host SVG must come off too: the element usually
      // outlives destroy() (re-mount into the same <svg>) and replaceChildren()
      // only removes nodes, not their event registrations.
      this.svg.removeEventListener("click", this._onClick);
      this.svg.removeEventListener("dblclick", this._onDbl);
      this.svg.removeEventListener("pointerdown", this._onDown);
      this.svg.removeEventListener("keydown", this._onKey);
      this.svg.replaceChildren();
      this._live?.remove();
      this.fx?.clear();
      this._sizeObs?.disconnect();
      this._ioObs?.disconnect();
      if (this._onVis) document.removeEventListener("visibilitychange", this._onVis);
      this._reduceMQ?.removeEventListener?.("change", this._onReduceChange);
      window.removeEventListener("pointermove", this._onWindowMove);
      window.removeEventListener("pointerup", this._onWindowUp);
      this.emit("destroy");
    }

    /* ------------------------------- input ------------------------------ */

    _markDirty() { this._rectDirty = true; }

    _bindPointer() {
      this._onMove = (e) => {
        if (!e) { this._rectDirty = true; return; }
        if (this._extDrag) return;
        if (this._rectDirty || !this._rect) {
          this._rect = this.svg.getBoundingClientRect();
          this._rectDirty = false;
        }
        const r = this._rect;
        if (!r.width) return;
        const cx = r.left + r.width / 2;
        const cy = r.top + r.height * 0.47;
        const rx = Math.max(r.width * 0.42, 48);
        const ry = Math.max(r.height * 0.42, 48);
        this.pointer = {
          x: clamp((e.clientX - cx) / rx, -1, 1),
          y: clamp((e.clientY - cy) / ry, -1, 1),
          at: performance.now(),
        };
      };
      HUB.add(this._onMove);
      this._ro = () => this._markDirty();
      window.addEventListener("resize", this._ro);
    }

    setExternalDrag(active, vx = 0, vy = 0) {
      if (this.destroyed) return this;
      if (active) {
        this._drag = null;
        this._extDrag = true;
        if (this.state !== "dragging") {
          this.play("dragging", { hold: Infinity, force: true });
        }
        this.body.dragMotion(vx, vy);
      } else if (this._extDrag) {
        this._extDrag = false;
        this._dragEndAt = performance.now();
        this.body.releaseDrag();
        this.sched.release(performance.now());
        this.sched._resolve(performance.now());
        this.emit("drop");
      }
      return this;
    }

    _observeSize() {
      const measure = () => {
        const w = this.svg.getBoundingClientRect().width;
        this.setDetail(detailFor(w));
        this._markDirty();
      };
      if (g.ResizeObserver) {
        this._sizeObs = new ResizeObserver(measure);
        this._sizeObs.observe(this.svg);
      }
      measure();
    }

    _observeVisibility() {
      if (!this.pauseOffscreen) return;
      if (g.IntersectionObserver) {
        this._ioObs = new IntersectionObserver((entries) => {
          if (this.destroyed) return;
          const entry = entries[entries.length - 1];
          if (!entry) return;
          this._offscreen = !entry.isIntersecting && entry.intersectionRatio === 0;
          this._syncPaused();
        }, { threshold: 0 });
        this._ioObs.observe(this.svg);
      }
      if (typeof document !== "undefined") {
        this._onVis = () => {
          if (this.destroyed) return;
          this._docHidden = !!document.hidden;
          this._syncPaused();
        };
        document.addEventListener("visibilitychange", this._onVis);
      }
    }

    _bindTap() {
      this._onClick = () => {
        // 拖拽松手后浏览器还会补发一次 click，这里把它和“单击跳跃”解耦
        if (this._drag?.moved || performance.now() - this._dragEndAt < 500) return;
        clearTimeout(this._clickTimer);
        this._clickTimer = setTimeout(() => {
          this.hop(1);
          this.fx.sparkles(512, 470, { n: 5, r0: 200, r1: 300 });
          this.emit("click");
        }, 190);
      };
      this._onDbl = (e) => {
        e.preventDefault?.();
        if (performance.now() - this._dragEndAt < 500) return;
        clearTimeout(this._clickTimer);
        this.spinOnce();
        this.emit("dblclick");
      };
      this.svg.addEventListener("click", this._onClick);
      this.svg.addEventListener("dblclick", this._onDbl);

      this._onDown = (e) => {
        if (this.nativeDrag || this._extDrag) return;
        this._drag = {
          x0: e.clientX,
          y0: e.clientY,
          lastX: e.clientX,
          lastY: e.clientY,
          lastT: performance.now(),
          moved: false,
        };
        this.svg.setPointerCapture?.(e.pointerId);
        this._markDirty();
      };
      this._onWindowMove = (e) => {
        const d = this._drag;
        if (!d || this._extDrag) return;
        const dx = e.clientX - d.x0;
        const dy = e.clientY - d.y0;
        if (!d.moved && Math.hypot(dx, dy) < 7) return;
        d.moved = true;
        const now = performance.now();
        const dtm = Math.max(1, now - d.lastT) / 1000;
        const vx = (e.clientX - d.lastX) / dtm / 600;
        const vy = (e.clientY - d.lastY) / dtm / 600;
        d.lastX = e.clientX;
        d.lastY = e.clientY;
        d.lastT = now;
        if (this.state !== "dragging") this.play("dragging", { hold: Infinity, force: true });
        this.body.drag({
          angle: clamp(dx / 8, -24, 24),
          vel: clamp(vx, -1.6, 1.6),
          vx: clamp(vx, -1.6, 1.6),
          vy: clamp(vy, -1.6, 1.6),
          dx: clamp(dx, -140, 140),
          dy: clamp(dy, -110, 110),
        });
        this.emit("drag", { dx, dy });
      };
      this._onWindowUp = () => {
        const d = this._drag;
        if (!d) return;
        this._drag = null;
        if (d.moved) {
          this._dragEndAt = performance.now();
          this.body.releaseDrag();
          this.sched.release(performance.now());
          this.sched._resolve(performance.now());
          // 松手后只回到基础状态，不再强制进入 bouncing（拖动/弹跳解耦）
          this.emit("drop");
        }
      };
      this.svg.addEventListener("pointerdown", this._onDown);
      window.addEventListener("pointermove", this._onWindowMove, { passive: true });
      window.addEventListener("pointerup", this._onWindowUp);
    }

    _bindKeys() {
      this._onKey = (e) => {
        switch (e.key) {
          case " ":
          case "Enter":
            e.preventDefault();
            this.hop(1);
            break;
          case "r":
          case "R":
            this.spinOnce();
            break;
          case "ArrowLeft":
          case "ArrowRight":
          case "ArrowUp":
          case "ArrowDown": {
            e.preventDefault();
            const gx = this.gazeTargetExternal === "fixed" ? this.externalGaze.x : 512;
            const gy = this.gazeTargetExternal === "fixed" ? this.externalGaze.y : 505;
            const dx = e.key === "ArrowLeft" ? -60 : e.key === "ArrowRight" ? 60 : 0;
            const dy = e.key === "ArrowUp" ? -60 : e.key === "ArrowDown" ? 60 : 0;
            this.setGazeTarget({ x: gx + dx, y: gy + dy });
            break;
          }
          case "Escape":
            this.sched.temp.length = 0;
            this.sched.clearForce(null);
            this.sched._resolve(performance.now());
            break;
          default:
            break;
        }
      };
      this.svg.addEventListener("keydown", this._onKey);
    }

    /* -------------------------------- loop ------------------------------ */

    _update(now, dt) {
      if (this.destroyed) return;
      this.last = now;
      dt = clamp(dt, 0.001, 0.05);
      this.sched?.tick(now);

      if (this.reduceMotion) {
        // reduced motion: the full ↔ replica morph lands in one frame instead
        // of easing for formDur (the rest of the reduce behaviour lives in the
        // vendored engine and src/burger/body-*)
        this.formE = this.formFrom = this.formTo;
        this.formAt = now;
        this.formFromKind = this.formKind;
        this.formDir = 0;
        this.formSettle = null;
        this._morphBlinkFired = false;
      } else {
        const fu = clamp((now - this.formAt) / (this.formDur * 1000), 0, 1);
        this.formE = lerp(this.formFrom, this.formTo, fu);
        if (fu >= 1 && (this.formFromKind !== this.formKind || this.formDir !== 0)) {
          // morph finished: from-kind must not linger as "replica", or skin
          // hooks that gate on it (faceTurn) would keep the returning full
          // burger's eyes on the flat disc anchor instead of the bun ring.
          this.formSettle = { kind: this.formKind === "full" ? "full" : "dot", at: now };
          this.formFromKind = this.formKind;
          this.formDir = 0;
          this._morphBlinkFired = false;
        }
        if (this.art.morphBlink > 0.5 && !this._morphBlinkFired && this.engine) {
          this._morphBlinkFired = true;
          g.GROK_EYES?.queueBlink?.(this.engine.blinkQueue, now);
        }
      }
      this._formBump = Math.sin(Math.PI * clamp(this.formE / 0.92, 0, 1));

      // queued mood action (fires after the little pre-action beat)
      if (this.actAt && now >= this.actAt) {
        this.actAt = 0;
        const fn = this.actFn;
        this.actFn = null;
        fn?.();
      }

      // old scheduler wants: the body owns hop/spin/wiggle/nod again
      const busy = !!this.body.trick || this.body.jumpY < -1;
      const want = this.reduceMotion ? null : this.sched.wantsTick(now, busy);
      if (want) {
        if (want.do === "hop") this.hop(want.power ?? 0.7);
        else if (want.do === "spin") this.spinOnce(1);
        else if (want.do === "wiggle") this.wiggle();
        else if (want.do === "nod") this.body.ctx.nodAt = now;
      }

      const top = this._topK();
      const t = (now - this.t0) / 1000;
      const frame = this.body.step(now, dt, {
        t,
        top,
        pointer: this.pointer,
        followPointer: this.followPointer && !this._extDrag,
        emphasis: this.engine?.emphasisBlend ?? 0,
      });
      this.bodyFrame = frame;

      // mirror back into the engine so snapshot()/snap.mjs read the same values
      const e = this.engine;
      if (e) {
        e.spin.x = frame.spin;
        e.spin.v = 0;
        e.tx.x = frame.tx / FM.K;
        e.tx.v = 0;
        e.ty.x = frame.ty / FM.K;
        e.ty.v = 0;
        e.squash.x = frame.squash;
        e.squash.v = 0;
      }

      const meta = T.STATES[this.state];
      this.blush.t = frame.pose.blush ?? meta?.blush ?? 0;
      stepSpring(this.blush, 4.0, 0.8, dt);

      // takeoff dust + landing feedback (old _update / _land FX gags)
      if (frame.launched > 0.45 && this.detail !== "icon" && top < 0.5) {
        this.fx?.puff(512, 870, {
          n: 4 + Math.round(4 * frame.launched),
          power: 0.3 + 0.6 * frame.launched,
          ring: frame.launched > 0.7,
        });
      }
      if (frame.landImpact > 0) this._landFx(frame, top);

      for (const em of this._emotes) {
        if (now >= em.next) {
          this.emoteLayer.show(em.kind, { hold: em.hold });
          if (em.every) {
            const [a, b] = em.every;
            em.next = now + rand(a, b);
          } else {
            em.next = Infinity;
          }
        }
      }

      const mGeo = {
        w: 48 + Math.sin(t * 1.2) * 1.5,
        curve: 12 + Math.sin(t * 1.6) * 3 * (this._formBump || 1),
        weight: 12,
        open: 1 - 0.1 * this.blush.x,
      };
      const mfx = this.mouthFx;
      if (mfx) {
        if (!mfx.active && now >= mfx.next) {
          mfx.active = true;
          mfx.at = now;
          mfx.until = now + mfx.dur;
          if (mfx.kind === "yawn") {
            this.mouthRig.set("yawn");
            // 哈欠前半段轻轻抬头，像深吸一口气
            this.body.headY.v -= 6;
          }
        }
        const u = mfx.active ? clamp((now - mfx.at) / mfx.dur, 0, 1) : 0;
        const env = mfx.active ? Math.sin(Math.PI * u) : 0;
        if (mfx.kind === "pucker") {
          // 平嘴 → 抿嘴拉长（更宽、更细）→ 恢复平嘴
          mGeo.w *= 1 + 0.35 * env;
          mGeo.weight = 12 * (1 - 0.3 * env);
        } else if (mfx.kind === "yawn") {
          // 哈欠：嘴从半张撑到最大，再慢慢合上
          mGeo.open = 0.35 + 0.7 * env - 0.1 * this.blush.x;
        }
        if (mfx.active && now >= mfx.until) {
          mfx.active = false;
          if (mfx.kind === "yawn") this.mouthRig.set(T.STATES[this.state]?.mouth || "line");
          mfx.next = now + rand(mfx.every[0], mfx.every[1]);
        }
      }
      this.mouthRig.update(dt, t, mGeo);
      this.emoteLayer.update(t, dt);
      this.fx.update(dt);
    }

    _landFx(frame, top) {
      const impact = frame.landImpact;
      this.emit("action", { type: "land", impact });
      if (this.detail === "icon") return;
      const k = clamp(impact / 1400, 0.2, 1);
      if (top > 0.5) {
        // seen from above there is no floor to kick: a flat ring ripple instead
        const r = this._badgeR();
        this.fx.ripple(512 + frame.tx, 505 + frame.ty, {
          n: 2,
          power: 0.5 + 0.6 * k,
          r0: r * 0.95,
          r1: r * 1.6,
          w: 9,
          o: 0.5,
          max: 0.7,
        });
      } else {
        this.fx.puff(512, 872, { n: Math.round(3 + 5 * k), power: 0.4 + 0.8 * k });
      }
    }

    _paintBody(ctx) {
      const now = ctx.now;
      const t = (now - this.t0) / 1000;
      const frame = this.bodyFrame || this.body.frame;
      const top = this._topK();
      const K = FM.K;

      // replica states hand the whole body to Grok's lifecycle motion (wre,
      // aX, wl) — but only once the disc is fully formed and the prop is live
      const replicaInvolved = this.formKind === "replica" || this.formFromKind === "replica";
      const replicaK = replicaInvolved
        ? clamp(ctx.yl, 0, 1) * smoothstep(clamp((this.formE - 0.74) / 0.26, 0, 1))
        : 0;
      // Every vendored overlay prop is drawn around the *small* Grok body
      // (`sx = bodyW + wre·yl`), so any state with a live overlay must shrink
      // the art to the prop radius or the props vanish behind the bun.
      // full/orb states keep their own pose tx/ty/rot/matrix; only the scale
      // follows Grok. Replica additionally hands the whole tuple to Grok.
      const overlayK = clamp(ctx.yl, 0, 1);
      const shrinkK = replicaInvolved ? replicaK : overlayK;

      let tx = frame.tx;
      let ty = frame.ty;
      let rot = frame.rot;
      let scx = lerp(frame.scale, ctx.sx, shrinkK);
      let scy = lerp(frame.scale, ctx.sy, shrinkK);
      let m11 = frame.m11;
      let m12 = frame.m12;
      let m22 = frame.m22;
      if (replicaK > 0) {
        tx = lerp(tx, ctx.tx * K, replicaK);
        ty = lerp(ty, ctx.ty * K, replicaK);
        rot = lerp(rot, ctx.rot, replicaK);
        m11 = lerp(m11, 1, replicaK);
        m12 = lerp(m12, 0, replicaK);
        m22 = lerp(m22, 1, replicaK);
      }
      const spinY = lerp(lerp(552, 505, top), 505, shrinkK);
      const pivotY = lerp(lerp(G.groundY, 505, top), 505, shrinkK);
      // the old front body scaled about x=0 (it only mattered when scale != 1);
      // overlay / top-view bodies scale about the disc centre 512,505 instead
      const axc = 512 * (1 - scx) * shrinkK;

      const B =
        `translate(${tx.toFixed(2)} ${ty.toFixed(2)}) ` +
        `rotate(${rot.toFixed(3)} ${G.cx} ${spinY.toFixed(1)}) ` +
        `translate(${axc.toFixed(3)} 0) ` +
        `translate(0 ${pivotY.toFixed(1)}) ` +
        `scale(${scx.toFixed(4)} ${scy.toFixed(4)}) ` +
        `matrix(${m11.toFixed(4)} ${m12.toFixed(4)} ${m12.toFixed(4)} ${m22.toFixed(4)} 0 0) ` +
        `translate(0 -${pivotY.toFixed(1)})`;

      let formSettle = null;
      if (this.formSettle) {
        const age = (now - this.formSettle.at) / 1000;
        if (age < 1.2) formSettle = { kind: this.formSettle.kind, age };
        else this.formSettle = null;
      }

      this.art.paint({
        formE: this.formE,
        formKind: this.formKind,
        formFromKind: this.formFromKind,
        formDir: this.formDir,
        formFlowDir: this.formFlowDir,
        formSettle,
        bodyXform: B,
        body: frame,
        top,
        mt: t,
        blush: this.blush.x,
        mouthScale: 1 - 0.08 * (this._formBump || 0),
        // old face rig channels: longitude, pitch, gaze (burger px — the raw
        // Grok gaze reads as old px once the eye input is calibrated above),
        // trick gaze
        phi: frame.phi,
        pitch: frame.pitch,
        gazeX: this.engine?.gazeX.x ?? 0,
        gazeY: this.engine?.gazeY.x ?? 0,
        trickGaze: frame.trickGaze,
      });

      // Shared face gate for the Grok eyes (skin hooks eyeOverlayX/eyeReveal).
      // Works for both minimal `dot` and `replica` morphs so eyes and mouth fade
      // in and out in lockstep.
      this._faceGate = (this.art.faceAbstract || 0) > 0.001;
      this._faceHidden = (this.art.faceAbstract || 0) > 0.99;

      // Eyes = B ∘ H ∘ translate(0 faceD). B applies once (shared with root);
      // H + faceD come from art.paint and must be read *after* it runs. The
      // rightmost translate is the only place faceD reaches the eyes — the
      // mouth/blush get it through orbit(featY + faceD).
      this._eyeXform =
        B + " " + (this.art.headXform || "") +
        " translate(0 " + (this.art.faceD || 0).toFixed(2) + ")";

      // Grok's body opacity: dim while the "dots" pulse is between slots, fade
      // for standby. Body-owned poses keep their own alpha outside replica.
      const grokAlpha = (1 - (1 - ctx.ov.rX.tone) * ctx.ov.Lee) * (1 - ctx.ov.fade);
      const alpha = clamp(lerp(frame.alpha, grokAlpha, shrinkK), 0.05, 1);
      this.art.el.root.setAttribute("opacity", alpha.toFixed(3));
      this.grok.eyePose.setAttribute("opacity", alpha.toFixed(3));
      // an active overlay takes the face away (Grok hides eyes at overlayX >= 0.5;
      // the burger's mouth/blush follow the same rule)
      if (ctx.yl > 0.5) this.art.el.face.style.display = "none";
      else this.art.el.face.style.display = "";
    }

    _renderDecor(now, dt) {
      const t = (now - this.t0) / 1000;
      this.mouthRig.update(dt || 0.016, t, { w: 48, curve: 12, weight: 12, open: 1 });
      this.fx?.update(dt || 0.016);
    }
  }

  BurgerCharacter.rollHop = g.BURGER_TRICKS?.rollHop;
  BurgerCharacter.rollWiggle = g.BURGER_TRICKS?.rollWiggle;
  BurgerCharacter.rollSpin = g.BURGER_TRICKS?.rollSpin;
  BurgerCharacter.detailFor = detailFor;
  BurgerCharacter.DETAILS = DETAILS;
  BurgerCharacter.FORM_TIERS = ART.FORM_TIERS;

  g.BurgerCharacter = BurgerCharacter;
})(window);
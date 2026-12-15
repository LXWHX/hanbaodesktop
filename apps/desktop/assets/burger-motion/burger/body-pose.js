/* L3 — hamburger body poses: 22 parametric prototypes, looked up by the state
   table. Restored from burger-motion-pre-1to1-2026-12-01/src/pose.js; the Grok
   engine still owns eyes, overlay and FX, so this file deliberately has no
   GAZE table (src/grok/pose.js nextGaze is the single gaze source). */
(function (g) {
  const { rand, sign, clamp, lerp, smoothstep } = g.BURGER_MATH;

  // Occasional nod / tilt, scheduled inside the state context.
  function nod(now, ctx, dur, gap) {
    if (now >= (ctx.nodAt || 0)) {
      ctx.nodAt = now + rand(gap[0], gap[1]);
      ctx.nodEnd = now + dur;
    }
    if (now < (ctx.nodEnd || 0)) {
      const u = 1 - (ctx.nodEnd - now) / dur;
      return Math.sin(u * Math.PI);
    }
    return 0;
  }

  function base() {
    return {
      spin: 0, tx: 0, ty: 0, squash: 1, head: 0,
      eyeOpen: 1, happy: 0, blush: 0,
      mw: 48, ms: 12, mt: 12,
      gazeBX: 0, gazeBY: 0, faceYaw: 0, facePitch: 0,
      scale: 1, alpha: 1,
      mouth: null,
      overlayParams: null,
    };
  }

  const POSE_KEYS = [
    "spin", "tx", "ty", "squash", "head", "eyeOpen", "happy", "blush",
    "mw", "ms", "mt", "gazeBX", "gazeBY", "faceYaw", "facePitch",
    "scale", "alpha",
  ];

  function blendPose(a, b, k) {
    const out = {};
    for (const key of POSE_KEYS) {
      const av = a[key] ?? (key === "scale" || key === "alpha" || key === "squash" ? 1 : 0);
      const bv = b[key] ?? (key === "scale" || key === "alpha" || key === "squash" ? 1 : 0);
      out[key] = av + (bv - av) * k;
    }
    out.mouth = b.mouth;
    out.overlayParams = b.overlayParams;
    return out;
  }

  const PRESETS = {};

  /* --------------------------------------------------------------- still */
  // 完全静止：点形态的身体交给 overlay FX 驱动，pose 不跟 FX 抢身体。
  // 全局呼吸层（applyPose 里的 squash 微幅）仍然保留。
  PRESETS.still = () => base();

  /* ------------------------------------------------------------- breathe */
  PRESETS.breathe = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const amp = p.amp ?? 1;
    const sp = p.speed ?? 1;
    const yaw = p.yaw ?? 1;
    o.spin = Math.sin(t * 0.5 * sp) * 2.2 * amp + Math.sin(t * 0.17) * 1.1 * amp;
    o.tx = Math.sin(t * 0.3) * 3.4 * amp;
    o.ty = Math.sin(t * 1.05 * sp) * 3.2 * amp;
    o.squash = 1 + Math.sin(t * 1.05 * sp) * 0.016 * amp;
    o.faceYaw = Math.sin(t * 0.31) * 0.12 * yaw;
    o.facePitch = Math.sin(t * 0.23) * 0.05 * yaw;
    return o;
  };

  /* --------------------------------------------------------------- sleep */
  PRESETS.sleep = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const sink = p.sink ?? 1;
    const br = p.breath ?? 1;
    o.ty = (12 + Math.sin(t * 0.6) * 3.6 * br) * sink;
    o.spin = -7 * sink + Math.sin(t * 0.3) * 2.6;
    o.tx = -2.2 * sink;
    o.squash = 0.982 + Math.sin(t * 0.6) * 0.01 * br;
    o.faceYaw = -0.07 * sink;
    o.facePitch = -0.16 * sink;
    o.eyeOpen = 0.94;
    if (p.wake) {
      //睁开眼睛、抬起身子、左右看看
      const k = smoothstep(dt / 1.35);
      o.ty *= 1 - k * 0.92;
      o.spin *= 1 - k * 0.4;
      o.tx *= 1 - k * 0.6;
      o.squash = lerp(o.squash, 1.008, k);
      o.eyeOpen = lerp(0.55, 1.12, k);
      o.facePitch = lerp(-0.16, 0.04, k);
      o.faceYaw = lerp(-0.07, Math.sin(t * 1.4) * 0.22, k);
      o.blush = 0.3 * k;
      o.head = Math.sin(t * 2.2) * 2.5 * k;
    }
    return o;
  };

  /* ---------------------------------------------------------------- peer */
  PRESETS.peer = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const tiltK = p.tilt ?? 1;
    const lean = p.lean ?? 1;
    // hold-and-tip: tanh plateaus read as "hmm, what's that?"
    const tip = Math.tanh(Math.sin(t * 0.6) * 2.4);
    const perk = nod(now, ctx, p.dur ?? 360, p.nod ?? [2000, 3800]);
    o.spin = 10 * tiltK * tip + Math.sin(t * 1.35) * 0.7 + perk * 3.5;
    o.head = tip * 5.5 + perk * 2.5;
    o.tx = (3.6 * tip + Math.sin(t * 0.5) * 1.3) * lean;
    o.ty = (-3.4 - Math.sin(t * 0.85) * 1.4 - perk * 3.2) * lean;
    o.squash = 0.992 + perk * 0.012;
    o.eyeOpen = 1.2 + perk * 0.07;
    o.blush = 0.12;
    o.gazeBX = tip * 9;
    o.gazeBY = -4.5 - perk * 1.5;
    o.faceYaw = tip * 0.18 * tiltK;
    o.facePitch = -0.03;
    return o;
  };

  /* -------------------------------------------------------------- bounce */
  PRESETS.bounce = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const f = p.speed ?? 2.2;
    const b = Math.abs(Math.sin(t * f * 2.35 / 2.2));
    o.ty = -b * (p.lift ?? 10);
    o.squash = 1 + Math.sin(t * f) * (p.squash ?? 0.03);
    o.spin = Math.sin(t * f * 0.51) * (p.sway ?? 6);
    o.happy = 1;
    o.blush = 0.55;
    o.faceYaw = Math.sin(t * f * 0.51) * 0.1;
    o.eyeOpen = 1.06;
    return o;
  };

  /* -------------------------------------------------------------- flinch */
  PRESETS.flinch = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const k = Math.exp(-dt * (p.decay ?? 2.2));
    o.ty = -(p.height ?? 22) * k;
    o.spin = Math.sin(t * (p.shake ?? 9)) * 3.2 * k;
    o.squash = dt < 0.18 ? 1.07 : 1;
    o.eyeOpen = 1.3;
    o.blush = 0.2;
    o.facePitch = 0.07 * k;
    // a slow trembling tail keeps fear alive after the first pop
    if ((p.decay ?? 2.2) > 2.6) {
      o.tx = Math.sin(t * 13) * 2.6 * (0.4 + 0.6 * k);
      o.spin += Math.sin(t * 17) * 2.2 * k;
    }
    return o;
  };

  /* ------------------------------------------------------------ leanSide */
  PRESETS.leanSide = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const tilt = p.tilt ?? 1;
    const back = p.back ?? 0;
    o.spin = tilt * (9 + Math.sin(t * 0.4) * 3);
    o.tx = tilt * (6 + Math.sin(t * 0.5) * 1.6);
    o.ty = 4 + back * 4 + Math.sin(t * 0.9) * 1.8;
    o.head = tilt * 4.5;
    o.faceYaw = tilt * 0.16;
    o.facePitch = -0.04 - back * 0.12;
    o.eyeOpen = 0.94;
    o.gazeBX = tilt * -7;
    o.gazeBY = 2.4;
    o.blush = 0.08;
    return o;
  };

  /* --------------------------------------------------------------- shake */
  PRESETS.shake = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const amp = p.amp ?? 1;
    const f = p.freq ?? 10;
    const decay = p.decay ? Math.exp(-dt * p.decay) : 1;
    const tremble = (0.55 + 0.45 * Math.abs(Math.sin(t * 0.9)));
    o.spin = Math.sin(t * f) * 3.4 * amp * tremble * decay;
    o.tx = Math.sin(t * f * 1.31) * 3.2 * amp * tremble * decay;
    o.ty = Math.sin(t * f * 0.77) * 2.4 * amp * decay;
    o.head = Math.sin(t * f * 0.9) * 2.6 * amp * decay;
    o.squash = 1 + Math.sin(t * f * 1.1) * 0.02 * amp;
    o.eyeOpen = 1.12;
    o.blush = 0.2;
    return o;
  };

  /* --------------------------------------------------------------- slump */
  PRESETS.slump = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const sink = p.sink ?? 10;
    const br = p.breath ?? 1;
    o.ty = sink + Math.sin(t * 0.6 * br) * 2.4;
    o.spin = -6 + Math.sin(t * 0.24) * 2;
    o.tx = -2.6;
    o.squash = 0.984 + Math.sin(t * 0.6 * br) * 0.008;
    o.eyeOpen = p.lid ?? 0.4;
    o.faceYaw = -0.05;
    o.facePitch = -0.14;
    o.gazeBY = 5;
    o.head = Math.sin(t * 0.5) * 1.6;
    return o;
  };

  /* --------------------------------------------------------------- think */
  PRESETS.think = (t, dt, now, ctx, p = {}) => {
    const o = base();
    o.spin = -10 + Math.sin(t * 0.4) * 5;
    o.tx = -7 + Math.sin(t * 0.28) * 2.6;
    o.ty = -5 + Math.sin(t * 0.8) * 2;
    o.eyeOpen = 0.9;
    o.faceYaw = p.yaw ?? 0.17;
    o.facePitch = p.pitch ?? 0.14;
    // 每 2–4 秒左右扫一下，像在翻找答案
    const s = nod(now, ctx, 1200, [2600, 4600]);
    o.gazeBX = -Math.cos(t * 0.9) * 7 * (p.scan ?? 1) + s * sign();
    o.gazeBY = -8;
    o.head = Math.sin(t * 0.5) * 2.2;
    return o;
  };

  /* ---------------------------------------------------------------- scan */
  PRESETS.scan = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const f = p.freq ?? 1;
    const s = Math.sin(t * 1.3 * f);
    const tip = Math.tanh(s * 2.2);
    o.spin = tip * 12 * (p.follow ?? 1);
    o.tx = tip * 7 * (p.follow ?? 1);
    o.ty = -3 + Math.sin(t * 1.1) * 1.6;
    o.head = tip * 6;
    o.faceYaw = tip * 0.3 * (p.follow ?? 1);
    o.facePitch = -0.02 + Math.sin(t * 0.7) * 0.05;
    o.gazeBX = tip * 13;
    o.gazeBY = -2 + Math.sin(t * 2.1) * 2;
    o.eyeOpen = 1.06;
    return o;
  };

  /* ---------------------------------------------------------------- work */
  PRESETS.work = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const pace = p.pace ?? 1;
    const lean = p.lean ?? 1;
    o.facePitch = 0.16 * lean;
    o.faceYaw = Math.sin(t * 0.4) * 0.05;
    o.tx = -2 * lean;
    o.ty = 2 - Math.abs(Math.sin(t * 1.6 * pace)) * 3 * lean;
    o.squash = 0.994 + Math.sin(t * 1.6 * pace) * 0.008;
    const k = nod(now, ctx, 260, [1400, 2600]);
    o.spin = Math.sin(t * 0.6) * 2 + k * 2.4 * (p.nod ?? 1);
    o.head = k * 3;
    o.eyeOpen = 0.96;
    o.gazeBY = 6;
    o.gazeBX = Math.sin(t * 0.8) * 5;
    return o;
  };

  /* ---------------------------------------------------------------- type */
  PRESETS.type = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const k = Math.abs(Math.sin(t * 6.4 * (p.nod ?? 1)));
    o.ty = 3 + k * 2.6 * (p.down ?? 1);
    o.head = k * 2.2;
    o.facePitch = 0.2;
    o.faceYaw = 0.06;
    o.gazeBY = 9;
    o.gazeBX = Math.sin(t * 5.1) * 1.8;
    o.squash = 0.996 + k * 0.004;
    o.spin = Math.sin(t * 1.2) * 1.6;
    o.eyeOpen = 0.9;
    return o;
  };

  /* -------------------------------------------------------------- travel */
  PRESETS.travel = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const dir = p.dir ?? 1;
    const hold = p.hold ? 1 : 0;
    const k = hold ? 0.55 + 0.45 * Math.sin(t * 1.2) : smoothstep(dt / 1.4);
    o.tx = dir * 16 * k;
    o.ty = -8 * (p.lift ?? 1) * k;
    o.squash = 1 + 0.024 * k;
    o.spin = dir * 6 * k;
    o.faceYaw = dir * 0.2 * k;
    o.facePitch = dir * 0.05;
    o.eyeOpen = 1.1;
    if (!hold) {
      const f = smoothstep((dt - 0.5) / 0.9);
      o.ty += f * 4;
      o.squash = lerp(o.squash, 0.99, f);
    }
    return o;
  };

  /* --------------------------------------------------------------- spawn */
  PRESETS.spawn = (t, dt, now, ctx) => {
    const o = base();
    const k = smoothstep(dt / 1.1);
    o.scale = lerp(0.3, 1, k);
    o.alpha = clamp(dt / 0.35, 0, 1);
    o.ty = (1 - k) * 40;
    o.squash = 1 + Math.sin(dt * 9) * 0.05 * (1 - k);
    o.eyeOpen = lerp(1.5, 1, k);
    o.facePitch = -0.1 * (1 - k);
    o.blush = 0.25 * k;
    o.spin = Math.sin(dt * 3) * 4 * (1 - k);
    return o;
  };

  /* ------------------------------------------------------------- deflate */
  PRESETS.deflate = (t, dt, now, ctx) => {
    const o = base();
    const k = smoothstep(dt / 1.4);
    o.squash = lerp(1, 0.86, k);
    o.ty = lerp(0, 26, k);
    o.alpha = lerp(1, 0.55, k);
    o.eyeOpen = lerp(1, 0.15, k);
    o.facePitch = lerp(0, -0.2, k);
    o.spin = Math.sin(t * 0.8) * 1.6 * (1 - k);
    o.head = -4 * k;
    return o;
  };

  /* ---------------------------------------------------------------- drag */
  PRESETS.drag = (t, dt, now, ctx) => {
    const o = base();
    const d = ctx.drag || { angle: 0, vel: 0, vx: 0, vy: 0 };
    const vx = d.vx ?? d.vel ?? 0;
    const vy = d.vy ?? 0;
    const spd = Math.hypot(vx, vy);
    o.spin = clamp(vx * 20 + (d.desktop ? 0 : (d.angle || 0) * 0.35), -24, 24);
    o.head = clamp(vx * 16, -16, 16);
    o.tx = clamp(-vx * 12, -22, 22);
    o.ty = -6 + clamp(-vy * 12, -18, 18) + Math.sin(t * 2.4) * 2;
    o.squash = 1 + clamp(Math.abs(vy) * 0.06 - Math.abs(vx) * 0.02, -0.05, 0.08);
    o.eyeOpen = 1.22 + clamp(spd * 0.1, 0, 0.14);
    o.gazeBX = clamp(vx * 18, -16, 16);
    o.gazeBY = clamp(vy * 14 + 2, -14, 14);
    o.faceYaw = clamp(vx * 0.36, -0.34, 0.34);
    o.facePitch = clamp(-vy * 0.28, -0.26, 0.26);
    o.blush = 0.18 + clamp(spd * 0.14, 0, 0.22);
    return o;
  };

  /* ---------------------------------------------------------- dropBounce */
  PRESETS.dropBounce = (t, dt, now, ctx) => {
    const o = base();
    const k = Math.exp(-dt * 3.4);
    const hop = Math.abs(Math.sin(dt * 9)) * k;
    o.ty = -hop * 26;
    o.squash = 1 + Math.cos(dt * 9) * 0.05 * k;
    o.eyeOpen = 1.15;
    o.spin = Math.sin(dt * 7) * 3 * k;
    o.blush = 0.25;
    return o;
  };

  /* ----------------------------------------------------------------- pop */
  PRESETS.pop = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const k = Math.exp(-dt * 4);
    o.scale = 1 + 0.06 * Math.sin(dt * 16) * k;
    o.ty = -Math.abs(Math.sin(dt * 11)) * 10 * k;
    o.spin = Math.sin(dt * 14) * 4 * k;
    o.eyeOpen = 1.2;
    o.squash = 1 + Math.sin(dt * 18) * 0.03 * k;
    o.facePitch = 0.02;
    return o;
  };

  /* ---------------------------------------------------------------- sway */
  PRESETS.sway = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const sp = p.speed ?? 1.4;
    const amp = p.amp ?? 1;
    o.spin = Math.sin(t * sp) * 9 * amp;
    o.tx = Math.sin(t * sp) * 5 * amp;
    o.ty = Math.sin(t * sp * 2) * 3 * amp;
    o.head = Math.sin(t * sp) * 5 * amp;
    o.squash = 1 + Math.sin(t * sp * 2) * 0.014;
    o.faceYaw = Math.sin(t * sp) * 0.14 * (p.tilt ?? 1);
    o.gazeBX = Math.sin(t * sp) * 7;
    o.blush = 0.2;
    o.mouth = null;
    return o;
  };

  /* ------------------------------------------------------------- chestUp */
  PRESETS.chestUp = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const lift = p.lift ?? 1;
    o.ty = -7 * lift + Math.sin(t * 1.1) * 1.8;
    o.squash = 1 + 0.02 * lift + Math.sin(t * 1.1) * 0.008;
    o.spin = Math.sin(t * 0.7) * 2.4;
    o.facePitch = -0.1;
    o.eyeOpen = 1.08;
    o.blush = 0.25;
    o.head = -3;
    return o;
  };

  /* -------------------------------------------------------------- wobble */
  PRESETS.wobble = (t, dt, now, ctx, p = {}) => {
    const o = base();
    const sp = p.speed ?? 0.8;
    const amp = p.amp ?? 1;
    o.spin = Math.sin(t * sp) * 7 * amp;
    o.head = Math.sin(t * sp * 1.3) * 6 * amp;
    o.faceYaw = Math.sin(t * sp) * 0.2 * amp;
    o.tx = Math.sin(t * sp * 0.7) * 3;
    o.ty = 2;
    o.eyeOpen = 0.98;
    o.gazeBX = Math.sin(t * 1.7) * 8;
    o.gazeBY = -3;
    o.blush = 0.05;
    return o;
  };

  /* --------------------------------------------------------------- apply */

  function applyPose(stateId, t, dtState, now, ctx) {
    const T = g.BURGER_TABLES;
    const cfg = T.STATES[stateId] || T.STATES.idle;
    const fn = PRESETS[cfg.pose.preset] || PRESETS.breathe;
    const o = fn(t, dtState, now, ctx, cfg.pose) || base();
    // global breathing layer, always present but very subtle
    o.squash *= 1 + Math.sin(t * 1.05) * 0.004;
    // table-level extras: the state can pin the mouth and raise the blush.
    // A preset may add motion-driven blush on top, but must not undercut a
    // state that declares more (e.g. `shy` blush 1 vs leanSide's 0.08 base).
    if (!o.mouth) o.mouth = cfg.mouth;
    if (o.blush < cfg.blush) o.blush = cfg.blush;
    return o;
  }

  g.BURGER_BODY_POSE = { PRESETS, applyPose, blendPose, POSE_KEYS, base, nod };
})(window);
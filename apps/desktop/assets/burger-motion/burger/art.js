/* L3 — burger silhouette: SVG construction + the front→top-view morph.
   The animation itself is driven by src/grok/engine.js; this file only paints
   the burger art for the pose channels the engine hands over. */
(function (g) {
  const M = g.BURGER_MATH;
  const T = g.BURGER_TABLES;
  const { clamp, lerp, smoothstep, smoothSegments, easeInOutCubic } = M;
  const G = T.GEO;

  const BUN_D =
    "M180 562C180 336 296 258 512 258C728 258 844 336 844 562" +
    "C844 600 812 624 774 634C712 650 640 652 512 652" +
    "C384 652 312 650 250 634C212 624 180 600 180 562Z";

  const BOTTOM_D =
    "M202 732C202 664 324 640 512 640C700 640 822 664 822 732" +
    "C822 806 690 860 512 860C334 860 202 806 202 732Z";

  const BUN_P0 = [180, 562];
  const BUN_SEGS = [
    [[180, 336], [296, 258], [512, 258]],
    [[728, 258], [844, 336], [844, 562]],
    [[844, 600], [812, 624], [774, 634]],
    [[712, 650], [640, 652], [512, 652]],
    [[384, 652], [312, 650], [250, 634]],
    [[212, 624], [180, 600], [180, 562]],
  ];

  const DOT_MORPH = (() => {
    const C = [512, 505], R = 232, DEG = Math.PI / 180;
    const ang = [164.5, 270, 375.5, 392, 450, 508, 524.5].map((d) => d * DEG);
    const P = ang.map((a) => [C[0] + R * Math.cos(a), C[1] + R * Math.sin(a)]);
    const Tn = ang.map((a) => [-Math.sin(a), Math.cos(a)]);
    const segs = [];
    for (let i = 0; i < 6; i++) {
      const k = (4 / 3) * Math.tan((ang[i + 1] - ang[i]) / 4) * R;
      segs.push([
        [P[i][0] + k * Tn[i][0], P[i][1] + k * Tn[i][1]],
        [P[i + 1][0] - k * Tn[i + 1][0], P[i + 1][1] - k * Tn[i + 1][1]],
        [P[i + 1][0], P[i + 1][1]],
      ]);
    }
    return { p0: P[0], segs };
  })();

  function bunMorphPath(k) {
    if (k <= 0.0005) return BUN_D;
    const e = Math.min(1, k);
    const x0 = lerp(BUN_P0[0], DOT_MORPH.p0[0], e);
    const y0 = lerp(BUN_P0[1], DOT_MORPH.p0[1], e);
    let d = `M${x0.toFixed(1)} ${y0.toFixed(1)}`;
    for (let i = 0; i < BUN_SEGS.length; i++) {
      const b = BUN_SEGS[i], c = DOT_MORPH.segs[i];
      const x1 = lerp(b[0][0], c[0][0], e);
      const y1 = lerp(b[0][1], c[0][1], e);
      const x2 = lerp(b[1][0], c[1][0], e);
      const y2 = lerp(b[1][1], c[1][1], e);
      const x3 = lerp(b[2][0], c[2][0], e);
      const y3 = lerp(b[2][1], c[2][1], e);
      d += `C${x1.toFixed(1)} ${y1.toFixed(1)} ${x2.toFixed(1)} ${y2.toFixed(1)} ${x3.toFixed(1)} ${y3.toFixed(1)}`;
    }
    return d + "Z";
  }

  const TOP_RING_D = (() => {
    const C = 512, CY = 505, Ri = 232, Ro = 257, LOBES = 14, N = 168;
    const outer = [];
    for (let i = 0; i < N; i++) {
      const a = (i / N) * Math.PI * 2;
      const r = Ro + Math.sin(a * LOBES) * 5.2 + Math.sin(a * LOBES * 2 + 1.2) * 2.1;
      outer.push([C + r * Math.cos(a), CY + r * Math.sin(a)]);
    }
    let d = `M${outer[0][0].toFixed(1)} ${outer[0][1].toFixed(1)}`;
    for (let i = 1; i < N; i++) d += `L${outer[i][0].toFixed(1)} ${outer[i][1].toFixed(1)}`;
    d += "Z";
    d += `M${C + Ri} ${CY}A${Ri} ${Ri} 0 1 0 ${C - Ri} ${CY}A${Ri} ${Ri} 0 1 0 ${C + Ri} ${CY}Z`;
    return d;
  })();

  // size = round-end scale ratio against the 232px disc, abstract = how much
  // detail is dropped, targetScale = 3D world scale at formE = 1 (332 * scale),
  // hideFace = fade eyes/mouth out when settled on the round form.
  const FORM_TIERS = {
    full: { size: 1, abstract: 0, targetScale: 1, hideFace: false },
    orb: { size: 1, abstract: 0, targetScale: 0.70, hideFace: false },
    dot: { size: 0.21, abstract: 1, targetScale: 0.14, hideFace: true },
    replica: { size: 1, abstract: 1, targetScale: 0.70, hideFace: true },
  };

  /* -------------------- 3D pitch-camera morph math -------------------- */
  // World: x right, h up, z toward viewer. Calibrated so t=0 lands on the
  // default front burger (equator y=562, front base y=652, crown y=258).
  const DEG = Math.PI / 180;
  const smoother = (t) => t * t * t * (t * (t * 6 - 15) + 10);
  const seg = (t, a, b) => clamp((t - a) / (b - a), 0, 1);
  const bell = (t) => Math.sin(Math.PI * clamp(t, 0, 1));
  const f1 = (v) => v.toFixed(1);
  const f3 = (v) => v.toFixed(3);

  const OY0 = 562;
  const THETA0 = Math.asin(90 / 332);
  const C0 = Math.cos(THETA0);
  const S0 = Math.sin(THETA0);

  const bezVal = (p0, p1, p2, p3, u) => {
    const v = 1 - u;
    return v * v * v * p0 + 3 * v * v * u * p1 + 3 * v * u * u * p2 + u * u * u * p3;
  };
  function sampleMonotonicSegs(segs, x) {
    for (const s of segs) {
      const [p0, p1, p2, p3] = s;
      const xMin = Math.min(p0[0], p3[0]), xMax = Math.max(p0[0], p3[0]);
      if (x < xMin - 1e-4 || x > xMax + 1e-4) continue;
      const inc = p3[0] >= p0[0];
      let lo = 0, hi = 1;
      for (let k = 0; k < 32; k++) {
        const mid = (lo + hi) * 0.5;
        const mx = bezVal(p0[0], p1[0], p2[0], p3[0], mid);
        if ((inc && mx < x) || (!inc && mx > x)) lo = mid; else hi = mid;
      }
      return bezVal(p0[1], p1[1], p2[1], p3[1], (lo + hi) * 0.5);
    }
    return segs[0][0][1];
  }

  const BUN_TOP_SEGS = [
    [[180, 562], [180, 336], [296, 258], [512, 258]],
    [[512, 258], [728, 258], [844, 336], [844, 562]],
  ];
  const BUN_BOT_SEGS = [
    [[844, 562], [844, 600], [812, 624], [774, 634]],
    [[774, 634], [712, 650], [640, 652], [512, 652]],
    [[512, 652], [384, 652], [312, 650], [250, 634]],
    [[250, 634], [212, 624], [180, 600], [180, 562]],
  ];
  const exactBunTopY = (X) => sampleMonotonicSegs(BUN_TOP_SEGS, 512 + X) - OY0;
  const exactBunBotY = (X) => sampleMonotonicSegs(BUN_BOT_SEGS, 512 + X) - OY0;

  const BBUN_TOP_SEGS = [
    [[202, 732], [202, 664], [324, 640], [512, 640]],
    [[512, 640], [700, 640], [822, 664], [822, 732]],
  ];
  const BBUN_BOT_SEGS = [
    [[822, 732], [822, 806], [690, 860], [512, 860]],
    [[512, 860], [334, 860], [202, 806], [202, 732]],
  ];
  const exactBotBunTopY = (X) => sampleMonotonicSegs(BBUN_TOP_SEGS, 512 + X) - OY0;
  const exactBotBunBotY = (X) => sampleMonotonicSegs(BBUN_BOT_SEGS, 512 + X) - OY0;

  const DOME = { hc: 0, R: 332, H: (OY0 - 258) / C0, p: 2.55 };
  const domeR = (h) => {
    if (h < 0) return 0;
    const u = h / DOME.H;
    return u >= 1 ? 0 : DOME.R * Math.pow(1 - Math.pow(u, DOME.p), 1 / DOME.p);
  };
  const DOME_SLICES = Array.from({ length: 65 }, (_, i) => {
    const u = i / 64;
    const h = DOME.H * (1 - (1 - u) * (1 - u));
    return { h, r: domeR(h) };
  });
  const domeTopAt = (ax) => (ax > DOME.R ? null : DOME.H * Math.pow(1 - Math.pow(ax / DOME.R, DOME.p), 1 / DOME.p));
  const domeBotAt = (ax) => (ax > DOME.R ? null : 0);

  const BOT = { hb: -(732 - OY0) / C0, R: 310, Ht: 92 / C0, Hb: 128 / C0 };
  const botR = (h) => {
    const k = h >= BOT.hb ? (h - BOT.hb) / BOT.Ht : (BOT.hb - h) / BOT.Hb;
    return BOT.R * Math.sqrt(Math.max(0, 1 - k * k));
  };
  const BOT_SLICES = Array.from({ length: 41 }, (_, i) => {
    const h = lerp(BOT.hb - BOT.Hb, BOT.hb + BOT.Ht, 0.5 - 0.5 * Math.cos((Math.PI * i) / 40));
    return { h, r: botR(h) };
  });
  const botTopAt = (ax) => (ax > BOT.R ? null : BOT.hb + BOT.Ht * Math.sqrt(1 - (ax / BOT.R) ** 2));
  const botBotAt = (ax) => (ax > BOT.R ? null : BOT.hb - BOT.Hb * Math.sqrt(1 - (ax / BOT.R) ** 2));
  const GROUND_H = BOT.hb - BOT.Hb;
  const GROUND_Y0 = -GROUND_H * C0;

  let letSamplesCache = null;
  function getLetSamples() {
    if (letSamplesCache) return letSamplesCache;
    const LG = T.LETTUCE_GEN;
    const frontY = (u) => {
      const side = Math.min(u, 1 - u);
      const wave = 0.5 + 0.5 * Math.cos(2 * Math.PI * LG.lobes * u);
      const endEnv = 0.86 + 0.14 * smoothstep(clamp(side / 0.2, 0, 1));
      const tipFloor = 0.82 * (0.5 + 0.5 * Math.cos(Math.PI * clamp(side / 0.16, 0, 1)));
      const sagY = LG.tipY + LG.sag * Math.pow(Math.sin(Math.PI * u), LG.sagPow);
      return sagY + Math.max(LG.depth * wave * endEnv, LG.depth * tipFloor);
    };
    const NL = 128;
    letSamplesCache = Array.from({ length: NL }, (_, i) => {
      const a = (i / NL) * Math.PI * 2;
      const sa = Math.sin(a), ca = Math.cos(a);
      const u = 0.5 + 0.5 * sa;
      const yFront = frontY(u);
      const yTop = LG.tipY - 54 * Math.pow(Math.sin(Math.PI * u), 0.45);
      const cuffT = ca >= 0 ? 0 : smoothstep(seg(-ca, 0, 0.18));
      const ex0 = 340 * sa;
      const ey0 = lerp(yFront, yTop, cuffT) - OY0;
      const hFront = (OY0 + 340 * Math.max(0, ca) * S0 - yFront) / C0;
      const frontBlend = smoothstep(seg(ca, -0.25, 0.0));
      const h0 = lerp(-60, hFront, frontBlend);
      const rBackTuck = smoothstep(seg(-ca, -0.04, 0.22));
      const ringWave = 7.4 * Math.sin(14 * a) + 3.0 * Math.sin(28 * a + 1.2);
      return { a, sa, ca, ex0, ey0, h0, rBackTuck, ringWave };
    });
    return letSamplesCache;
  }

  const supS = (rho, dh) => Math.pow(Math.pow(Math.abs(rho) / DOME.R, DOME.p) + Math.pow(Math.abs(dh) / DOME.H, DOME.p), -1 / DOME.p);
  const wrapDome = (x, h, z) => {
    const dh = h - DOME.hc, rho = Math.hypot(x, z), len = Math.hypot(rho, dh) || 1;
    const s = supS(rho / len, dh / len);
    return [(x / len) * s, DOME.hc + (dh / len) * s, (z / len) * s];
  };
  function faceFrame(phi) {
    const dy = Math.sin(phi), dz = Math.cos(phi);
    const s = supS(dz, dy);
    const C = [0, DOME.hc + dy * s, dz * s];
    const p = DOME.p;
    let ny = Math.sign(dy) * Math.pow(Math.abs(dy * s), p - 1) / Math.pow(DOME.H, p);
    let nz = Math.sign(dz) * Math.pow(Math.abs(dz * s), p - 1) / Math.pow(DOME.R, p);
    const nl = Math.hypot(ny, nz) || 1;
    ny /= nl; nz /= nl;
    return { C, n: [0, ny, nz], eu: [1, 0, 0], ev: [0, nz, -ny] };
  }

  const PHI0 = (() => {
    const targetY = 510 - OY0;
    let lo = 0, hi = 80 * DEG;
    for (let i = 0; i < 40; i++) {
      const mid = (lo + hi) * 0.5;
      const { C } = faceFrame(mid);
      const Y = -C[1] * C0 + C[2] * S0;
      if (Y > targetY) lo = mid; else hi = mid;
    }
    return (lo + hi) * 0.5;
  })();

  const FACE0_CAL = (() => {
    const F = faceFrame(PHI0);
    const proj0 = (x, h, z) => [512 + x, OY0 - h * C0 + z * S0];
    const ptAt = (du, dv) => wrapDome(
      F.C[0] + du * F.eu[0] + dv * F.ev[0],
      F.C[1] + du * F.eu[1] + dv * F.ev[1],
      F.C[2] + du * F.eu[2] + dv * F.ev[2]
    );
    const solveDV = (du, targetSY) => {
      let lo = -120, hi = 120;
      for (let i = 0; i < 36; i++) {
        const mid = (lo + hi) * 0.5;
        if (proj0(...ptAt(du, mid))[1] > targetSY) lo = mid; else hi = mid;
      }
      return (lo + hi) * 0.5;
    };
    const eyeDV0 = solveDV(0, G.eyeY);
    const mouthDV0 = solveDV(0, G.mouthY);
    const eps = 4;
    const scaleAt = (du, dv) => {
      const p0 = proj0(...ptAt(du, dv));
      const pu = proj0(...ptAt(du + eps, dv));
      const pv = proj0(...ptAt(du, dv + eps));
      return [
        Math.hypot(pu[0] - p0[0], pu[1] - p0[1]) / eps,
        Math.hypot(pv[0] - p0[0], pv[1] - p0[1]) / eps,
      ];
    };
    const [esx0, esy0] = scaleAt(0, eyeDV0);
    const [msx0, msy0] = scaleAt(0, mouthDV0);
    return { eyeDV0, mouthDV0, esx0, esy0, msx0, msy0 };
  })();

  function poseForward(t, tier) {
    const targetScale = tier.targetScale ?? 0.70;
    const hideFace = !!tier.hideFace;
    const isMinimalDot = targetScale < 0.35 && hideFace;
    const pE = smoother(seg(t, 0.04, 0.64));
    const theta = lerp(THETA0, 90 * DEG, pE);
    const lift = bell(seg(t, 0.0, 0.42)) * 26;
    const oy = lerp(OY0, 505, smoother(seg(t, 0.1, 0.7))) + lift;
    const zoomA = lerp(1, 0.70, smoothstep(seg(t, 0.06, 0.62)));
    const shrinkE = easeInOutCubic(seg(t, 0.54, 0.96));
    const S = lerp(zoomA, targetScale, shrinkE);
    const faceE = smoother(seg(t, 0.08, 0.62));
    const phi = lerp(PHI0, 90 * DEG, faceE) + 8 * DEG * bell(seg(t, 0.46, 0.8));
    const sq = bell(seg(t, 0, 0.16)) * 0.04;
    const gazeV = bell(seg(t, 0.02, 0.6)) * 14;
    const blink = bell(seg(t, 0.58, 0.70));
    const det = isMinimalDot ? smoothstep(seg(t, 0.58, 0.92)) : (hideFace ? smoothstep(seg(t, 0.62, 0.94)) * 0.75 : 0);
    const faceAlpha = hideFace ? (1 - smoothstep(seg(t, 0.64, 0.90))) : 1;
    const ringExtra = isMinimalDot ? 22 * det : 0;
    const exactW = 1 - smoothstep(seg(t, 0, 0.14));
    const blush = 0.32 * bell(seg(t, 0.06, 0.62)) * (1 - det);
    return { t, pE, theta, oy, S, phi, sq, gazeV, blink, det, faceAlpha, ringExtra, exactW, blush, isMinimalDot };
  }

  function poseReturn(t, tier) {
    const targetScale = tier.targetScale ?? 0.70;
    const hideFace = !!tier.hideFace;
    const isMinimalDot = targetScale < 0.35 && hideFace;
    const u = 1 - t;
    const expandE = easeInOutCubic(seg(u, 0.0, 0.44));
    const zoomBack = lerp(0.70, 1.0, smoothstep(seg(u, 0.34, 0.90)));
    const pop = 1 + 0.035 * bell(seg(u, 0.24, 0.56));
    const S = lerp(targetScale, zoomBack, expandE) * pop;
    const pE = 1 - smoother(seg(u, 0.14, 0.82));
    const theta = lerp(THETA0, 90 * DEG, pE);
    const oy = lerp(505, OY0, smoother(seg(u, 0.18, 0.86))) - bell(seg(u, 0.42, 0.90)) * 14;
    const faceE = 1 - smoother(seg(u, 0.18, 0.76));
    const phi = lerp(PHI0, 90 * DEG, faceE) - 5 * DEG * bell(seg(u, 0.56, 0.90));
    const sq = 0;
    const gazeV = -bell(seg(u, 0.35, 0.80)) * 6;
    const blink = bell(seg(u, 0.72, 0.86));
    const det = isMinimalDot ? (1 - smoothstep(seg(u, 0.08, 0.46))) : (hideFace ? (1 - smoothstep(seg(u, 0.08, 0.46))) * 0.75 : 0);
    const faceAlpha = hideFace ? smoothstep(seg(u, 0.18, 0.54)) : 1;
    const ringExtra = isMinimalDot ? 22 * det : 0;
    const exactW = smoothstep(seg(u, 0.82, 1.0));
    const blush = 0.24 * bell(seg(u, 0.35, 0.85)) * (1 - det);
    return { t, pE, theta, oy, S, phi, sq, gazeV, blink, det, faceAlpha, ringExtra, exactW, blush, isMinimalDot };
  }

  const morphPose = (t, flowDir, tier) => (flowDir < 0 ? poseReturn(t, tier) : poseForward(t, tier));

  function lettucePath(t, amp, phi = 0) {
    const { xs, TOP } = T.lettuceBasePoints();
    const lobes = T.LETTUCE_GEN.lobes;
    const depth = T.LETTUCE_GEN.depth;
    const n = xs.length;
    const edge = [];
    for (let i = 0; i < n; i++) {
      const u = i / (n - 1);
      const side = Math.min(u, 1 - u);
      const wave = 0.5 + 0.5 * Math.cos(2 * Math.PI * lobes * u - 2 * phi);
      const endEnv = 0.86 + 0.14 * smoothstep(clamp(side / 0.2, 0, 1));
      const tipFloor = 0.82 * (0.5 + 0.5 * Math.cos(Math.PI * clamp(side / 0.16, 0, 1)));
      const jelly = Math.sin(2 * Math.PI * lobes * u + t * 1.15) * amp * Math.sin(Math.PI * u);
      edge.push([xs[i], T.lettuceSag(xs[i]) + Math.max(depth * wave * endEnv, depth * tipFloor) + jelly]);
    }
    const rev = edge.slice().reverse();
    return (
      `M${TOP[0][0].toFixed(1)} ${TOP[0][1].toFixed(1)}` +
      smoothSegments(TOP) +
      `L${rev[0][0].toFixed(1)} ${rev[0][1].toFixed(1)}` +
      smoothSegments(rev) +
      "Z"
    );
  }

  const TEMPLATE = (u) => `
<style>
  .bc-ink-f{fill:var(--ink)}
  .bc-ink-s{stroke:var(--ink)}
  .s-bg1{stop-color:var(--bg1)} .s-bg2{stop-color:var(--bg2)}
  .s-bun1{stop-color:var(--bun1)} .s-bun2{stop-color:var(--bun2)}
  .s-bunshade{stop-color:var(--bunshade)}
  .s-bunlow{stop-color:var(--bunlow)}
  .s-let1{stop-color:var(--let1)} .s-let2{stop-color:var(--let2)}
  .s-letshade{stop-color:var(--letshade)}
  .s-blush{stop-color:var(--blush)}
  .bc-hl{opacity:var(--hl)}
  .detail-lite .bc-blur{filter:none}
  .detail-icon .bc-blur,.detail-icon .bc-hl,.detail-icon .bc-blush{display:none}
</style>
<defs>
  <linearGradient id="bg${u}" x1="0.14" y1="0" x2="0.44" y2="1">
    <stop offset="0" class="s-bg1"/><stop offset="1" class="s-bg2"/>
  </linearGradient>
  <radialGradient id="vig${u}" cx="0.5" cy="0.45" r="0.74">
    <stop offset="0.5" stop-color="#000" stop-opacity="0"/>
    <stop offset="1" stop-color="#000" stop-opacity="0.11"/>
  </radialGradient>
  <linearGradient id="bun${u}" x1="0.2" y1="0" x2="0.34" y2="1">
    <stop offset="0" class="s-bun1"/><stop offset="1" class="s-bun2"/>
  </linearGradient>
  <radialGradient id="bunHl${u}">
    <stop offset="0" stop-color="#fff" stop-opacity="1"/>
    <stop offset="1" stop-color="#fff" stop-opacity="0"/>
  </radialGradient>
  <radialGradient id="bunShade${u}">
    <stop offset="0" class="s-bunshade" stop-opacity="0.9"/>
    <stop offset="1" class="s-bunshade" stop-opacity="0"/>
  </radialGradient>
  <radialGradient id="bunRimShade${u}">
    <stop offset="0.6" class="s-bunshade" stop-opacity="0"/>
    <stop offset="1" class="s-bunshade" stop-opacity="0.8"/>
  </radialGradient>
  <linearGradient id="let${u}" gradientUnits="userSpaceOnUse" x1="0" y1="558" x2="0" y2="830">
    <stop offset="0" class="s-let1"/>
    <stop offset="0.26" class="s-let1"/>
    <stop offset="0.72" class="s-let2"/>
    <stop offset="1" class="s-letshade"/>
  </linearGradient>
  <linearGradient id="letMorph${u}" x1="0" y1="0" x2="0" y2="1">
    <stop offset="0" class="s-let1"/>
    <stop offset="0.26" class="s-let1"/>
    <stop offset="0.72" class="s-let2"/>
    <stop offset="1" class="s-letshade"/>
  </linearGradient>
  <linearGradient id="bottom${u}" gradientUnits="userSpaceOnUse" x1="0" y1="640" x2="0" y2="860">
    <stop offset="0" class="s-bun2"/>
    <stop offset="0.45" class="s-bun2"/>
    <stop offset="1" class="s-bunlow"/>
  </linearGradient>
  <radialGradient id="blush${u}">
    <stop offset="0" class="s-blush" stop-opacity="0.9"/>
    <stop offset="1" class="s-blush" stop-opacity="0"/>
  </radialGradient>
  <filter id="soft${u}" class="bc-blur" x="-40%" y="-120%" width="180%" height="340%">
    <feGaussianBlur stdDeviation="18"/>
  </filter>
  <filter id="contact${u}" class="bc-blur" x="-30%" y="-160%" width="160%" height="420%">
    <feGaussianBlur stdDeviation="11"/>
  </filter>
  <clipPath id="bunClip${u}"><path id="bunClipPath${u}" d="${BUN_D}"/></clipPath>
  <clipPath id="bottomClip${u}"><path id="bottomClipPath${u}" d="${BOTTOM_D}"/></clipPath>
</defs>

<rect width="1024" height="1024" fill="url(#bg${u})"/>
<rect width="1024" height="1024" fill="url(#vig${u})"/>

<ellipse id="shadow${u}" cx="512" cy="898" rx="276" ry="18" fill="var(--shadowc)" opacity="0.2" filter="url(#soft${u})"/>
<ellipse id="floatShadow${u}" cx="512" cy="540" rx="1" ry="1" fill="var(--shadowc)" opacity="0" filter="url(#soft${u})"/>

<g id="root${u}">
  <g id="bottomG${u}">
    <path id="bottomPath${u}" d="${BOTTOM_D}" fill="url(#bottom${u})"/>
    <g clip-path="url(#bottomClip${u})">
      <ellipse id="botInnerShadow${u}" cx="512" cy="690" rx="336" ry="58" fill="#000" opacity="0.15" filter="url(#contact${u})"/>
      <ellipse id="botInnerBounce${u}" cx="424" cy="800" rx="210" ry="64" fill="#fff" opacity="0.055"/>
    </g>
    <path id="bottomEdge${u}" d="${BOTTOM_D}" fill="none" stroke="var(--bunshade)" stroke-opacity="0.18" stroke-width="2"/>
  </g>

  <g id="lettuceG${u}">
    <path id="lettuceRim${u}" d="${lettucePath(0, 1.4)}" fill="var(--letshade)" opacity="0.24" transform="translate(0 5)"/>
    <path id="lettuce${u}" d="${lettucePath(0, 1.4)}" fill="url(#let${u})"/>
  </g>

  <ellipse id="contactShadow${u}" cx="512" cy="658" rx="298" ry="18" fill="#000" opacity="0.17" filter="url(#contact${u})"/>

  <g id="headG${u}">
    <g id="topRing${u}" opacity="0">
      <path d="${TOP_RING_D}" fill-rule="evenodd" fill="var(--let2)" stroke="var(--letshade)" stroke-width="2.5"/>
    </g>
    <g id="bunBody${u}">
      <g clip-path="url(#bunClip${u})">
        <rect x="150" y="230" width="724" height="540" fill="url(#bun${u})"/>
        <g id="bunHlG${u}" class="bc-hl">
          <ellipse id="bunHlEl${u}" cx="402" cy="342" rx="262" ry="176" fill="url(#bunHl${u})" transform="rotate(-16 402 342)"/>
        </g>
        <ellipse id="bunBottomShade${u}" cx="512" cy="716" rx="400" ry="96" fill="url(#bunShade${u})" opacity="0.72"/>
        <ellipse id="bunRimShadeEl${u}" cx="512" cy="505" rx="1" ry="1" fill="url(#bunRimShade${u})" opacity="0"/>
      </g>
      <path id="bunEdge${u}" d="${BUN_D}" fill="none" stroke="var(--bunshade)" stroke-opacity="0.18" stroke-width="2"/>
      <path id="bunRim${u}" d="${BUN_D}" fill="none" stroke="var(--let2)" stroke-linejoin="round" stroke-width="34" opacity="0"/>
    </g>

    <g id="face${u}">
      <g id="mouthG${u}" transform="translate(${G.cx} ${G.mouthY})"></g>
      <g id="blushG${u}" opacity="0">
        <ellipse class="bc-blush" data-side="L" rx="62" ry="32" fill="url(#blush${u})"/>
        <ellipse class="bc-blush" data-side="R" rx="62" ry="32" fill="url(#blush${u})"/>
      </g>
      <g id="emotes${u}"></g>
    </g>
  </g>
</g>
<g id="overlay${u}"></g>
<g id="fx${u}"></g>
`;

  class BurgerArt {
    constructor(svg, uid) {
      this.svg = svg;
      this.uid = uid;
      this.svg.innerHTML = TEMPLATE(uid);
      const q = (sel) => svg.querySelector(sel);
      this.el = {
        root: q(`#root${uid}`),
        bottom: q(`#bottomG${uid}`),
        bottomPath: q(`#bottomPath${uid}`),
        bottomClipPath: q(`#bottomClipPath${uid}`),
        bottomEdge: q(`#bottomEdge${uid}`),
        botInnerShadow: q(`#botInnerShadow${uid}`),
        botInnerBounce: q(`#botInnerBounce${uid}`),
        lettuceG: q(`#lettuceG${uid}`),
        lettuce: q(`#lettuce${uid}`),
        lettuceRim: q(`#lettuceRim${uid}`),
        head: q(`#headG${uid}`),
        topRing: q(`#topRing${uid}`),
        bunClipPath: q(`#bunClipPath${uid}`),
        bunBottomShade: q(`#bunBottomShade${uid}`),
        bunRimShadeEl: q(`#bunRimShadeEl${uid}`),
        bunEdge: q(`#bunEdge${uid}`),
        bunRim: q(`#bunRim${uid}`),
        bunHl: q(`#bunHlG${uid}`),
        bunHlEl: q(`#bunHlEl${uid}`),
        face: q(`#face${uid}`),
        mouthG: q(`#mouthG${uid}`),
        blush: q(`#blushG${uid}`),
        emotes: q(`#emotes${uid}`),
        overlay: q(`#overlay${uid}`),
        shadow: q(`#shadow${uid}`),
        floatShadow: q(`#floatShadow${uid}`),
        contactShadow: q(`#contactShadow${uid}`),
        fx: q(`#fx${uid}`),
      };
      this.overlayHost = this.el.overlay;
      this.fxHost = this.el.fx;
      // blush ellipses have no cx/cy in the template (the old orbit writes one
      // transform per side each frame); [L, R] order matches data-side
      this.blushEls = [q(`.bc-blush[data-side="L"]`), q(`.bc-blush[data-side="R"]`)];
      this.headXform = "";
      this.faceD = 0;
      this.faceAbstract = 0;
      this.pitchSquash = 1;
      this.morphBlink = 0;
      this._bunMorphed = false;
      this.shadowAlpha = 0.2;
    }

    _restoreFrontDefaults() {
      const { el, uid } = this;
      el.bunClipPath.setAttribute("d", BUN_D);
      el.bunEdge.setAttribute("d", BUN_D);
      el.bunRim.setAttribute("d", BUN_D);
      el.bunRim.setAttribute("opacity", "0");
      el.bunBottomShade.setAttribute("cx", "512");
      el.bunBottomShade.setAttribute("cy", "716");
      el.bunBottomShade.setAttribute("rx", "400");
      el.bunBottomShade.setAttribute("ry", "96");
      el.bunBottomShade.setAttribute("opacity", "0.72");
      el.bunRimShadeEl.setAttribute("opacity", "0");
      el.bunHlEl.setAttribute("cx", "402");
      el.bunHlEl.setAttribute("cy", "342");
      el.bunHlEl.setAttribute("rx", "262");
      el.bunHlEl.setAttribute("ry", "176");
      el.bunHlEl.setAttribute("transform", "rotate(-16 402 342)");
      el.bunHl.style.opacity = "";
      el.topRing.setAttribute("opacity", "0");
      el.topRing.removeAttribute("transform");

      el.bottomPath.setAttribute("d", BOTTOM_D);
      el.bottomClipPath.setAttribute("d", BOTTOM_D);
      el.bottomEdge.setAttribute("d", BOTTOM_D);
      el.botInnerShadow.setAttribute("cx", "512");
      el.botInnerShadow.setAttribute("cy", "690");
      el.botInnerShadow.setAttribute("rx", "336");
      el.botInnerShadow.setAttribute("ry", "58");
      el.botInnerShadow.setAttribute("opacity", "0.15");
      el.botInnerBounce.setAttribute("cx", "424");
      el.botInnerBounce.setAttribute("cy", "800");
      el.botInnerBounce.setAttribute("rx", "210");
      el.botInnerBounce.setAttribute("ry", "64");
      el.botInnerBounce.setAttribute("opacity", "0.055");

      el.lettuce.setAttribute("fill", `url(#let${uid})`);
      el.lettuceRim.setAttribute("transform", "translate(0 5)");
      el.lettuceRim.setAttribute("opacity", "0.24");

      el.contactShadow.setAttribute("cx", "512");
      el.contactShadow.setAttribute("cy", "658");
      el.contactShadow.setAttribute("rx", "298");
      el.contactShadow.setAttribute("ry", "18");
      el.contactShadow.setAttribute("opacity", "0.17");

      el.shadow.setAttribute("cx", "512");
      el.shadow.setAttribute("cy", "898");
      el.shadow.setAttribute("rx", "276");
      el.shadow.setAttribute("ry", "18");
      el.floatShadow.setAttribute("opacity", "0");
      el.face.setAttribute("opacity", "1");
      this.morphBlink = 0;
      this._bunMorphed = false;
    }

    _paintMorph(f, activeKind) {
      const { el, uid } = this;
      const tier = FORM_TIERS[activeKind] || FORM_TIERS.dot;
      const flowDir = f.formFlowDir ?? (f.formDir < 0 ? -1 : 1);
      const P = morphPose(clamp(f.formE, 0, 1), flowDir, tier);

      let S = P.S;
      let qh = 1 - P.sq;
      let qx = 1 + 0.6 * P.sq;
      if (f.formSettle) {
        const a = f.formSettle.age;
        if (f.formSettle.kind === "dot") S *= 1 - 0.08 * Math.exp(-a / 0.14) * Math.sin(a * 26);
        else {
          const k = 0.05 * Math.exp(-a / 0.16) * Math.sin(a * 24);
          qh *= 1 - k;
          qx *= 1 + 0.6 * k;
        }
      }

      // subtle breathing when settled at formE = 1
      if (f.formE >= 0.998 && !f.formSettle) {
        S *= 1 + 0.012 * Math.sin(f.mt * 2.4);
      }

      const c = Math.cos(P.theta);
      const s = Math.sin(P.theta);
      const H = (h) => GROUND_H + (h - GROUND_H) * qh;
      const SX = (X) => 512 + S * X * qx;
      const SY = (Y) => P.oy + S * Y;
      const proj = (x, h, z) => [SX(x), SY(-H(h) * c + z * qx * s)];
      const exactW = P.exactW;

      const solid = (slices, topAt, botAt, Rmax, exactTopFn, exactBotFn) => {
        const N = 64, top = [], bot = [];
        for (let i = 0; i <= N; i++) {
          const X = -Rmax * Math.cos((Math.PI * i) / N);
          const ax = Math.min(Math.abs(X), Rmax - 1e-6);
          let yt = Infinity, yb = -Infinity;
          for (const hh of [topAt(ax), botAt(ax)]) {
            if (hh == null) continue;
            const y = -H(hh) * c;
            if (y < yt) yt = y;
            if (y > yb) yb = y;
          }
          for (const sl of slices) {
            if (sl.r <= ax) continue;
            const k = Math.sqrt(sl.r * sl.r - ax * ax) * qx * s;
            const yc = -H(sl.h) * c;
            if (yc - k < yt) yt = yc - k;
            if (yc + k > yb) yb = yc + k;
          }
          if (exactW > 0.001 && exactTopFn) {
            const eyt = GROUND_Y0 + (exactTopFn(X) - GROUND_Y0) * qh;
            const eyb = GROUND_Y0 + (exactBotFn(X) - GROUND_Y0) * qh;
            yt = lerp(yt, eyt, exactW);
            yb = lerp(yb, eyb, exactW);
          }
          top.push([SX(X), SY(yt)]);
          bot.push([SX(X), SY(yb)]);
        }
        let d = `M${f1(top[0][0])} ${f1(top[0][1])}`;
        for (let i = 1; i < top.length; i++) d += `L${f1(top[i][0])} ${f1(top[i][1])}`;
        for (let i = bot.length - 1; i >= 0; i--) d += `L${f1(bot[i][0])} ${f1(bot[i][1])}`;
        let minY = Infinity, maxY = -Infinity;
        for (const p of top) minY = Math.min(minY, p[1]);
        for (const p of bot) maxY = Math.max(maxY, p[1]);
        return { d: d + "Z", minX: top[0][0], maxX: top[top.length - 1][0], minY, maxY };
      };

      el.root.setAttribute("transform", f.bodyXform);
      el.bottom.removeAttribute("transform");
      el.bottom.setAttribute("opacity", "1");
      el.lettuceG.removeAttribute("transform");
      el.lettuceG.setAttribute("opacity", "1");
      el.head.removeAttribute("transform");
      el.topRing.setAttribute("opacity", "0");
      el.bunRim.setAttribute("opacity", "0");

      /* bottom bun */
      const B = solid(BOT_SLICES, botTopAt, botBotAt, BOT.R, exactBotBunTopY, exactBotBunBotY);
      el.bottomPath.setAttribute("d", B.d);
      el.bottomClipPath.setAttribute("d", B.d);
      el.bottomEdge.setAttribute("d", B.d);
      const bw = B.maxX - B.minX, bh = B.maxY - B.minY;
      el.botInnerShadow.setAttribute("cx", "512");
      el.botInnerShadow.setAttribute("cy", f1(B.minY + 0.227 * bh));
      el.botInnerShadow.setAttribute("rx", f1(0.542 * bw));
      el.botInnerShadow.setAttribute("ry", f1(0.264 * bh));
      el.botInnerShadow.setAttribute("opacity", f3(0.15 * (1 - P.pE)));
      el.botInnerBounce.setAttribute("cx", f1(B.minX + 0.358 * bw));
      el.botInnerBounce.setAttribute("cy", f1(B.minY + 0.727 * bh));
      el.botInnerBounce.setAttribute("rx", f1(0.339 * bw));
      el.botInnerBounce.setAttribute("ry", f1(0.291 * bh));
      el.botInnerBounce.setAttribute("opacity", f3(0.055 * (1 - P.pE)));

      /* single-path lettuce collar */
      const samples = getLetSamples();
      const ringAmp = (1 - P.det) * smoothstep(seg(P.pE, 0.25, 0.85));
      const baseLetR = lerp(340, 368 + P.ringExtra, P.pE);
      let ld = "";
      for (let i = 0; i < samples.length; i++) {
        const ls = samples[i];
        const rBase = baseLetR - 28 * ls.rBackTuck * (1 - P.pE);
        const R = rBase + ringAmp * ls.ringWave;
        const h = lerp(ls.h0, 0, P.pE);
        let [px, py] = proj(R * ls.sa, h, R * ls.ca);
        if (exactW > 0.001) {
          px = lerp(px, SX(ls.ex0), exactW);
          py = lerp(py, SY(GROUND_Y0 + (ls.ey0 - GROUND_Y0) * qh), exactW);
        }
        ld += (i ? "L" : "M") + f1(px) + " " + f1(py);
      }
      ld += "Z";
      el.lettuce.setAttribute("fill", `url(#letMorph${uid})`);
      el.lettuce.setAttribute("d", ld);
      el.lettuceRim.setAttribute("d", ld);
      el.lettuceRim.setAttribute("transform", `translate(0 ${f1(5 * S)})`);
      el.lettuceRim.setAttribute("opacity", f3(0.24 * (1 - 0.45 * P.pE)));

      /* top bun */
      const D = solid(DOME_SLICES, domeTopAt, domeBotAt, DOME.R, exactBunTopY, exactBunBotY);
      el.bunClipPath.setAttribute("d", D.d);
      el.bunEdge.setAttribute("d", D.d);
      el.bunRim.setAttribute("d", D.d);
      const w = D.maxX - D.minX, hgt = D.maxY - D.minY;
      const cx = (D.minX + D.maxX) * 0.5, cy = (D.minY + D.maxY) * 0.5;

      const [ccx, ccy] = proj(0, 0, 0);
      el.contactShadow.setAttribute("cx", f1(ccx));
      el.contactShadow.setAttribute("cy", f1(lerp(658 + (P.oy - OY0), ccy, P.pE)));
      el.contactShadow.setAttribute("rx", f1(lerp(298, 326, P.pE) * S * qx));
      el.contactShadow.setAttribute("ry", f1(lerp(18, 326, P.pE) * S * (P.pE < 0.02 ? qh : 1)));
      el.contactShadow.setAttribute("opacity", f3(0.17 * (1 - (P.isMinimalDot ? 1 : 0.4) * P.det)));

      el.bunBottomShade.setAttribute("cx", f1(cx));
      el.bunBottomShade.setAttribute("cy", f1(D.maxY + 0.16 * hgt));
      el.bunBottomShade.setAttribute("rx", f1(0.60 * w));
      el.bunBottomShade.setAttribute("ry", f1(0.24 * hgt));
      el.bunBottomShade.setAttribute("opacity", f3(0.72 * (1 - P.pE)));

      el.bunRimShadeEl.setAttribute("cx", f1(cx));
      el.bunRimShadeEl.setAttribute("cy", f1(cy));
      el.bunRimShadeEl.setAttribute("rx", f1(w * 0.5));
      el.bunRimShadeEl.setAttribute("ry", f1(hgt * 0.5));
      el.bunRimShadeEl.setAttribute("opacity", f3(0.55 * smoothstep(seg(P.pE, 0.3, 1))));

      const hlx = D.minX + lerp(0.334, 0.34, P.pE) * w;
      const hly = D.minY + lerp(0.213, 0.30, P.pE) * hgt;
      el.bunHl.removeAttribute("transform");
      el.bunHlEl.setAttribute("cx", f1(hlx));
      el.bunHlEl.setAttribute("cy", f1(hly));
      el.bunHlEl.setAttribute("rx", f1(lerp(0.395, 0.34, P.pE) * w));
      el.bunHlEl.setAttribute("ry", f1(lerp(0.447, 0.24, P.pE) * hgt));
      el.bunHlEl.setAttribute("transform", `rotate(${f1(lerp(-16, -32, P.pE))} ${f1(hlx)} ${f1(hly)})`);
      el.bunHl.style.opacity = f3(lerp(1, tier.hideFace ? 0.32 : 0.55, P.det));

      /* shadows */
      el.shadow.removeAttribute("transform");
      const [gx, gy] = proj(0, GROUND_H - 8, 0);
      el.shadow.setAttribute("cx", f1(gx));
      el.shadow.setAttribute("cy", f1(lerp(898 + (P.oy - OY0), gy, P.pE)));
      el.shadow.setAttribute("rx", f1(276 * S));
      el.shadow.setAttribute("ry", f1(lerp(18, 276 * Math.max(0.06, s), P.pE) * S));
      el.shadow.setAttribute("opacity", f3((this.shadowAlpha ?? 0.2) * (1 - smoothstep(seg(P.pE, 0.0, 0.45)))));

      el.floatShadow.setAttribute("cx", f1(cx));
      el.floatShadow.setAttribute("cy", f1(cy + 0.07 * w));
      el.floatShadow.setAttribute("rx", f1(0.52 * w));
      el.floatShadow.setAttribute("ry", f1(0.52 * w));
      el.floatShadow.setAttribute("opacity", P.isMinimalDot ? "0" : f3(0.22 * smoothstep(seg(P.pE, 0.55, 1))));

      /* face decals + Grok eye group matrix on the dome surface */
      const F = faceFrame(P.phi);
      const ndv = F.n[1] * s + F.n[2] * c;
      const vis = smoothstep(seg(ndv, 0.05, 0.35)) * P.faceAlpha;
      const compW = 1 - smoothstep(seg(f.formE, 0, 0.22));
      const placeMat = (du, dv, refSX, refSY) => {
        const at = (e) => [
          F.C[0] + (du + e[0]) * F.eu[0] + (dv + e[1]) * F.ev[0],
          F.C[1] + (du + e[0]) * F.eu[1] + (dv + e[1]) * F.ev[1],
          F.C[2] + (du + e[0]) * F.eu[2] + (dv + e[1]) * F.ev[2],
        ];
        const eps = 4;
        const p0 = proj(...wrapDome(...at([0, 0])));
        const pu = proj(...wrapDome(...at([eps, 0])));
        const pv = proj(...wrapDome(...at([0, eps])));
        const cxm = lerp(1, 1 / refSX, compW);
        const cym = lerp(1, 1 / refSY, compW);
        const a0 = ((pu[0] - p0[0]) / eps) * cxm;
        const a1 = ((pu[1] - p0[1]) / eps) * cxm;
        const b0 = ((pv[0] - p0[0]) / eps) * cym;
        const b1 = ((pv[1] - p0[1]) / eps) * cym;
        return `matrix(${f3(a0)} ${f3(a1)} ${f3(-b0)} ${f3(-b1)} ${f1(p0[0])} ${f1(p0[1])})`;
      };

      const mouthDV = lerp(FACE0_CAL.mouthDV0, -38, P.det) + P.gazeV * 0.4;
      const mScale = lerp(1, 0.78, P.det) * (f.mouthScale || 1);
      el.mouthG.style.display = vis < 0.01 ? "none" : "";
      el.mouthG.style.opacity = vis.toFixed(3);
      el.mouthG.setAttribute(
        "transform",
        `${placeMat(0, mouthDV, FACE0_CAL.msx0, FACE0_CAL.msy0)} scale(${f3(mScale)} ${f3(lerp(1, 0.95, P.det))})`
      );

      el.blush.setAttribute("opacity", clamp(((f.blush || 0) + P.blush) * 0.62 * vis, 0, 0.78).toFixed(3));
      el.blush.style.display = vis < 0.01 ? "none" : "";
      for (let i = 0; i < this.blushEls.length; i++) {
        const bEl = this.blushEls[i];
        if (!bEl) continue;
        bEl.style.display = "";
        bEl.setAttribute("opacity", "1");
        bEl.setAttribute("transform", placeMat((i === 0 ? -1 : 1) * G.blushX, FACE0_CAL.mouthDV0 - 10, FACE0_CAL.esx0, FACE0_CAL.esy0));
      }

      const eyeV = lerp(FACE0_CAL.eyeDV0, 18, P.det) + P.gazeV;
      el.face.setAttribute("opacity", vis.toFixed(3));
      this.headXform = `${placeMat(0, eyeV, FACE0_CAL.esx0, FACE0_CAL.esy0)} translate(-${G.cx} -${G.eyeY})`;
      this.faceD = 0;
      this.faceAbstract = clamp(1 - vis, 0, 1);
      this.pitchSquash = 1;
      this.morphBlink = P.blink;
      this._bunMorphed = true;
    }

    /* pose ctx from the engine + local form/decor state */
    paint(f) {
      const activeMorph = f.formE > 0.0005 || !!f.formSettle;
      if (activeMorph) {
        const activeKind = f.formKind !== "full" ? f.formKind : (f.formFromKind !== "full" ? f.formFromKind : "dot");
        this._paintMorph(f, activeKind);
        return;
      }
      if (this._bunMorphed) this._restoreFrontDefaults();

      const { el } = this;
      const body = f.body;
      const fe = 0;
      const domeK = 0;
      const top = 0;
      const rise = 0;
      const settle = 0;
      const bump = 0;

      // root pose: the body layer composes one transform for root + eyes
      el.root.setAttribute("transform", f.bodyXform);

      const abstract = 0;
      el.bottom.setAttribute("transform", `translate(0 0) translate(${G.cx} 640) scale(1 1) translate(${-G.cx} -640)`);
      el.bottom.setAttribute("opacity", "1");

      const letX = clamp(body.lx, 0.86, 1.14);
      const letY = clamp(body.ly, 0.86, 1.16);
      el.lettuceG.setAttribute("transform", `translate(0 0) translate(${G.cx} 610) scale(${letX.toFixed(4)} ${letY.toFixed(4)}) translate(${-G.cx} -610)`);
      el.lettuceG.setAttribute("opacity", "1");

      const leafD = lettucePath(f.mt, body.amp, body.leafPhi);
      el.lettuce.setAttribute("d", leafD);
      el.lettuceRim.setAttribute("d", leafD);

      const headTilt = clamp(
        -(body.poseSpin || 0) * 0.05 + Math.sin(f.mt * 0.9) * 0.4 +
          body.leanX * 0.26 + (body.poseHead || 0),
        -10, 10
      );
      const headYOff = clamp(body.headY, -16, 16);
      const headXform =
        `translate(0 ${headYOff.toFixed(2)}) ` +
        `translate(512 470.0) scale(1.0000) translate(-512 -455.0) ` +
        `rotate(${headTilt.toFixed(2)} ${G.cx} 630)`;
      el.head.setAttribute("transform", headXform);
      this.headXform = headXform;
      el.face.setAttribute("opacity", "1");
      el.bunHl.style.opacity = "";
      this.faceAbstract = abstract;

      const lift = body.lift;
      const sinPhi = body.sinPhi;
      const sc = body.scale;
      el.shadow.setAttribute(
        "transform",
        `translate(${G.cx} 886) scale(${((1 - 0.3 * lift) * (1 - 0.11 * Math.abs(sinPhi)) * sc).toFixed(3)} ${((1 - 0.34 * lift) * sc).toFixed(3)}) translate(${-G.cx} -886)`
      );
      el.shadow.setAttribute("opacity", ((this.shadowAlpha ?? 0.2) * (1 - 0.55 * lift)).toFixed(3));
      el.contactShadow.setAttribute("opacity", "0.17");

      const faceD = 0;
      const phi = f.phi ?? 0;
      const spi = Math.sin(f.pitch ?? 0);
      const pitchSquash = 1 - 0.06 * Math.abs(spi);
      const gx = f.gazeX ?? 0;
      const gy = f.gazeY ?? 0;
      const trickGaze = f.trickGaze;
      const orbit = (featY, u, gainX, gainY, fadeDiv) => {
        const rad = T.rowHalf(featY);
        const uEff = clamp(u + gx * gainX + (trickGaze?.x ?? 0), -(rad - 10), rad - 10);
        const l0 = Math.asin(clamp(uEff / rad, -1, 1));
        const l = l0 + phi;
        const c = Math.cos(l);
        return {
          x: G.cx + rad * Math.sin(l),
          y: featY + gy * gainY - spi * c * G.faceDepth,
          c,
          l0,
          sx: Math.max(c, 0.04) / Math.max(Math.cos(l0), 0.04),
          fade: smoothstep(clamp(c / fadeDiv, 0, 1)),
        };
      };

      const om = orbit(G.mouthY + faceD, 0, 0.12, 0.2, 0.45);
      const mouthY = G.mouthY + faceD + (om.y - (G.mouthY + faceD)) * 0.3 - 3 * bump;
      const mouthSX = Math.max(om.sx, 0.05) * (f.mouthScale || 1);
      el.mouthG.style.display = om.c < 0.06 ? "none" : "";
      el.mouthG.style.opacity = om.fade.toFixed(3);
      el.mouthG.setAttribute(
        "transform",
        `translate(${om.x.toFixed(2)} ${mouthY.toFixed(2)}) scale(${mouthSX.toFixed(3)} 1)`
      );

      el.blush.setAttribute("opacity", clamp((f.blush || 0) * 0.62, 0, 0.78).toFixed(3));
      el.blush.style.display = "";
      for (let i = 0; i < this.blushEls.length; i++) {
        const bEl = this.blushEls[i];
        if (!bEl) continue;
        const o = orbit(G.blushY + faceD, i === 0 ? -G.blushX : G.blushX, 0, 0, 0.4);
        bEl.style.display = o.c < 0.1 ? "none" : "";
        bEl.setAttribute("opacity", o.fade.toFixed(3));
        bEl.setAttribute(
          "transform",
          `translate(${o.x.toFixed(2)} ${o.y.toFixed(2)}) scale(${Math.max(o.sx, 0.05).toFixed(3)} 1)`
        );
      }

      el.bunHl.setAttribute(
        "transform",
        `translate(${(-Math.sin(phi) * 48).toFixed(1)} ${(spi * 26).toFixed(1)})`
      );

      this.faceD = faceD;
      this.pitchSquash = pitchSquash;
      void fe; void domeK; void top; void rise; void settle;
    }
  }

  BurgerArt.FORM_TIERS = FORM_TIERS;
  BurgerArt.BUN_D = BUN_D;
  g.BURGER_ART = { BurgerArt, FORM_TIERS, bunMorphPath, lettucePath };
})(window);
/* L3 — Grok eye geometry → burger face calibration.
   The Grok engine draws in its native 259-unit space (centre Re = 114.2705).
   The burger disc is radius 232 in the 1024 viewBox, so everything Grok-native
   is scaled by K = 232 / Re inside the #grok-bridge group.

   Grok's 25 eye pairs are drawn at different absolute spots on its 3D blob; a
   flat burger bun cannot host that drift. Each pair is therefore translated
   once so its midpoint sits at (Re, Re), then re-proportioned to the burger
   icon's eye style (round by default, short capsules for the animated ones —
   see `stylizeEyes` below). face.sx/sy/eye were then solved against eye #0:
     two-eye centre spacing → 212 px (EYE_DX = 50 Grok units, icon = 213 px)
     single-eye diameter    → 66 px (EYE_D = 66, burger eyeR = 33)
     eye midline            → y = 484 (burger GEO.eyeY)
   Keep them as constants — do not re-derive by eye. */
(function (g) {
  const Re = g.GROK_GEO.Re;
  const K = 232 / Re;

  // Rebuild every eye pair for a flat face. Grok authored its 25 pairs as two
  // *different* polygons sitting at different spots on a 3D sphere; kept raw,
  // the two eyes have different heights/slants and read as "crooked".
  // Here each pair uses the LEFT polygon for both eyes: the right one is its
  // exact horizontal mirror, both centroids are placed on the same Y, and the
  // pair keeps the icon's fixed eye spacing. Shape, morph and playlist are
  // untouched — only the pair's placement/mirroring changes.
  //
  // Grok spacing varies per expression (down to 166 px, up to 304 px on the
  // burger); the wide ones read as "eyes flaring out" next to the round icon
  // eyes and make the transition back to idle jump. Every pair now uses one
  // spacing: 50 Grok units → ≈212 px, matching the icon (213 px).
  const EYE_DX = 50;
  (function normalizeEyes() {
    const fx = g.GROK_GEO.eyes;
    const cen = (poly) => {
      let x = 0, y = 0;
      for (const p of poly) { x += p[0]; y += p[1]; }
      return [x / poly.length, y / poly.length];
    };
    for (let i = 0; i < fx.length; i++) {
      const [L] = fx[i];
      const c0 = cen(L);
      const dx = EYE_DX;

      // Upright the authored polygon: snap its principal axis to the nearest
      // of horizontal / vertical (closed eyes stay horizontal, slits and wide
      // eyes become upright). Shortest rotation, so expressions keep their
      // "up" direction.
      let sxx = 0, syy = 0, sxy = 0;
      for (const p of L) {
        const px = p[0] - c0[0], py = p[1] - c0[1];
        sxx += px * px; syy += py * py; sxy += px * py;
      }
      const ang = 0.5 * Math.atan2(2 * sxy, sxx - syy);
      const m = ((ang % Math.PI) + Math.PI) % Math.PI;
      const target = (m > Math.PI / 4 && m < (3 * Math.PI) / 4) ? Math.PI / 2 : 0;
      let delta = target - ang;
      while (delta > Math.PI / 2) delta -= Math.PI;
      while (delta < -Math.PI / 2) delta += Math.PI;
      const ca = Math.cos(delta), sa = Math.sin(delta);
      const rot = L.map(([x, y]) => {
        const px = x - c0[0], py = y - c0[1];
        return [c0[0] + px * ca - py * sa, c0[1] + px * sa + py * ca];
      });

      const left = rot.map(([x, y]) => [x - c0[0] + (Re - dx / 2), y - c0[1] + Re]);
      const right = rot.map(([x, y]) => [c0[0] - x + (Re + dx / 2), y - c0[1] + Re]);
      fx[i] = [left, right];
    }
  })();

  // raw face values (paintEyes multiplies by FACE_TUNE gap/height/size)
  const FACE = { x: 0, y: -21 / K, sx: 1.7692, sy: 1, eye: 1 };
  const FACE_TUNE = { size: 0.86, gap: 1.18, height: 1, eyeWidth: 1.111, eyeHeight: 0.92 };
  const EYE_SCALE_PROP = 0.92;

  // ---- burger eye styling -------------------------------------------------
  // Grok authored the 25 pairs on its 3D bot; after normalizeEyes most are
  // ellipses that differ only in aspect. The previous pass mapped every
  // non-lid pair to one circle, which left 16/25 pairs identical and 11 state
  // playlists with a single silhouette — the vendored eye morph still ran, but
  // was invisible. Instead each source index maps onto a small burger eye
  // vocabulary, chosen per EYE_PLAYLIST so co-occurring eyes differ (duplicate
  // source aspects such as 3/21 or 9/12 deliberately get different shapes).
  //
  // Sizes stay bounded around the icon eye: non-lid shapes are at most 88 tall
  // and 78 wide (closed lids #4/13/22 keep their authored dash, ~24 high).
  // Every polygon is rebuilt on the same 48 ray directions (`resample`), so
  // any two shapes morph vertex-aligned.
  const EYE_D = 66; // icon eye diameter in the 1024 viewBox
  // paintEyes' rest scale: polygon units → burger px (uniformEyes, eyeBoost 1)
  const EYE_PX_X = EYE_SCALE_PROP * FACE_TUNE.eyeWidth * K;
  const EYE_PX_Y = EYE_SCALE_PROP * FACE_TUNE.eyeHeight * K;

  // displayed px (x · EYE_PX_X, y · EYE_PX_Y)
  const SHAPES = {
    dot:   { kind: "ellipse", w: EYE_D, h: EYE_D },         // icon eye
    wide:  { kind: "ellipse", w: 78, h: 56 },                // wide awake
    squat: { kind: "ellipse", w: 70, h: 62 },                // wide, rounder than `wide`
    half:  { kind: "ellipse", w: 72, h: 46 },                // half-lidded flat stare
    oval:  { kind: "ellipse", w: 62, h: 72 },                // soft vertical oval
    tall2: { kind: "stadium", w: 58, h: 76 },
    tall:  { kind: "stadium", w: 52, h: 80 },
    slit2: { kind: "stadium", w: 50, h: 84 },
    slit:  { kind: "stadium", w: 44, h: 88 },
    // closed lids keep the authored polygon (three distinct lengths)
    dashA: { kind: "dash" }, dashB: { kind: "dash" }, dashC: { kind: "dash" },
  };
  // source index → burger shape. Re-check this if GROK_GEO.eyes grows.
  const EYE_SHAPE = [
    "dot", "tall", "tall", "squat", "dashA", "tall2", "oval", "tall", "slit2", "half",
    "slit2", "tall2", "half", "dashB", "tall", "tall2", "slit", "slit", "wide", "slit",
    "tall", "wide", "dashC", "slit2", "oval",
  ];

  (function stylizeEyes() {
    // Every Grok eye polygon has 48 vertices. Sampling all 25 pairs at the
    // same set of directions keeps vertex k ↔ vertex k aligned, so the morph
    // between any two eye types stays smooth (no dents from mismatched
    // parameterisation).
    const N = g.GROK_GEO.eyes[0][0].length;
    const ANGLES = Array.from({ length: N }, (_, k) => -Math.PI / 2 + (2 * Math.PI * k) / N);
    const DIRS = ANGLES.map((a) => [Math.cos(a), Math.sin(a)]);
    const centerOf = (poly) => {
      let x = 0, y = 0;
      for (const p of poly) { x += p[0]; y += p[1]; }
      return [x / poly.length, y / poly.length];
    };
    // Re-sample a closed polygon along DIRS: for each ray from the centre keep
    // the outermost boundary hit. The silhouette is preserved, only the vertex
    // positions along it are re-parameterised.
    const resample = (poly, [cx, cy]) => DIRS.map(([dx, dy]) => {
      let best = -1;
      for (let j = 0; j < poly.length; j++) {
        const p = poly[j], q = poly[(j + 1) % poly.length];
        const ex = q[0] - p[0], ey = q[1] - p[1];
        const wx = p[0] - cx, wy = p[1] - cy;
        const den = dx * ey - dy * ex;
        if (Math.abs(den) < 1e-9) continue;
        const t = (wx * ey - wy * ex) / den;
        const u = (wx * dy - wy * dx) / den;
        if (t > 0 && u >= 0 && u <= 1 && t > best) best = t;
      }
      if (best < 0) best = Math.max(...poly.map((p) => Math.hypot(p[0] - cx, p[1] - cy)));
      return [cx + dx * best, cy + dy * best];
    });
    const ellipse = ([cx, cy], rx, ry) => DIRS.map(([dx, dy]) => {
      const r = 1 / Math.sqrt((dx / rx) ** 2 + (dy / ry) ** 2);
      return [cx + dx * r, cy + dy * r];
    });
    // Clean vertical pill (stadium): endpoint radius = half width, so the
    // short sides are perfect semicircles. Built in displayed px and mapped
    // back through paintEyes' anisotropic scale, then re-sampled on DIRS.
    const stadium = ([cx, cy], halfW, halfH) => {
      const cap = Math.max(0, halfH - halfW);
      const n = 16;
      const pts = [];
      const push = (x, y) => pts.push([cx + x / EYE_PX_X, cy + y / EYE_PX_Y]);
      for (let k = 0; k <= n; k++) {
        const t = Math.PI + (Math.PI * k) / n;
        push(halfW * Math.cos(t), -cap + halfW * Math.sin(t));
      }
      for (let k = 0; k <= n; k++) {
        const t = (Math.PI * k) / n;
        push(halfW * Math.cos(t), cap + halfW * Math.sin(t));
      }
      return resample(pts, [cx, cy]);
    };

    const fx = g.GROK_GEO.eyes;
    for (let i = 0; i < fx.length; i++) {
      const spec = SHAPES[EYE_SHAPE[i]] || SHAPES.dot;
      fx[i] = fx[i].map((poly) => {
        const c = centerOf(poly);
        if (spec.kind === "dash") return resample(poly, c);
        if (spec.kind === "stadium") return stadium(c, spec.w / 2, spec.h / 2);
        return ellipse(c, spec.w / 2 / EYE_PX_X, spec.h / 2 / EYE_PX_Y);
      });
    }
  })();

  const BRIDGE = `translate(512 505) scale(${K.toFixed(6)}) translate(${-Re} ${-Re})`;

  // ---- bun-ellipse "cylinder" for the eye turn projection -----------------
  // eyes.js wraps each eye around a `turn` cylinder using span() at the eye
  // row. The Grok disc ring would clamp the eye at ±90° of a 232-radius disc;
  // the burger bun is the old face rig's ellipse instead (rowHalf). The eye
  // group is translated by (0 faceD) *after* the bridge, so the ring must sit
  // faceD px higher in pre-translate Grok space: BUN_CY − faceD. Quantise faceD
  // to 0.5 px — it is only non-zero during the camera-rise morph.
  const RING_N = 96;
  const ringCache = new Map();
  function faceRingAt(faceD = 0) {
    const d = Math.round(faceD * 2) / 2;
    let ring = ringCache.get(d);
    if (ring) return ring;
    const T = g.BURGER_TABLES;
    const cyG = Re + (T.FACE_CY - d - 505) / K;
    const rxG = T.GEO.bunHalf / K;
    const ryG = T.FACE_RY / K;
    ring = [];
    for (let i = 0; i < RING_N; i++) {
      const a = (i / RING_N) * Math.PI * 2;
      ring.push([Re + rxG * Math.cos(a), cyG + ryG * Math.sin(a)]);
    }
    ringCache.set(d, ring);
    return ring;
  }

  // The burger silhouette in 1024-viewBox px (lettuce tips ↔ bottom bun, bun
  // top ↔ ground). Both the particle rings below are sized from it.
  const silhouette = (() => {
    const T = g.BURGER_TABLES;
    return {
      left: Math.min(T.GEO.cx - T.GEO.bunHalf, T.LETTUCE_GEN.x0),
      right: Math.max(T.GEO.cx + T.GEO.bunHalf, T.LETTUCE_GEN.x1),
      top: T.GEO.bunTop,
      bottom: T.GEO.groundY - 6,
    };
  })();

  // Burst particles spawn on a ring *around the burger silhouette*, not on the
  // 232-radius Grok disc: the bun is much bigger than the disc, so a disc-sized
  // burst starts buried behind the art and only a few motes ever show. The ring
  // follows the silhouette's bounding ellipse, inflated a little, expressed in
  // Grok units (pre-bridge).
  const BURST_MARGIN = 14;
  const burstRing = {
    cx: ((silhouette.left + silhouette.right) / 2 - g.BURGER_TABLES.GEO.cx) / K,
    cy: ((silhouette.top + silhouette.bottom) / 2 - 505) / K,
    rx: ((silhouette.right - silhouette.left) / 2 + BURST_MARGIN) / K,
    ry: ((silhouette.bottom - silhouette.top) / 2 + BURST_MARGIN) / K,
  };
  const BURST_SPAWN = Object.freeze(burstRing);

  // Belt ribbons ride `scale() * 116` Grok units and the replica body radius is
  // Re, so its ribbons hug the silhouette. The full burger is ~1.47× wider
  // (lettuce tips at 340 px vs the 232-radius disc) — a disc-sized ring pierces
  // the bun. The belt radius therefore follows the form morph: full → bun
  // half-width, replica/orb → the disc. `fx.js` still applies the vendored
  // 116/Re factor on top, so the replica path is unchanged.
  // The ring rides the un-transformed bridge while the burger leans with the
  // pointer (leanX/leanY up to 13/8 px), sways through tricks (±8 px) and
  // squashes a few percent — so keep clearance beyond the resting silhouette or
  // the outer edge clips when the body deforms.
  const BELT_CLEAR = 44; // 1024-viewBox px
  const BUN_BELT = ((silhouette.right - silhouette.left) / 2 + BELT_CLEAR) / K;
  function beltRadiusFor(formE) {
    const t = formE < 0 ? 0 : formE > 1 ? 1 : formE;
    return Re + (BUN_BELT - Re) * (1 - t);
  }
  // Grok's ribbon band width is authored against the 114-radius body; on the
  // wider burger the same Grok-sized band reads proportionally thin, so the
  // belt thickness follows the same ratio as the belt radius.
  function beltScaleFor(formE) {
    return beltRadiusFor(formE) / Re;
  }

  // Notification badge anchor: upper-right of the bun (45° on the face ellipse
  // in the 1024 viewBox), converted to Grok units pre-bridge. The vendored
  // engine parks the badge at the disc top-centre [Re, shape.top]; on the
  // burger the dot reads better pinned to the bun's upper-right edge. Subtract
  // faceD so the badge stays on the bun after the eye group's camera-rise
  // translate, the same way faceRingAt does.
  function badgePosAt(faceD = 0) {
    const T = g.BURGER_TABLES;
    const a = Math.PI / 4;
    const x = T.GEO.cx + T.GEO.bunHalf * Math.cos(a);
    const y = T.FACE_CY - T.FACE_RY * Math.sin(a) - faceD;
    return [Re + (x - T.GEO.cx) / K, Re + (y - 505) / K];
  }

  function makeShape() {
    const path = g.GROK_FX.circlePathOf(Re);
    return {
      path,
      face: FACE,
      top: 0.01,
      bottom: 228.44,
      radius: Re,
      beltRadius: Re,
      burstSpawn: BURST_SPAWN,
      tiltScale: 1,
      label: "burger disc",
    };
  }

  g.BURGER_FACE_MAP = { K, Re, FACE, FACE_TUNE, EYE_SCALE_PROP, BRIDGE, BURST_SPAWN, BUN_BELT, beltRadiusFor, beltScaleFor, makeShape, faceRingAt, badgePosAt };
})(window);
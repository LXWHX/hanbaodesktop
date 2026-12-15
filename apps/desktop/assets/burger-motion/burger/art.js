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

  // size = round-end scale, abstract = how much detail is dropped (1 keeps the
  // disc + rim and lets the face go). `replica` is the 1:1 lifecycle end state.
  const FORM_TIERS = {
    full: { size: 1, abstract: 0 },
    orb: { size: 1, abstract: 0 },
    dot: { size: 0.62, abstract: 0 },
    replica: { size: 1, abstract: 1 },
  };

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
  <linearGradient id="let${u}" gradientUnits="userSpaceOnUse" x1="0" y1="558" x2="0" y2="830">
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
  <clipPath id="bottomClip${u}"><path d="${BOTTOM_D}"/></clipPath>
</defs>

<rect width="1024" height="1024" fill="url(#bg${u})"/>
<rect width="1024" height="1024" fill="url(#vig${u})"/>

<ellipse id="shadow${u}" cx="512" cy="898" rx="276" ry="18" fill="var(--shadowc)" opacity="0.2" filter="url(#soft${u})"/>

<g id="root${u}">
  <g id="bottomG${u}">
    <path d="${BOTTOM_D}" fill="url(#bottom${u})"/>
    <g clip-path="url(#bottomClip${u})">
      <ellipse cx="512" cy="690" rx="336" ry="58" fill="#000" opacity="0.15" filter="url(#contact${u})"/>
      <ellipse cx="424" cy="800" rx="210" ry="64" fill="#fff" opacity="0.055"/>
    </g>
    <path d="${BOTTOM_D}" fill="none" stroke="var(--bunshade)" stroke-opacity="0.18" stroke-width="2"/>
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
          <ellipse cx="402" cy="342" rx="262" ry="176" fill="url(#bunHl${u})" transform="rotate(-16 402 342)"/>
        </g>
        <ellipse id="bunBottomShade${u}" cx="512" cy="716" rx="400" ry="96" fill="url(#bunShade${u})" opacity="0.72"/>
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
        lettuceG: q(`#lettuceG${uid}`),
        lettuce: q(`#lettuce${uid}`),
        lettuceRim: q(`#lettuceRim${uid}`),
        head: q(`#headG${uid}`),
        topRing: q(`#topRing${uid}`),
        bunClipPath: q(`#bunClipPath${uid}`),
        bunBottomShade: q(`#bunBottomShade${uid}`),
        bunEdge: q(`#bunEdge${uid}`),
        bunRim: q(`#bunRim${uid}`),
        bunHl: q(`#bunHlG${uid}`),
        face: q(`#face${uid}`),
        mouthG: q(`#mouthG${uid}`),
        blush: q(`#blushG${uid}`),
        emotes: q(`#emotes${uid}`),
        overlay: q(`#overlay${uid}`),
        shadow: q(`#shadow${uid}`),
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
      this._bunMorphed = false;
      this.shadowAlpha = 0.2;
    }

    /* pose ctx from the engine + local form/decor state */
    paint(f) {
      const { el } = this;
      const body = f.body;
      const fe = f.formE;
      const domeK = smoothstep(clamp((fe - 0.02) / 0.80, 0, 1));
      const top = domeK;
      const rise = smoothstep(clamp(fe / 0.82, 0, 1));
      const settle = smoothstep(clamp((fe - 0.74) / 0.26, 0, 1));
      const bump = Math.sin(Math.PI * clamp(fe / 0.92, 0, 1));

      // root pose: the body layer composes one transform for root + eyes
      el.root.setAttribute("transform", f.bodyXform);

      const rounded = f.formKind !== "full" || f.formFromKind !== "full";
      const fromTier = FORM_TIERS[f.formFromKind] || FORM_TIERS.full;
      const toTier = FORM_TIERS[f.formKind] || FORM_TIERS.full;
      const frontTier = f.formKind === "full" ? toTier : fromTier;
      const badgeTier = f.formKind === "full" ? fromTier : toTier;
      const shrinkT = clamp((fe - 0.76) / 0.24, 0, 1);
      const shrinkK = 0.3 * shrinkT + 0.7 * smoothstep(shrinkT);
      const sizeMul = rounded ? lerp(frontTier.size, badgeTier.size, shrinkK) : 1;
      const abstract = lerp(frontTier.abstract, badgeTier.abstract, shrinkK);

      const bottomK = smoothstep(clamp((fe - 0.02) / 0.52, 0, 1));
      const goingUp = f.formDir >= 0;
      const baseFade = smoothstep(clamp((bottomK - (goingUp ? 0.56 : 0.76)) / (goingUp ? 0.11 : 0.07), 0, 1));
      el.bottom.setAttribute(
        "transform",
        `translate(0 ${(-70 * bottomK).toFixed(2)}) translate(${G.cx} 640) scale(${(1 - 0.45 * bottomK).toFixed(4)} ${(1 - 0.62 * bottomK).toFixed(4)}) translate(${-G.cx} -640)`
      );
      el.bottom.setAttribute("opacity", (1 - baseFade).toFixed(3));

      const letK = smoothstep(clamp((fe - 0.05) / 0.60, 0, 1));
      const letFade = smoothstep(clamp((fe - 0.58) / 0.22, 0, 1));
      const letX = clamp(body.lx, 0.86, 1.14) * (1 - 0.36 * letK);
      const letY = clamp(body.ly, 0.86, 1.16) * (1 - 0.74 * letK);
      el.lettuceG.setAttribute(
        "transform",
        `translate(0 ${(-30 * letK).toFixed(2)}) translate(${G.cx} 610) scale(${letX.toFixed(4)} ${letY.toFixed(4)}) translate(${-G.cx} -610)`
      );
      el.lettuceG.setAttribute("opacity", (1 - letFade).toFixed(3));

      const leafD = lettucePath(f.mt, body.amp, body.leafPhi);
      el.lettuce.setAttribute("d", leafD);
      el.lettuceRim.setAttribute("d", leafD);

      const headTilt = clamp(
        -(body.poseSpin || 0) * 0.05 + Math.sin(f.mt * 0.9) * 0.4 +
          body.leanX * 0.26 + (body.poseHead || 0),
        -10, 10
      );
      const headDrop = 30 * rise - 22 * settle;
      const headPop = 1 + 0.025 * Math.sin(Math.PI * settle);
      const headScale = sizeMul * headPop;
      const anchorY = lerp(470, 505, domeK);
      const backY = lerp(455, 505, domeK);
      // from above the head has no "up and down" of its own: bobs fold into the disc
      const headYOff = clamp(body.headY, -16, 16) * (1 - top);
      const tiltY = lerp(630, 505, top);
      const headXform =
        `translate(0 ${(headYOff + headDrop).toFixed(2)}) ` +
        `translate(512 ${anchorY.toFixed(1)}) scale(${headScale.toFixed(4)}) translate(-512 -${backY.toFixed(1)}) ` +
        `rotate(${headTilt.toFixed(2)} ${G.cx} ${tiltY.toFixed(0)})`;
      el.head.setAttribute("transform", headXform);
      // character reads these back to anchor the eye group: B ∘ H ∘ (0 faceD)
      this.headXform = headXform;

      el.face.setAttribute("opacity", abstract > 0.001 ? (1 - abstract).toFixed(3) : "1");
      el.bunHl.style.opacity = abstract > 0.001 ? (1 - abstract).toFixed(3) : "";
      // character reads this back so the Grok eyes can follow the same reveal
      // clock as the mouth during the disc ↔ burger morph
      this.faceAbstract = abstract;

      if (rounded) {
        const d = bunMorphPath(domeK);
        el.bunClipPath.setAttribute("d", d);
        el.bunEdge.setAttribute("d", d);
        el.bunRim.setAttribute("d", d);
        el.bunBottomShade.setAttribute("opacity", (0.72 * (1 - domeK)).toFixed(3));
        const ringK = 1 - Math.pow(1 - clamp((fe - 0.24) / 0.70, 0, 1), 3);
        const ringFade =
          smoothstep(clamp((fe - 0.02) / 0.22, 0, 1)) *
          (1 - smoothstep(clamp((abstract - 0.12) / 0.58, 0, 1)));
        el.topRing.setAttribute("opacity", ringFade.toFixed(3));
        const ringS = 0.52 + 0.48 * ringK;
        el.topRing.setAttribute("transform", `translate(512 505) scale(${ringS.toFixed(4)}) translate(-512 -505)`);
        el.bunRim.setAttribute("opacity", smoothstep(clamp((abstract - 0.12) / 0.62, 0, 1)).toFixed(3));
        this._bunMorphed = true;
      } else if (this._bunMorphed) {
        el.bunClipPath.setAttribute("d", BUN_D);
        el.bunEdge.setAttribute("d", BUN_D);
        el.bunRim.setAttribute("d", BUN_D);
        el.bunRim.setAttribute("opacity", "0");
        el.bunBottomShade.setAttribute("opacity", "0.72");
        el.topRing.setAttribute("opacity", "0");
        el.topRing.removeAttribute("transform");
        this._bunMorphed = false;
      }

      const lift = body.lift;
      const sinPhi = body.sinPhi;
      const sc = body.scale;
      el.shadow.setAttribute(
        "transform",
        `translate(${G.cx} 886) scale(${((1 - 0.3 * lift) * (1 - 0.11 * Math.abs(sinPhi)) * sc).toFixed(3)} ${((1 - 0.34 * lift) * sc).toFixed(3)}) translate(${-G.cx} -886)`
      );
      const groundK = smoothstep(clamp((fe - 0.05) / 0.42, 0, 1));
      el.shadow.setAttribute("opacity", (((this.shadowAlpha ?? 0.2) * (1 - 0.55 * lift)) * (1 - groundK)).toFixed(3));
      el.contactShadow.setAttribute("opacity", (0.17 * (1 - groundK)).toFixed(3));

      // decor (mouth / blush) rides the bun; the engine's eye paint sits above.
      // Old body rig: every feature is placed by `orbit()` on the bun ellipse,
      // so `turn` swings the face across the surface and `faceD` drops it with
      // the camera rise. The eye group gets the same faceD via character.
      const faceD = 16 * rise * (1 - settle);
      const phi = f.phi ?? 0;
      const spi = Math.sin(f.pitch ?? 0);
      const pitchSquash = 1 - 0.06 * Math.abs(spi);
      const gx = f.gazeX ?? 0;
      const gy = (f.gazeY ?? 0) - 7 * bump;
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

      // mouth
      const om = orbit(G.mouthY + faceD, 0, 0.12, 0.2, 0.45);
      const mouthY = G.mouthY + faceD + (om.y - (G.mouthY + faceD)) * 0.3 - 3 * bump;
      const mouthSX = Math.max(om.sx, 0.05) * (f.mouthScale || 1);
      el.mouthG.style.display = abstract > 0.5 || om.c < 0.06 ? "none" : "";
      el.mouthG.style.opacity = om.fade.toFixed(3);
      el.mouthG.setAttribute(
        "transform",
        `translate(${om.x.toFixed(2)} ${mouthY.toFixed(2)}) scale(${mouthSX.toFixed(3)} 1)`
      );

      // blush: each side orbits on its own so it fades/compresses with the turn
      el.blush.setAttribute("opacity", clamp(((f.blush || 0) + 0.18 * bump) * 0.62, 0, 0.78).toFixed(3));
      el.blush.style.display = abstract > 0.5 ? "none" : "";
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
    }
  }

  BurgerArt.FORM_TIERS = FORM_TIERS;
  BurgerArt.BUN_D = BUN_D;
  g.BURGER_ART = { BurgerArt, FORM_TIERS, bunMorphPath, lettucePath };
})(window);
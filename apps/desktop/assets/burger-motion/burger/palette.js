/* L3 — palette → CSS variables + Grok FX colour remap.
   All Grok overlay/particle colours are derived from these eight burger
   palettes; no Grok colour value survives in src/. */
(function (g) {
  const M = g.BURGER_MATH;
  const T = g.BURGER_TABLES;
  const { mixHex, luma, contrast } = M;

  // Dynamic overlay prop colour (--fg): prefer the lettuce accent so props stay
  // inside the burger palette, but keep WCAG graphical contrast >= 3:1 against
  // the stage background (and against the bun too when a lettuce tone satisfies
  // both, e.g. black). Falls back to --stage-ink only when no lettuce tone clears
  // the stage contrast floor (e.g. butter).
  function pickOverlayFg(p, accent2, accent, stageInk) {
    const cands = [accent2, p.lettuce[1], accent, stageInk];
    for (const c of cands) {
      if (contrast(c, p.bg[0]) >= 3 && contrast(c, p.bun[0]) >= 3) return c;
    }
    for (const c of cands) {
      if (contrast(c, p.bg[0]) >= 3) return c;
    }
    let best = cands[0], bestC = -1;
    for (const c of cands) {
      const k = contrast(c, p.bg[0]);
      if (k > bestC) { bestC = k; best = c; }
    }
    return best;
  }

  function derive(p) {
    const lightBg = luma(p.bg[1]) > 0.55;
    const stageInk = lightBg ? mixHex("#1B2529", p.ink, 0.12) : mixHex(p.bun[0], "#FFFFFF", 0.25);
    const accent = lightBg ? mixHex(p.lettuce[1], "#1B2529", 0.34) : p.lettuce[0];
    const accent2 = lightBg ? mixHex(p.lettuceShade, "#1B2529", 0.28) : p.lettuce[1];
    const fg = pickOverlayFg(p, accent2, accent, stageInk);
    const dust = luma(p.bg[1]) > 0.62 ? mixHex(p.bg[1], "#2B2B2B", 0.52) : "#FFF4DE";
    return { lightBg, stageInk, accent, accent2, fg, dust };
  }

  function apply(svg, id, eyeColor) {
    const p = T.PALETTES[id] || T.PALETTES.teal;
    const s = svg.style;
    s.setProperty("--bg1", p.bg[0]);
    s.setProperty("--bg2", p.bg[1]);
    s.setProperty("--bun1", p.bun[0]);
    s.setProperty("--bun2", p.bun[1]);
    s.setProperty("--bunshade", p.bunShade);
    s.setProperty("--let1", p.lettuce[0]);
    s.setProperty("--let2", p.lettuce[1]);
    s.setProperty("--letshade", p.lettuceShade);
    s.setProperty("--blush", p.blush);
    s.setProperty("--ink", p.ink);
    s.setProperty("--eye-ink", eyeColor || p.ink);
    s.setProperty("--hl", p.hl);
    s.setProperty("--bunlow", mixHex(p.bun[1], p.bunShade, 0.5));
    s.setProperty("--paper", luma(p.bg[1]) > 0.55 ? "#1E2A2E" : "#FFFBEF");

    const { stageInk, accent, accent2, fg, dust } = derive(p);
    s.setProperty("--stage-ink", stageInk);
    s.setProperty("--stage-accent", accent);
    s.setProperty("--stage-accent2", accent2);
    // Grok overlay glyphs / rings / parts paint with var(--fg). Dynamic pick
    // keeps the lettuce accent whenever readable and steps up to accent /
    // stageInk when a palette's accent2 falls below 3:1 on its stage.
    s.setProperty("--fg", fg);
    s.setProperty("--shadowc", mixHex(p.bg[1], "#0A0A0A", 0.8));
    svg.dataset.palette = T.PALETTES[id] ? id : "teal";

    return {
      palette: p,
      dust,
      stageInk,
      accent,
      accent2,
      fg,
      // Grok FX palette: neighbouring burger colours, no rainbow table.
      fx: {
        star: fg,
        palette: [p.lettuce[0], p.bun[0], p.lettuce[1], p.bunShade],
        ribbon: [p.lettuce[0], p.bun[0], p.lettuce[1]],
      },
    };
  }

  g.BURGER_PALETTE = { apply, derive };
})(window);
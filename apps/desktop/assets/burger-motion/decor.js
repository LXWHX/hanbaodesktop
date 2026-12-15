/* L3 — face decor: mouths (9 + chew loop), emotes (8), blush tint. */
(function (g) {
  const M = g.BURGER_MATH;
  const T = g.BURGER_TABLES;
  const { clamp, smoothstep, mixHex } = M;
  const NS = "http://www.w3.org/2000/svg";

  const ink = "var(--eye-ink)";

  /* ---------------------------------------------------------------- MOUTHS */

  // All mouth geometry is local: origin at the mouth centre, +y down.
  function mouthGeom(preset, m, t) {
    const def = T.MOUTHS[preset] || T.MOUTHS.line;
    const wMul = clamp(m.w / 48, 0.4, 2.2);
    const cMul = clamp(m.curve / 12, -2, 3);
    const sMul = clamp(m.weight / 12, 0.5, 2.4);
    const W = 46 * (def.w ?? 1) * wMul; // half-width in px
    const kind = def.kind;
    const out = { d: "", fill: false, strokeW: 13 * sMul };

    if (kind === "stroke" || kind === "wavy") {
      const curve = (def.curve ?? 0) * 26 * cMul;
      if (kind === "wavy") {
        const amp = 6 * (def.amp ?? 0.4) * cMul;
        const q = W / 3;
        out.d =
          `M${(-W).toFixed(1)} 0` +
          `Q${(-W + q / 2).toFixed(1)} ${(-amp).toFixed(1)} ${(-W / 3).toFixed(1)} 0` +
          `Q0 ${amp.toFixed(1)} ${(W / 3).toFixed(1)} 0` +
          `Q${(W - q / 2).toFixed(1)} ${(-amp).toFixed(1)} ${W.toFixed(1)} 0`;
      } else {
        const skew = def.skew || 0;
        const y0 = skew ? -curve * 0.55 : 0;
        const y1 = skew ? curve * 0.55 : 0;
        out.d = `M${(-W).toFixed(1)} ${y0.toFixed(1)}Q0 ${(curve * 2).toFixed(1)} ${W.toFixed(1)} ${y1.toFixed(1)}`;
      }
      return out;
    }

    if (kind === "chew") {
      const h = (6 + 11 * (0.5 + 0.5 * Math.sin(t * 8))) * (def.h ?? 1);
      const w = 22 * (def.w ?? 1);
      out.d = `M${(-w).toFixed(1)} 0C${(-w * 0.45).toFixed(1)} ${(-h * 0.2).toFixed(1)} ${(w * 0.45).toFixed(1)} ${(-h * 0.2).toFixed(1)} ${w.toFixed(1)} 0` +
        `C${(w * 0.5).toFixed(1)} ${h.toFixed(1)} ${(-w * 0.5).toFixed(1)} ${h.toFixed(1)} ${(-w).toFixed(1)} 0Z`;
      out.fill = true;
      return out;
    }

    // filled mouths
    const H = 46 * (def.h ?? 1) * (m.open ?? 1);
    const round = def.round ?? 0.6;
    const top = kind === "open" ? H * 0.62 : H * (0.12 + 0.1 * round);
    out.d =
      `M${(-W).toFixed(1)} 0` +
      `C${(-W * 0.46).toFixed(1)} ${(-top).toFixed(1)} ${(W * 0.46).toFixed(1)} ${(-top).toFixed(1)} ${W.toFixed(1)} 0` +
      `C${(W * 0.52).toFixed(1)} ${H.toFixed(1)} ${(-W * 0.52).toFixed(1)} ${H.toFixed(1)} ${(-W).toFixed(1)} 0Z`;
    out.fill = true;
    return out;
  }

  class MouthRig {
    constructor(parent) {
      this.slots = [];
      for (let i = 0; i < 2; i++) {
        const gEl = document.createElementNS(NS, "g");
        gEl.setAttribute("class", "bc-mouth-slot");
        const path = document.createElementNS(NS, "path");
        path.setAttribute("stroke", ink);
        path.setAttribute("stroke-linecap", "round");
        path.setAttribute("stroke-linejoin", "round");
        gEl.append(path);
        parent.appendChild(gEl);
        this.slots.push({ g: gEl, path, opacity: 0, target: 0, name: "" });
      }
      this.active = 0;
      this.preset = "line";
      this.slots[0].opacity = 1;
      this.slots[0].target = 1;
    }

    set(preset) {
      if (!T.MOUTHS[preset] || preset === this.preset) {
        if (T.MOUTHS[preset]) this.preset = preset;
        return;
      }
      this.preset = preset;
      this.active = 1 - this.active;
      const slot = this.slots[this.active];
      slot.name = preset;
      slot.target = 1;
      this.slots[1 - this.active].target = 0;
    }

    update(dt, t, m) {
      const def = T.MOUTHS[this.preset] || T.MOUTHS.line;
      const geom = mouthGeom(this.preset, m, t);
      for (let i = 0; i < 2; i++) {
        const s = this.slots[i];
        s.opacity += (s.target - s.opacity) * Math.min(1, dt * 12);
        const a = clamp(s.opacity, 0, 1);
        if (i === this.active) {
          s.path.setAttribute("d", geom.d);
          s.path.setAttribute("fill", geom.fill ? ink : "none");
          s.path.setAttribute("stroke-width", geom.fill ? "0" : geom.strokeW.toFixed(1));
          s.path.setAttribute("stroke", ink);
        }
        s.g.setAttribute("opacity", a.toFixed(3));
        s.g.style.display = a < 0.01 ? "none" : "";
        void def;
      }
    }

    destroy() {
      for (const s of this.slots) s.g.remove();
      this.slots.length = 0;
    }
  }

  /* ---------------------------------------------------------------- EMOTES */

  const SPRITE = {
    sweat: (c) => `<path d="M0 -13C9 -1 10 8 0 13C-10 8 -9 -1 0 -13Z" fill="${c}"/><path d="M-3 -2C-5 2 -4 6 -1 8" stroke="#fff" stroke-opacity="0.6" stroke-width="2.4" fill="none" stroke-linecap="round"/>`,
    vein: (c) => `<g stroke="${c}" stroke-width="3.2" fill="none" stroke-linecap="round"><path d="M-9 -3L-3 0L-9 3"/><path d="M9 -3L3 0L9 3"/><path d="M-3 -9L0 -3L3 -9"/><path d="M-3 9L0 3L3 9"/></g>`,
    tear: (c) => `<path d="M0 -14C10 -2 11 8 0 14C-11 8 -10 -2 0 -14Z" fill="${c}" opacity="0.95"/><ellipse cx="-2.6" cy="4" rx="2.2" ry="3.4" fill="#fff" opacity="0.55"/>`,
    question: (c) => `<text x="0" y="9" text-anchor="middle" font-family="Georgia,serif" font-size="34" font-weight="700" fill="${c}">?</text>`,
    exclamation: (c) => `<text x="0" y="10" text-anchor="middle" font-family="Georgia,serif" font-size="38" font-weight="700" fill="${c}">!</text>`,
    heart: (c) => `<path d="M0 12C-10 4 -14 -3 -9.5 -7.5C-5.5 -11.5 -1 -9 0 -5C1 -9 5.5 -11.5 9.5 -7.5C14 -3 10 4 0 12Z" fill="${c}"/>`,
    note: (c) => `<g fill="${c}"><ellipse cx="-5" cy="9" rx="5" ry="3.6" transform="rotate(-18 -5 9)"/><rect x="0" y="-14" width="2.8" height="22" rx="1.2"/><path d="M2 -14C8 -12 11 -8 9 -3C7 -7 5 -9 2 -9Z"/></g>`,
    sparkle: (c) => `<path d="M0 -14C1.6 -4.6 4.6 -1.6 14 0C4.6 1.6 1.6 4.6 0 14C-1.6 4.6 -4.6 1.6 -14 0C-4.6 -1.6 -1.6 -4.6 0 -14Z" fill="${c}"/>`,
    dizzy: (c) => `<path d="M0 0C3 -3.5 8 -1.5 7.5 3C7 8.5 -1 10.5 -5.5 6.5C-11 1.5 -9.5 -8.5 -2 -11.5C6.5 -15 15.5 -8.5 15 1.5C14.5 10 8 15 -1 15.5" stroke="${c}" stroke-width="3.2" fill="none" stroke-linecap="round"/>`,
  };

  const EMOTE_ANCHOR = {
    sweat: [70, -30], vein: [86, -54], tear: [96, 34], question: [86, -46],
    exclamation: [84, -50], heart: [80, -46], note: [90, -36], sparkle: [78, -52],
    dizzy: [82, -50],
  };

  class EmoteLayer {
    constructor(parent, geo) {
      this.parent = parent;
      this.geo = geo;
      this.items = [];
      this.detail = "full";
    }

    show(kind, opts = {}) {
      if (!SPRITE[kind]) return;
      if (this.detail === "icon") return;
      const NS2 = NS;
      const el = document.createElementNS(NS2, "g");
      el.setAttribute("class", "bc-emote");
      const color = kind === "heart" ? "var(--blush)" : kind === "note" ? "var(--stage-accent, var(--let1))" : "var(--stage-ink, var(--ink))";
      el.innerHTML = SPRITE[kind](color);
      const [dx, dy] = EMOTE_ANCHOR[kind] || [80, -40];
      el.setAttribute("transform", `translate(${this.geo.emoteX + dx} ${this.geo.emoteY + dy}) scale(0.01)`);
      this.parent.appendChild(el);
      this.items.push({
        el, kind, life: 0,
        hold: (opts.hold ?? 1600) / 1000,
        dx, dy,
        rot: (Math.random() < 0.5 ? -1 : 1) * (4 + Math.random() * 8),
        phase: Math.random() * 6.28,
      });
    }

    clear() {
      for (const it of this.items) it.el.remove();
      this.items.length = 0;
    }

    update(t, dt) {
      for (let i = this.items.length - 1; i >= 0; i--) {
        const it = this.items[i];
        it.life += dt;
        const inT = 0.45;
        const outT = 0.4;
        const total = it.hold + inT + outT;
        if (it.life >= total) {
          it.el.remove();
          this.items.splice(i, 1);
          continue;
        }
        const u = clamp(it.life / inT, 0, 1);
        const s = smoothstep(u) * (1 + 0.12 * Math.sin(u * Math.PI * 0.9));
        const fade = it.life > it.hold + inT
          ? 1 - clamp((it.life - it.hold - inT) / outT, 0, 1)
          : clamp(it.life / 0.12, 0, 1);
        const float = Math.sin(t * 2.1 + it.phase) * 3.2;
        const drift = Math.sin(t * 1.3 + it.phase) * 2.4;
        const angle = it.kind === "dizzy" ? it.life * 420 : it.rot * (1 - u * 0.4);
        it.el.setAttribute(
          "transform",
          `translate(${(this.geo.emoteX + it.dx + drift).toFixed(1)} ${(this.geo.emoteY + it.dy - (1 - s) * 14 + float).toFixed(1)}) ` +
          `scale(${s.toFixed(3)}) rotate(${angle.toFixed(1)})`
        );
        it.el.setAttribute("opacity", fade.toFixed(3));
      }
    }
  }

  /* ----------------------------------------------------------- gallery bits */

  function mouthMarkup(name, w = 64) {
    const geom = mouthGeom(name, { w: 48, curve: 12, weight: 12, open: 1 }, 0);
    const body = geom.fill
      ? `<path d="${geom.d}" fill="currentColor"/>`
      : `<path d="${geom.d}" fill="none" stroke="currentColor" stroke-width="${geom.strokeW}" stroke-linecap="round"/>`;
    return `<svg viewBox="-46 -40 92 80" width="${w}" height="${(w / 92) * 80}" aria-hidden="true">` +
      `<g transform="translate(0 0)">${body}</g></svg>`;
  }

  // readable blush tint: derive from the palette, allow a per-call override
  function blushColor(palette, level = 1, tint) {
    if (tint) return tint;
    const base = palette?.blush || "#EFA98E";
    const inkC = palette?.ink || "#2B5970";
    return level > 0.85 ? mixHex(base, "#E8657F", 0.35) : mixHex(base, inkC, 0.06);
  }

  g.BURGER_DECOR = {
    MouthRig, EmoteLayer, mouthGeom,
    mouthMarkup, blushColor,
  };
})(window);

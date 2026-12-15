/* L3 — SVG particle kit.
   Each action speaks its own language:
   - jump / land : low, soft dust haze spreading along the ground
   - spin        : short comet arcs orbiting the body
   - wiggle      : speed lines flicking out on both sides
   - tap / mood  : little stars around the head, confetti from above
*/
(function (g) {
  const NS = "http://www.w3.org/2000/svg";
  const { rand, clamp, mixHex } = g.BURGER_MATH;

  const STAR = "M0 -12L3 -3L12 0L3 3L0 12L-3 3L-12 0L-3 -3Z";
  const TAU = Math.PI * 2;
  let UID = 0;

  const easeOut = (u) => 1 - Math.pow(1 - u, 3);

  const arc = (cx, cy, rx, ry, a0, a1) => {
    const x0 = cx + Math.cos(a0) * rx;
    const y0 = cy + Math.sin(a0) * ry;
    const x1 = cx + Math.cos(a1) * rx;
    const y1 = cy + Math.sin(a1) * ry;
    const large = Math.abs(a1 - a0) > Math.PI ? 1 : 0;
    const sweep = a1 > a0 ? 1 : 0;
    return `M${x0.toFixed(1)} ${y0.toFixed(1)}A${rx.toFixed(1)} ${ry.toFixed(1)} 0 ${large} ${sweep} ${x1.toFixed(1)} ${y1.toFixed(1)}`;
  };

  class Particles {
    constructor(svg, layer) {
      this.svg = svg;
      this.layer = layer;
      this.items = [];
      this.palette = null;
      this.dust = "#FFF4DE";
      this.density = 1;         // detail level: 1 full, 0.7 stage, 0.4 lite, 0 icon
      this.uid = "burgerfx" + ++UID;
      this.sparkColors = ["#C1E099", "#2B5970", "#8CBA67"];
      this.arcColors = ["#C1E099", "#FFFBEF", "#8CBA67"];
      this.lineColors = ["#C1E099", "#FFFBEF", "#2B5970"];

      const defs = document.createElementNS(NS, "defs");
      const grad = document.createElementNS(NS, "radialGradient");
      grad.setAttribute("id", this.uid);
      this.dustA = document.createElementNS(NS, "stop");
      this.dustA.setAttribute("offset", "0");
      this.dustA.setAttribute("stop-opacity", "0.72");
      this.dustB = document.createElementNS(NS, "stop");
      this.dustB.setAttribute("offset", "0.7");
      this.dustB.setAttribute("stop-opacity", "0.18");
      this.dustC = document.createElementNS(NS, "stop");
      this.dustC.setAttribute("offset", "1");
      this.dustC.setAttribute("stop-opacity", "0");
      grad.append(this.dustA, this.dustB, this.dustC);
      defs.appendChild(grad);

      const filter = document.createElementNS(NS, "filter");
      this.blurId = this.uid + "b";
      filter.setAttribute("id", this.blurId);
      filter.setAttribute("class", "bc-blur");
      filter.setAttribute("x", "-40%");
      filter.setAttribute("y", "-40%");
      filter.setAttribute("width", "180%");
      filter.setAttribute("height", "180%");
      const blur = document.createElementNS(NS, "feGaussianBlur");
      blur.setAttribute("stdDeviation", "5");
      filter.appendChild(blur);
      defs.appendChild(filter);

      this.layer.appendChild(defs);
      this._tintDust();
    }

    _tintDust() {
      this.dustA.setAttribute("stop-color", this.dust);
      this.dustB.setAttribute("stop-color", this.dust);
      this.dustC.setAttribute("stop-color", this.dust);
    }

    setPalette(p, dust) {
      this.palette = p;
      if (dust) this.dust = dust;
      this._tintDust();
      if (p) {
        this.sparkColors = [p.lettuce[0], p.ink, p.lettuce[1]];
        this.arcColors = [p.lettuce[0], p.bun[0], p.lettuce[1]];
        this.lineColors = [p.lettuce[0], p.bun[0], p.ink];
      }
    }

    _el(tag) {
      const el = document.createElementNS(NS, tag);
      this.layer.appendChild(el);
      return el;
    }

    _n(v) {
      return Math.max(0, Math.round((v || 0) * this.density));
    }

    clear() {
      for (const p of this.items) p.el.remove();
      this.items.length = 0;
    }

    /* --- ground contact: a wide, soft haze + a few drifting puffs --- */
    puff(x, y, opts = {}) {
      const power = clamp(opts.power ?? 1, 0.2, 2);
      const n = this._n(opts.n ?? 6);
      if (!this.density) return;
      if (opts.ring !== false) {
        const el = this._el("ellipse");
        el.setAttribute("fill", `url(#${this.uid})`);
        el.setAttribute("cx", x.toFixed(1));
        el.setAttribute("cy", y.toFixed(1));
        this.items.push({
          kind: "haze", el, x, y, life: 0, max: 0.52,
          r0: 55 + 26 * power, r1: 195 + 130 * power,
          o: 0.3 + 0.18 * power,
        });
      }
      for (let i = 0; i < n; i++) {
        const el = this._el("circle");
        const size = rand(14, 30) * (0.6 + 0.4 * power);
        el.setAttribute("r", size.toFixed(1));
        el.setAttribute("fill", `url(#${this.uid})`);
        const dir = i % 2 ? 1 : -1;
        this.items.push({
          kind: "dust", el,
          x: x + rand(-110, 110), y: y + rand(-10, 8),
          vx: dir * rand(40, 165) * power,
          vy: -rand(3, 24) * power,
          size, life: 0, max: rand(0.45, 0.8),
          o: rand(0.22, 0.46) * (0.6 + 0.3 * power),
        });
      }
    }

    /* --- top view: flat rings rippling out from the disc (no floor, no dust) --- */
    ripple(x, y, opts = {}) {
      if (!this.density) return;
      const power = clamp(opts.power ?? 1, 0.2, 2);
      const n = Math.max(1, Math.round((opts.n ?? 2) * this.density));
      for (let i = 0; i < n; i++) {
        const el = this._el("circle");
        el.setAttribute("fill", "none");
        el.setAttribute("stroke", this.arcColors[i % this.arcColors.length]);
        el.setAttribute("cx", x.toFixed(1));
        el.setAttribute("cy", y.toFixed(1));
        this.items.push({
          kind: "ripple", el,
          r0: (opts.r0 ?? 220) * (0.85 + 0.15 * power) * (1 + i * 0.05),
          r1: (opts.r1 ?? 340) * (0.7 + 0.4 * power) * (1 + i * 0.08),
          w: opts.w ?? 9,
          o: (opts.o ?? 0.5) * (1 - 0.3 * i),
          life: 0, delay: i * 0.07, max: (opts.max ?? 0.7) + i * 0.08,
        });
      }
    }

    /* --- little stars popping around the head --- */
    sparkles(cx, cy, opts = {}) {
      const n = this._n(opts.n ?? 6);
      if (!n) return;
      const r0 = opts.r0 ?? 200;
      const r1 = opts.r1 ?? 300;
      const a0 = opts.a0 ?? -Math.PI * 0.94;
      const a1 = opts.a1 ?? -Math.PI * 0.06;
      const flat = opts.flat ?? 0.8;
      for (let i = 0; i < n; i++) {
        const u = (i + 0.5) / n;
        const a = a0 + (a1 - a0) * u + rand(-0.14, 0.14);
        const r = rand(r0, r1);
        const el = this._el("path");
        el.setAttribute("d", STAR);
        el.setAttribute("fill", this.sparkColors[i % this.sparkColors.length]);
        this.items.push({
          kind: "spark", el,
          x: cx + Math.cos(a) * r,
          y: cy + Math.sin(a) * r * flat,
          vx: Math.cos(a) * rand(8, 34),
          vy: Math.sin(a) * rand(6, 22) - rand(0, 16),
          size: rand(0.9, 1.55) * (opts.scale ?? 1),
          rot: rand(-24, 24), vr: rand(-70, 70),
          life: 0, delay: rand(0, 0.16), max: rand(0.46, 0.8),
        });
      }
    }

    /* --- spin trail: short comet arcs orbiting the body ---
     * cx/cy live in the same 1024 viewBox as BURGER_OVERLAY.DOT (512, 505), so
     * the ribbon particles planned next can reuse the dot anchor unchanged. */
    swirl(cx, cy, opts = {}) {
      const n = this._n(opts.n ?? 3);
      if (!n) return;
      for (let i = 0; i < n; i++) {
        const el = this._el("path");
        el.setAttribute("fill", "none");
        el.setAttribute("stroke", this.arcColors[i % this.arcColors.length]);
        el.setAttribute("stroke-linecap", "round");
        el.setAttribute("stroke-width", (14 - i * 2).toFixed(1));
        el.setAttribute("filter", `url(#${this.blurId})`);
        el.setAttribute("d", arc(0, 0, 392, 302, -0.78, -0.02));
        this.items.push({
          kind: "swirl", el, cx, cy,
          life: 0, max: 0.64, delay: i * 0.06,
          rot0: -70 + i * 120, sweep: 155,
          o: 0.62 - i * 0.1,
        });
      }
    }

    /* --- shiver: short speed lines flicking out on both sides --- */
    shiver(cx, cy, opts = {}) {
      const n = this._n(opts.n ?? 3);
      if (!n) return;
      for (let side = 0; side < 2; side++) {
        const dir = side ? 1 : -1;
        for (let i = 0; i < n; i++) {
          const el = this._el("line");
          el.setAttribute("stroke", this.lineColors[i % this.lineColors.length]);
          el.setAttribute("stroke-width", (8 - i).toFixed(1));
          el.setAttribute("stroke-linecap", "round");
          this.items.push({
            kind: "line", el,
            x: cx + dir * (352 + i * 30),
            y: cy + (i - (n - 1) / 2) * 52 + rand(-5, 5),
            dir, len: rand(34, 66),
            life: 0, delay: i * 0.02, max: rand(0.3, 0.44),
            o: 0.5 - i * 0.08,
          });
        }
      }
    }

    /* --- paper confetti drifting down around the head --- */
    confetti(x, y, opts = {}) {
      const n = this._n(opts.n ?? 20);
      if (!n) return;
      const power = opts.power ?? 1;
      const p = this.palette;
      const colors = p
        ? [p.lettuce[0], p.bun[0], p.lettuce[1], p.bun[1]]
        : ["#C1E099", "#FFFBEF", "#8CBA67", "#F4DFBD"];
      for (let i = 0; i < n; i++) {
        const el = this._el("rect");
        const w = rand(9, 16);
        const h = w * rand(0.45, 0.8);
        el.setAttribute("width", w.toFixed(1));
        el.setAttribute("height", h.toFixed(1));
        el.setAttribute("rx", (w * 0.18).toFixed(1));
        el.setAttribute("fill", colors[i % colors.length]);
        if (p) {
          el.setAttribute("stroke", p.ink);
          el.setAttribute("stroke-opacity", "0.22");
          el.setAttribute("stroke-width", "0.8");
        }
        const side = i % 2 ? 1 : -1;
        this.items.push({
          kind: "confetti", el,
          x0: x + side * rand(70, 300),
          y: y + rand(-30, 80),
          vx: side * rand(10, 45),
          vy: rand(-20, 130) * power,
          w, h, phase: rand(0, TAU), sway: rand(10, 26),
          rot: rand(0, 360), vr: rand(-300, 300),
          life: 0, max: rand(1.3, 2.1),
        });
      }
    }

    /* --- landing crumbs: small bread bits that hop and settle --- */
    crumbs(x, y, opts = {}) {
      const n = this._n(opts.n ?? 5);
      if (!n) return;
      const p = this.palette;
      const fill = p ? mixHex(p.bun[1], p.bunShade, 0.35) : "#E4C69B";
      for (let i = 0; i < n; i++) {
        const w = rand(7, 14);
        const el = this._el("rect");
        el.setAttribute("width", w.toFixed(1));
        el.setAttribute("height", (w * 0.62).toFixed(1));
        el.setAttribute("rx", (w * 0.24).toFixed(1));
        el.setAttribute("fill", fill);
        const side = i % 2 ? 1 : -1;
        this.items.push({
          kind: "crumb", el,
          x: x + side * rand(20, 120), y: y - rand(0, 26),
          vx: side * rand(30, 120), vy: -rand(60, 200),
          rot: rand(0, 360), vr: rand(-220, 220),
          w, life: 0, delay: rand(0, 0.12), max: rand(0.7, 1.3),
        });
      }
    }

    /* --- cheese pull: a wavy strand stretching between two points --- */
    cheese(x, y, opts = {}) {
      if (!this._n(1)) return;
      const el = this._el("path");
      el.setAttribute("fill", "none");
      el.setAttribute("stroke", "#F7C64B");
      el.setAttribute("stroke-width", (opts.width ?? 13).toFixed(1));
      el.setAttribute("stroke-linecap", "round");
      this.items.push({
        kind: "cheese", el, x, y,
        len: opts.len ?? 150, life: 0, max: opts.max ?? 1.1,
        ph: rand(0, 6.28),
      });
    }

    update(dt) {
      const list = this.items;
      for (let i = list.length - 1; i >= 0; i--) {
        const p = list[i];
        p.life += dt;
        const t = p.life - (p.delay || 0);
        if (t < 0) continue;
        if (p.life >= p.max) {
          p.el.remove();
          list.splice(i, 1);
          continue;
        }
        const span = p.max - (p.delay || 0);
        const u = clamp(t / span, 0, 1);

        switch (p.kind) {
          case "haze": {
            const rx = p.r0 + (p.r1 - p.r0) * easeOut(u);
            p.el.setAttribute("rx", rx.toFixed(1));
            p.el.setAttribute("ry", (rx * 0.2).toFixed(1));
            p.el.setAttribute("opacity", (p.o * Math.pow(1 - u, 1.7)).toFixed(3));
            break;
          }
          case "dust": {
            p.vx *= 1 - Math.min(0.9, dt * 3.4);
            p.vy = p.vy * (1 - Math.min(0.9, dt * 2.2)) - 6 * dt;
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            const r = p.size * (1 + 0.9 * easeOut(u));
            p.el.setAttribute("cx", p.x.toFixed(1));
            p.el.setAttribute("cy", p.y.toFixed(1));
            p.el.setAttribute("r", r.toFixed(1));
            p.el.setAttribute("opacity", (p.o * Math.pow(1 - u, 1.4)).toFixed(3));
            break;
          }
          case "ripple": {
            const r = p.r0 + (p.r1 - p.r0) * easeOut(u);
            p.el.setAttribute("r", r.toFixed(1));
            p.el.setAttribute("stroke-width", (p.w * (1 - 0.8 * u)).toFixed(1));
            p.el.setAttribute("opacity", (p.o * Math.pow(1 - u, 1.6)).toFixed(3));
            break;
          }
          case "spark": {
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            p.vy += 22 * dt;
            p.rot += p.vr * dt;
            const grow = u < 0.2 ? easeOut(u / 0.2) : 1;
            const shrink = 1 - clamp((u - 0.55) / 0.45, 0, 1) * 0.75;
            const s = p.size * (0.25 + 0.75 * grow) * shrink;
            p.el.setAttribute(
              "transform",
              `translate(${p.x.toFixed(1)} ${p.y.toFixed(1)}) rotate(${p.rot.toFixed(1)}) scale(${s.toFixed(3)})`
            );
            p.el.setAttribute("opacity", clamp((u < 0.15 ? u / 0.15 : 1) * Math.pow(1 - u, 0.9), 0, 1).toFixed(3));
            break;
          }
          case "swirl": {
            const rot = p.rot0 + p.sweep * easeOut(u);
            p.el.setAttribute("transform", `translate(${p.cx} ${p.cy}) rotate(${rot.toFixed(1)})`);
            p.el.setAttribute("opacity", (p.o * Math.sin(u * Math.PI)).toFixed(3));
            break;
          }
          case "line": {
            const e = easeOut(u);
            const x1 = p.x + p.dir * (14 + 40 * e);
            const x2 = x1 + p.dir * p.len * (1 - 0.4 * e);
            p.el.setAttribute("x1", x1.toFixed(1));
            p.el.setAttribute("x2", x2.toFixed(1));
            p.el.setAttribute("y1", p.y.toFixed(1));
            p.el.setAttribute("y2", p.y.toFixed(1));
            p.el.setAttribute("opacity", (p.o * Math.sin(u * Math.PI)).toFixed(3));
            break;
          }
          case "crumb": {
            p.vy += 1500 * dt;
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            if (p.y > 880) { p.y = 880; p.vy *= -0.34; p.vx *= 0.6; }
            p.rot += p.vr * dt;
            p.el.setAttribute(
              "transform",
              `translate(${p.x.toFixed(1)} ${p.y.toFixed(1)}) rotate(${p.rot.toFixed(0)})`
            );
            p.el.setAttribute("opacity", clamp(Math.min(1, u * 10) * (1 - Math.pow(u, 4)), 0, 1).toFixed(3));
            break;
          }
          case "cheese": {
            const grow = easeOut(Math.min(u / 0.45, 1));
            const snap = u > 0.62 ? clamp((u - 0.62) / 0.18, 0, 1) : 0;
            const L = p.len * grow * (1 - snap * 0.55);
            let d = "";
            for (let k = 0; k <= 12; k++) {
              const q = k / 12;
              const xx = p.x + q * L;
              const yy = p.y + Math.sin(q * 5 + p.ph + t * 8) * 9 * Math.sin(q * Math.PI);
              d += `${k ? "L" : "M"}${xx.toFixed(1)} ${yy.toFixed(1)}`;
            }
            p.el.setAttribute("d", d);
            p.el.setAttribute("opacity", clamp(Math.sin(u * Math.PI) * 1.4, 0, 1).toFixed(3));
            p.el.setAttribute("stroke-width", (13 * (1 - snap * 0.5)).toFixed(1));
            break;
          }
          case "confetti": {            p.vy += 520 * dt;
            p.vx *= 1 - Math.min(0.9, dt * 1.5);
            p.x0 += p.vx * dt;
            p.x = p.x0 + Math.sin(p.phase + p.life * 3.4) * p.sway;
            p.y += p.vy * dt;
            p.rot += p.vr * dt;
            const hh = p.h * (0.35 + 0.65 * Math.abs(Math.cos(p.life * 4.5 + p.phase)));
            p.el.setAttribute("height", hh.toFixed(1));
            p.el.setAttribute(
              "transform",
              `translate(${p.x.toFixed(1)} ${p.y.toFixed(1)}) rotate(${p.rot.toFixed(0)} ${(p.w / 2).toFixed(1)} ${(hh / 2).toFixed(1)})`
            );
            p.el.setAttribute("opacity", clamp(Math.min(1, u * 8) * (1 - Math.pow(u, 3)), 0, 1).toFixed(3));
            break;
          }
          default:
            break;
        }
      }
    }
  }

  g.BURGER_FX = { Particles, Crumbs: Particles };
})(window);

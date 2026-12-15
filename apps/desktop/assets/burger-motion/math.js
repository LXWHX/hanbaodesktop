/* L1 — small math kit: springs, easing, polygons, smooth paths. */
(function (g) {
  const TAU = Math.PI * 2;
  const clamp = (n, a, b) => Math.min(b, Math.max(a, n));
  const lerp = (a, b, t) => a + (b - a) * t;
  const rand = (a, b) => a + Math.random() * (b - a);
  const sign = () => (Math.random() < 0.5 ? -1 : 1);
  const smoothstep = (t) => {
    const x = clamp(t, 0, 1);
    return x * x * (3 - 2 * x);
  };
  const easeOutCubic = (t) => 1 - Math.pow(1 - clamp(t, 0, 1), 3);
  const easeInOutCubic = (t) => {
    const x = clamp(t, 0, 1);
    return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
  };

  const spring = (x = 0) => ({ x, v: 0, t: x });

  // Semi-implicit Euler, sub-stepped so stiff springs stay stable.
  function stepSpring(s, freq, damp, dt) {
    const steps = clamp(Math.ceil(dt / (1 / 240)), 1, 16);
    const h = dt / steps;
    for (let i = 0; i < steps; i++) {
      const a = -2 * damp * freq * s.v - freq * freq * (s.x - s.t);
      s.v += a * h;
      s.x += s.v * h;
    }
    if (!Number.isFinite(s.x) || !Number.isFinite(s.v)) {
      s.x = s.t;
      s.v = 0;
    }
  }

  const f2 = (n) => (Math.round(n * 100) / 100).toString();

  // Catmull-Rom -> cubic Bezier, open polyline. Returns only the C segments,
  // so callers can prepend their own M/L and keep one continuous outline.
  function smoothSegments(pts, tension = 1) {
    const n = pts.length;
    if (n < 2) return "";
    const at = (i) => pts[clamp(i, 0, n - 1)];
    let d = "";
    for (let i = 0; i < n - 1; i++) {
      const p0 = at(i - 1);
      const p1 = at(i);
      const p2 = at(i + 1);
      const p3 = at(i + 2);
      const c1x = p1[0] + ((p2[0] - p0[0]) / 6) * tension;
      const c1y = p1[1] + ((p2[1] - p0[1]) / 6) * tension;
      const c2x = p2[0] - ((p3[0] - p1[0]) / 6) * tension;
      const c2y = p2[1] - ((p3[1] - p1[1]) / 6) * tension;
      d += `C${f2(c1x)} ${f2(c1y)} ${f2(c2x)} ${f2(c2y)} ${f2(p2[0])} ${f2(p2[1])}`;
    }
    return d;
  }

  function smoothPath(pts, tension = 1) {
    if (!pts.length) return "";
    return `M${f2(pts[0][0])} ${f2(pts[0][1])}` + smoothSegments(pts, tension);
  }

  // closed Catmull-Rom loop (wraps indices) — used for eye / mouth silhouettes
  function closedSegments(pts, tension = 1) {
    const n = pts.length;
    if (n < 3) return "";
    let d = "";
    for (let i = 0; i < n; i++) {
      const p0 = pts[(i - 1 + n) % n];
      const p1 = pts[i];
      const p2 = pts[(i + 1) % n];
      const p3 = pts[(i + 2) % n];
      const c1x = p1[0] + ((p2[0] - p0[0]) / 6) * tension;
      const c1y = p1[1] + ((p2[1] - p0[1]) / 6) * tension;
      const c2x = p2[0] - ((p3[0] - p1[0]) / 6) * tension;
      const c2y = p2[1] - ((p3[1] - p1[1]) / 6) * tension;
      d += `C${f2(c1x)} ${f2(c1y)} ${f2(c2x)} ${f2(c2y)} ${f2(p2[0])} ${f2(p2[1])}`;
    }
    return d;
  }

  function polyPath(pts, tension = 1) {
    if (!pts || pts.length < 3) return "";
    return `M${f2(pts[0][0])} ${f2(pts[0][1])}` + closedSegments(pts, tension) + "Z";
  }

  function polyBBox(pts) {
    let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
    for (const p of pts) {
      if (p[0] < x0) x0 = p[0];
      if (p[0] > x1) x1 = p[0];
      if (p[1] < y0) y0 = p[1];
      if (p[1] > y1) y1 = p[1];
    }
    return { x0, y0, x1, y1, w: x1 - x0, h: y1 - y0 };
  }

  function centroid(pts) {
    let x = 0, y = 0;
    for (const p of pts) { x += p[0]; y += p[1]; }
    return [x / pts.length, y / pts.length];
  }

  // Resample a closed polyline to n points evenly spaced by arc length,
  // keeping the original first point as sample 0 (shapes stay in phase).
  function resampleClosed(pts, n) {
    const m = pts.length;
    if (m < 2) return pts.slice();
    const seg = [];
    let total = 0;
    for (let i = 0; i < m; i++) {
      const a = pts[i];
      const b = pts[(i + 1) % m];
      const d = Math.hypot(b[0] - a[0], b[1] - a[1]);
      seg.push(d);
      total += d;
    }
    if (total < 1e-9) return pts.slice();
    const out = [];
    let idx = 0;
    let acc = 0;
    for (let k = 0; k < n; k++) {
      const target = (k / n) * total;
      while (idx < m - 1 && acc + seg[idx] < target) {
        acc += seg[idx];
        idx++;
      }
      const a = pts[idx];
      const b = pts[(idx + 1) % m];
      const local = seg[idx] > 1e-9 ? (target - acc) / seg[idx] : 0;
      out.push([lerp(a[0], b[0], local), lerp(a[1], b[1], local)]);
    }
    return out;
  }

  // Normalize a polygon into roughly [-1,1] on its longest axis, centered.
  function normalizePoly(pts) {
    const b = polyBBox(pts);
    const cx = (b.x0 + b.x1) / 2;
    const cy = (b.y0 + b.y1) / 2;
    const half = Math.max(b.w, b.h) / 2 || 1;
    return pts.map((p) => [(p[0] - cx) / half, (p[1] - cy) / half]);
  }

  // Rotate a closed polygon's point order so index 0 sits closest to straight
  // up from the centroid — gives every shape the same morph anchor.
  function anchorTop(pts) {
    const c = centroid(pts);
    let best = 0;
    let bestD = Infinity;
    for (let i = 0; i < pts.length; i++) {
      const a = Math.atan2(pts[i][1] - c[1], pts[i][0] - c[0]);
      let d = Math.abs(a + Math.PI / 2);
      if (d > Math.PI) d = TAU - d;
      if (d < bestD) { bestD = d; best = i; }
    }
    return pts.slice(best).concat(pts.slice(0, best));
  }

  function lerpPoly(a, b, k) {
    const n = Math.min(a.length, b.length);
    const out = new Array(n);
    for (let i = 0; i < n; i++) {
      out[i] = [lerp(a[i][0], b[i][0], k), lerp(a[i][1], b[i][1], k)];
    }
    return out;
  }

  // nearest point on a set of polylines (for gaze clamping)
  function smoothLine(pts, tension = 1) {
    return smoothPath(pts, tension);
  }

  function mixHex(a, b, t) {
    const pa = a.replace("#", "");
    const pb = b.replace("#", "");
    const n = (h, i) => parseInt(h.slice(i, i + 2), 16);
    const ch = (i) => Math.round(n(pa, i) + (n(pb, i) - n(pa, i)) * t);
    return "#" + [0, 2, 4].map((i) => ch(i).toString(16).padStart(2, "0")).join("");
  }

  // relative luminance 0..1 (simple average — used for palette heuristics)
  function luma(hex) {
    const h = String(hex).replace("#", "");
    const r = parseInt(h.slice(0, 2), 16);
    const gg = parseInt(h.slice(2, 4), 16);
    const b = parseInt(h.slice(4, 6), 16);
    return (0.2126 * r + 0.7152 * gg + 0.0722 * b) / 255;
  }

  const srgb = (c) => {
    const v = c / 255;
    return v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
  };

  // WCAG relative luminance for contrast checks
  function relLuma(hex) {
    const h = String(hex).replace("#", "");
    const r = srgb(parseInt(h.slice(0, 2), 16));
    const gg = srgb(parseInt(h.slice(2, 4), 16));
    const b = srgb(parseInt(h.slice(4, 6), 16));
    return 0.2126 * r + 0.7152 * gg + 0.0722 * b;
  }

  function contrast(a, b) {
    const la = relLuma(a), lb = relLuma(b);
    const hi = Math.max(la, lb), lo = Math.min(la, lb);
    return (hi + 0.05) / (lo + 0.05);
  }

  g.BURGER_MATH = {
    TAU, clamp, lerp, rand, sign, smoothstep, easeOutCubic, easeInOutCubic,
    spring, stepSpring, smoothSegments, smoothPath, closedSegments, polyPath,
    polyBBox, centroid, resampleClosed, normalizePoly, anchorTop, lerpPoly,
    smoothLine, mixHex, luma, relLuma, contrast,
  };
})(window);

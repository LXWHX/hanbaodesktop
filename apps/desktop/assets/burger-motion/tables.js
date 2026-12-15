/* L2 — data: palettes, geometry, the 39-state table, eye/mouth/emote libs. */
(function (g) {
  const M = g.BURGER_MATH;
  const { clamp, TAU, normalizePoly, resampleClosed, anchorTop } = M;

  /* ------------------------------------------------------------------ GEO */

  // Everything lives in the same 1024 square as the source artwork.
  const GEO = {
    cx: 512,
    bunTop: 258,
    bunBottom: 650,
    bunHalf: 332,
    lettuceTop: 548,
    lettucePivot: 710,
    groundY: 866,
    eyeY: 484,
    eyeDX: 104,
    eyeR: 33,
    mouthY: 536,
    blushX: 152,
    blushY: 546,
    // pseudo-3D face rig: row slices come from the bun ellipse (rowHalf below);
    // faceDepth is the dome bulge used for the pitch parallax term. faceRX /
    // faceRY are kept only for the diff archive — the orbit rig does not use them.
    faceRX: 344,
    faceRY: 214,
    faceDepth: 46,
    // overlay anchor (semantic props float just off the head)
    emoteX: 770,
    emoteY: 300,
  };

  // Old body-rig row slices (old character.js:169-171): the bun's horizontal
  // half-width at a given y. The face orbit and the Grok eye ring both sample
  // this ellipse, so keep the numbers in one place.
  const FACE_CY = 455;
  const FACE_RY = 197;
  const rowHalf = (y) => GEO.bunHalf * Math.sqrt(Math.max(0, 1 - ((y - FACE_CY) / FACE_RY) ** 2));

  // Lettuce collar: a regular scalloped wave draped on a drooping baseline.
  const LETTUCE_GEN = {
    x0: 172, x1: 852,
    tipY: 620,
    sag: 130, sagPow: 0.85,
    lobes: 4,
    depth: 68,
    samples: 37,
  };

  const lettuceSag = (x) => {
    const u = clamp((x - LETTUCE_GEN.x0) / (LETTUCE_GEN.x1 - LETTUCE_GEN.x0), 0, 1);
    return LETTUCE_GEN.tipY + LETTUCE_GEN.sag * Math.pow(Math.sin(Math.PI * u), LETTUCE_GEN.sagPow);
  };

  let lettuceCache = null;
  function lettuceBasePoints() {
    if (lettuceCache) return lettuceCache;
    const { x0, x1, samples, tipY } = LETTUCE_GEN;
    const xs = [];
    const TOP = [];
    for (let i = 0; i < samples; i++) {
      const u = i / (samples - 1);
      const x = x0 + u * (x1 - x0);
      xs.push(x);
      TOP.push([x, tipY - 54 * Math.pow(Math.sin(Math.PI * u), 0.45)]);
    }
    lettuceCache = { xs, TOP };
    return lettuceCache;
  }

  /* ------------------------------------------------------------- PALETTES */

  // Palette keys mirror the eight centered variants. `scheme` is reserved for
  // a future light/dark pair — no palette uses it yet.
  const PALETTES = {
    teal: {
      label: "青绿 / teal",
      bg: ["#32667B", "#234C60"],
      bun: ["#FFFBEF", "#F4DFBD"],
      bunShade: "#E4C69B",
      lettuce: ["#C1E099", "#8CBA67"],
      lettuceShade: "#76A155",
      ink: "#2B5970",
      blush: "#EFA98E",
      hl: 0.34,
      dark: false,
    },
    dusk: {
      label: "暮紫 / dusk plum",
      bg: ["#513D47", "#3B2B34"],
      bun: ["#FCF2DF", "#F2DDC3"],
      bunShade: "#DEC5A8",
      lettuce: ["#EE9578", "#D3735B"],
      lettuceShade: "#B45B48",
      ink: "#C76048",
      blush: "#E79E8B",
      hl: 0.38,
      dark: false,
    },
    slate: {
      label: "石板 / slate mustard",
      bg: ["#F6E9D1", "#E8D7B8"],
      bun: ["#3C4D58", "#26343D"],
      bunShade: "#19252C",
      lettuce: ["#F0C068", "#DCA347"],
      lettuceShade: "#BD8932",
      ink: "#F7E9CB",
      blush: "#C58B5E",
      hl: 0.18,
      dark: true,
    },
    blue: {
      label: "蓝玫瑰 / blue rose",
      bg: ["#D4AAA2", "#BF8B84"],
      bun: ["#EFF7FF", "#CEE1F8"],
      bunShade: "#B7D0EC",
      lettuce: ["#44649D", "#2E4A7F"],
      lettuceShade: "#263F6D",
      ink: "#35538C",
      blush: "#DEA29A",
      hl: 0.3,
      dark: false,
    },
    butter: {
      label: "黄油 / butter olive",
      bg: ["#576974", "#41525D"],
      bun: ["#FCEAB5", "#F4DB92"],
      bunShade: "#E2C77B",
      lettuce: ["#909654", "#6E773F"],
      lettuceShade: "#5C6535",
      ink: "#6B753C",
      blush: "#D8A97A",
      hl: 0.3,
      dark: false,
    },
    lilac: {
      label: "丁香 / lilac grape",
      bg: ["#C5D6C5", "#AEC5AE"],
      bun: ["#F3EAFC", "#DFD2F3"],
      bunShade: "#CABAE5",
      lettuce: ["#9472B5", "#74549A"],
      lettuceShade: "#5E4381",
      ink: "#6F5498",
      blush: "#D9A9C6",
      hl: 0.4,
      dark: false,
    },
    black: {
      label: "黑麦 / black bread",
      bg: ["#FFFFFF", "#F0EDE6"],
      bun: ["#362E27", "#221C17"],
      bunShade: "#15110E",
      lettuce: ["#CD965D", "#AD7844"],
      lettuceShade: "#8D6035",
      ink: "#EAC79C",
      blush: "#B77E4F",
      hl: 0.15,
      dark: true,
    },
    pink: {
      label: "粉红 / pink pistachio",
      bg: ["#A3B99B", "#8AA484"],
      bun: ["#FBC8CF", "#F0ACB6"],
      bunShade: "#DD96A2",
      lettuce: ["#C95A71", "#A83F56"],
      lettuceShade: "#8E3246",
      ink: "#A43951",
      blush: "#E88FA0",
      hl: 0.38,
      dark: false,
    },
  };

  /* ----------------------------------------------------------------- EYES */

  const EYE_POINTS = 48;

  const circle = (r, n = 64) => {
    const out = [];
    for (let i = 0; i < n; i++) {
      const a = -Math.PI / 2 + (i / n) * TAU;
      out.push([Math.cos(a) * r, Math.sin(a) * r]);
    }
    return out;
  };

  const ellipse = (rx, ry, n = 64) => {
    const out = [];
    for (let i = 0; i < n; i++) {
      const a = -Math.PI / 2 + (i / n) * TAU;
      out.push([Math.cos(a) * rx, Math.sin(a) * ry]);
    }
    return out;
  };

  const star = (outer, inner, tips, n = 96) => {
    const out = [];
    for (let i = 0; i < n; i++) {
      const a = -Math.PI / 2 + (i / n) * TAU;
      const k = (i / n) * tips * 2;
      const r = Math.round(k) % 2 === 0 ? outer : inner;
      // ease between tips so the spikes stay crisp but not stepped
      out.push([Math.cos(a) * r, Math.sin(a) * r]);
    }
    return out;
  };

  // quadratic sample helper
  const quadPts = (p0, c, p1, n) => {
    const out = [];
    for (let i = 0; i <= n; i++) {
      const u = i / n;
      const a = (1 - u) * (1 - u);
      const b = 2 * (1 - u) * u;
      const d = u * u;
      out.push([a * p0[0] + b * c[0] + d * p1[0], a * p0[1] + b * c[1] + d * p1[1]]);
    }
    return out;
  };

  const heartRaw = () => {
    const out = [];
    for (let i = 0; i < 90; i++) {
      const t = (i / 90) * TAU;
      const x = 16 * Math.pow(Math.sin(t), 3);
      const y = 13 * Math.cos(t) - 5 * Math.cos(2 * t) - 2 * Math.cos(3 * t) - Math.cos(4 * t);
      out.push([x, y]);
    }
    return out;
  };

  const crescentRaw = () => {
    const top = quadPts([-1.18, 0.18], [0, -1.25], [1.18, 0.18], 26);
    const bottom = quadPts([1.18, 0.18], [0, -0.32], [-1.18, 0.18], 26).slice(1, -1);
    return top.concat(bottom.reverse());
  };

  // build half explicitly so the flat lid is exact
  const halfShape = () => {
    const out = [];
    const cut = -0.12;
    for (let i = 0; i <= 40; i++) {
      const a = (i / 40) * Math.PI;
      const y = Math.sin(a);
      if (y >= cut) out.push([Math.cos(a), Math.max(y, cut)]);
    }
    return out;
  };

  const finish = (raw) => {
    const n = normalizePoly(resampleClosed(raw, EYE_POINTS));
    return anchorTop(n);
  };

  // Filled, deformable eye types. `scale` is applied on top of GEO.eyeR.
  const EYES = {
    dot: { id: "dot", label: "圆点", fill: true, scale: 1, poly: finish(circle(1)) },
    wide: { id: "wide", label: "大圆眼", fill: true, scale: 1.2, poly: finish(circle(1)) },
    tall: { id: "tall", label: "竖椭圆", fill: true, scale: 1.05, poly: finish(ellipse(0.72, 1.24)) },
    moon: { id: "moon", label: "弯月", fill: true, scale: 1, poly: finish(crescentRaw()) },
    half: { id: "half", label: "半闭", fill: true, scale: 1, poly: finish(halfShape()) },
    squint: { id: "squint", label: "眯眼", fill: true, scale: 1, poly: finish(ellipse(1.2, 0.46)) },
    star: { id: "star", label: "星星", fill: true, scale: 1, poly: finish(star(1.22, 0.5, 5)) },
    heart: { id: "heart", label: "爱心", fill: true, scale: 0.94, poly: finish(heartRaw()) },
    sparkle: { id: "sparkle", label: "闪光", fill: true, scale: 1.05, poly: finish(star(1.32, 0.26, 4)) },

    // stroked decals — fade in opposite the fill layer
    arc: {
      id: "arc", label: "笑弧", fill: false, scale: 1,
      paths: [{ d: "M-0.86 0.34Q0 -0.86 0.86 0.34", w: 0.26 }],
    },
    cross: {
      id: "cross", label: ">_<", fill: false, scale: 1.05,
      paths: [
        { d: "M-0.72 -0.6L-0.16 0L-0.72 0.6", w: 0.24 },
        { d: "M0.72 -0.6L0.16 0L0.72 0.6", w: 0.24 },
      ],
    },
    spiral: {
      id: "spiral", label: "晕眩", fill: false, scale: 1,
      paths: [{ d: "M0 0C0.42 -0.12 0.5 0.5 0.02 0.6C-0.62 0.72 -0.86 -0.2 -0.34 -0.62C0.3 -1 -1.1 -0.9 -1.1 0.18", w: 0.19 }],
    },
    tear: {
      id: "tear", label: "泪眼", fill: false, scale: 1.05,
      paths: [
        { d: "M-0.72 -0.24Q0 -0.92 0.72 -0.24", w: 0.22 },
        { d: "M0 0.16C0.52 0.72 0.54 1.24 0 1.36C-0.54 1.24 -0.52 0.72 0 0.16Z", w: 0.18, fill: true },
      ],
    },
    line: {
      id: "line", label: "闭眼线", fill: false, scale: 1,
      paths: [{ d: "M-0.82 0.06Q0 -0.16 0.82 0.06", w: 0.25 }],
    },
  };

  const EYE_ORDER = [
    "dot", "wide", "tall", "moon", "half", "squint", "star", "heart", "sparkle",
    "arc", "cross", "spiral", "tear", "line",
  ];

  /* ---------------------------------------------------------------- MOUTHS */

  // kind: stroke (lines), fill (open mouths), chew (cycle).
  const MOUTHS = {
    line: { label: "一字", kind: "stroke", w: 0.9, curve: 0.22, weight: 1 },
    flat: { label: "平嘴", kind: "stroke", w: 1.05, curve: 0, weight: 0.92 },
    smile: { label: "微笑", kind: "stroke", w: 1.05, curve: 0.6, weight: 1 },
    grin: { label: "咧嘴", kind: "fill", w: 1.1, h: 1.25, round: 0.7 },
    open: { label: "张嘴", kind: "fill", w: 0.88, h: 1.7, round: 0.5 },
    yawn: { label: "哈欠", kind: "fill", w: 0.9, h: 1.9, round: 0.5 },
    wavy: { label: "波浪", kind: "wavy", w: 1.1, amp: 0.42, weight: 1 },
    frown: { label: "撇嘴", kind: "stroke", w: 0.95, curve: -0.62, weight: 1 },
    smirk: { label: "坏笑", kind: "stroke", w: 0.95, curve: 0.5, skew: 0.55, weight: 1 },
    chew: { label: "咀嚼", kind: "chew", w: 0.62, h: 0.9 },
  };
  const MOUTH_ORDER = ["line", "flat", "smile", "grin", "open", "yawn", "wavy", "frown", "smirk", "chew"];

  /* ---------------------------------------------------------------- EMOTES */

  const EMOTES = {
    sweat: { label: "汗" },
    vein: { label: "青筋" },
    tear: { label: "泪" },
    question: { label: "问号" },
    exclamation: { label: "感叹号" },
    heart: { label: "爱心" },
    note: { label: "音符" },
    sparkle: { label: "闪光" },
    dizzy: { label: "眩晕" },
  };
  const EMOTE_ORDER = ["sweat", "vein", "tear", "question", "exclamation", "heart", "note", "sparkle", "dizzy"];

  /* --------------------------------------------------------------- OVERLAY */

  const OVERLAY_MAP = {
    sleeping: "zzz",
    listening: "wave",
    dictating: "wave",
    thinking: "dots",
    orbit: "orbit",
    radar: "radar",
    progress: "progress",
    spawning: "gather",
    humming: "notes",
    loading: "whirl",
    writing: "pencil",
    sending: "send",
    receiving: "receive",
    uploading: "dock",
    notifying: "bubble",
    alerting: "bang",
    bouncing: "ball",
    "powering-down": "standby",
  };

  const OVERLAY_ORDER = [
    "zzz", "wave", "dots", "orbit", "radar", "progress", "gather", "notes",
    "whirl", "pencil", "send", "receive", "dock", "bubble", "bang", "standby",
    "ball",
  ];

  // Which body tier each prop is built for. Single source of truth shared by
  // the gallery, overlay gating and character's morph hand-off:
  // `replica` = 1:1 lifecycle disc, `orb` = round agent body, `full` = whole burger.
  const OVERLAY_TIER = {};
  for (const k of OVERLAY_ORDER) OVERLAY_TIER[k] = "full";
  Object.assign(OVERLAY_TIER, {
    gather: "replica", whirl: "replica", pencil: "replica", send: "replica", receive: "replica",
    dock: "replica", bang: "replica", standby: "replica", ball: "replica",
    orbit: "orb", radar: "orb", progress: "orb",
  });

  /* ---------------------------------------------------------------- STATES */

  const DEFAULTS = {
    group: "reactions",
    priority: 30,
    transient: null,
    pose: { preset: "breathe" },
    eyes: { list: ["dot"], hold: [2200, 4400], blink: [2600, 5600], wink: true },
    mouth: "line",
    // optional mouth gag: { kind: "pucker" | "yawn", every: [min,max] ms,
    // dur: ms, first?: [min,max] ms }. Runs on the burger decor layer
    // (src/character.js) and restores the state's table mouth afterwards.
    mouthFx: null,
    blush: 0,
    form: "full",
    // morph clock duration in seconds; pip states shorten it so the FX gets airtime
    formDur: 1.05,
    emotes: [],
    overlay: null,
    wants: [],
    enter: { blink: true, hop: 0 },
    exit: null,
    label: "",
    hint: "",
  };

  const isObj = (v) => v && typeof v === "object" && !Array.isArray(v);
  function merge(base, over) {
    const out = Array.isArray(base) ? base.slice() : { ...base };
    for (const k of Object.keys(over || {})) {
      const v = over[k];
      const b = out[k];
      if (isObj(v) && isObj(b)) out[k] = merge(b, v);
      else if (v !== undefined) out[k] = v;
    }
    return out;
  }

  const RAW_STATES = {
    /* -------- lifecycle -------- */
    sleeping: {
      group: "lifecycle", label: "睡着", hint: "睡得正香，别吵", priority: 0,
      pose: { preset: "sleep", sink: 1, breath: 1 },
      eyes: { list: ["line", "half"], hold: [6000, 10000], blink: null, wink: false },
      mouth: "line", blush: 0.05,
      overlay: "zzz",
      wants: [],
    },
    waking: {
      group: "lifecycle", label: "醒来", hint: "伸个懒腰，睁开眼", priority: 20,
      transient: 1600, next: "idle",
      pose: { preset: "sleep", sink: 0.8, breath: 0.5, wake: 1 },
      eyes: { list: ["line", "half", "wide"], hold: [400, 600], blink: null, wink: false },
      mouth: "smile", blush: 0.3,
      enter: { blink: false, hop: 0 },
    },
    idle: {
      group: "lifecycle", label: "发呆", hint: "每分钟都在轻轻呼吸", priority: 10,
      pose: { preset: "breathe", amp: 1, speed: 1, yaw: 1 },
      eyes: { list: ["dot", "tall"], hold: [3600, 7000], blink: [3200, 7600], wink: true },
      mouth: "line", blush: 0.08,
      wants: [
        { every: [9000, 17000], chance: 1, do: "hop", power: 0.3 },
        { every: [16000, 30000], chance: 0.5, do: "wiggle" },
      ],
    },
    listening: {
      group: "lifecycle", label: "倾听", hint: "歪着头在听你说话", priority: 60,
      pose: { preset: "peer", tilt: 1, lean: 1, nod: [1800, 3000], dur: 420 },
      eyes: { list: ["wide", "half", "dot"], hold: [2600, 4800], blink: [2600, 5200] },
      mouth: "smile", blush: 0.18,
      overlay: "wave",
    },
    thinking: {
      group: "lifecycle", label: "思考", hint: "望着斜上方，正在想", priority: 40,
      pose: { preset: "think", yaw: 0.17, pitch: 0.16, scan: 1 },
      eyes: { list: ["tall", "wide", "half"], hold: [2000, 3400], blink: [3000, 6000] },
      mouth: "line", blush: 0.1,
      overlay: "dots",
      // the dots prop rides Grok's *small disc* body: shrink into the replica
      // circle instead of squeezing the whole burger down behind the prop.
      // morph + `wre` shrink share the tail of the morph, so a longer clock
      // (replica asks for 0.7) keeps the enter from feeling cramped.
      form: "replica", formDur: 1.05,
    },
    searching: {
      group: "lifecycle", label: "搜索", hint: "眼睛到处扫", priority: 50,
      pose: { preset: "scan", freq: 1.5, follow: 0.5 },
      eyes: { list: ["wide", "dot", "tall", "squint"], hold: [900, 1600], blink: [1600, 3800] },
      mouth: "line",
    },
    working: {
      group: "lifecycle", label: "工作", hint: "埋头干活", priority: 50,
      pose: { preset: "work", nod: 1, lean: 1, pace: 1 },
      eyes: { list: ["tall", "half", "dot"], hold: [1800, 3200], blink: [2800, 5600], wink: false },
      mouth: "line",
      wants: [{ every: [6000, 12000], chance: 0.5, do: "nod" }],
    },

    /* -------- reactions -------- */
    excited: {
      group: "reactions", label: "兴奋", hint: "停不下来", priority: 35,
      pose: { preset: "bounce", speed: 2.2, lift: 10, sway: 7, squash: 0.03 },
      eyes: { list: ["star", "heart", "wide"], hold: [1100, 2000], blink: [2000, 4000], wink: false },
      mouth: "grin", blush: 0.5,
      emotes: [{ kind: "sparkle", every: [1200, 2600] }],
      wants: [{ every: [2800, 5000], chance: 1, do: "spin" }],
    },
    surprised: {
      group: "reactions", label: "惊讶", hint: "弹起来，眼睛瞪圆", priority: 70,
      transient: 1900, next: "idle",
      pose: { preset: "flinch", height: 22, decay: 2.2, shake: 9 },
      eyes: { list: ["wide", "tall"], hold: [1600, 2400], blink: null },
      mouth: "open", blush: 0.2,
      emotes: [{ kind: "exclamation", at: 260 }],
      enter: { blink: true, hop: 0.5 },
    },
    suspicious: {
      group: "reactions", label: "怀疑", hint: "斜眼打量", priority: 35,
      pose: { preset: "leanSide", tilt: -1, gaze: 0.9, back: 0.2 },
      eyes: { list: ["half", "squint"], hold: [2600, 4400], blink: [4200, 8000] },
      mouth: "smirk", blush: 0,
    },
    angry: {
      group: "reactions", label: "生气", hint: "气到发抖", priority: 70,
      pose: { preset: "shake", amp: 1, freq: 11, decay: 0 },
      eyes: { list: ["cross", "squint"], hold: [1800, 3000], blink: null },
      mouth: "frown", blush: 0,
      emotes: [{ kind: "vein", at: 200, hold: 3000 }],
      wants: [{ every: [2400, 4600], chance: 0.5, do: "wiggle" }],
    },
    drowsy: {
      group: "reactions", label: "犯困", hint: "眼皮越来越重", priority: 25,
      pose: { preset: "slump", sink: 10, breath: 0.6, lid: 0.22 },
      eyes: { list: ["half", "line", "squint"], hold: [3800, 7200], blink: null },
      mouth: "line", blush: 0.05,
      overlay: null,
      // 偶尔张大嘴打个哈欠，再回到一字嘴
      mouthFx: { kind: "yawn", every: [4600, 8400], dur: 1600, first: [2400, 4200] },
      emotes: [{ kind: "sweat", every: [5000, 9000] }],
    },
    happy: {
      group: "reactions", label: "开心", hint: "弯眼，脸颊会红", priority: 30,
      pose: { preset: "bounce", speed: 2.35, lift: 12, sway: 5.5, squash: 0.028 },
      eyes: { list: ["arc", "moon", "star"], hold: [2600, 4400], blink: [2600, 4800], wink: true },
      mouth: "smile", blush: 0.6,
      emotes: [{ kind: "heart", every: [3400, 7000] }],
      wants: [{ every: [7000, 14000], chance: 1, do: "spin" }],
    },
    curious: {
      group: "reactions", label: "好奇", hint: "歪着头，盯着一个方向看", priority: 30,
      pose: { preset: "peer", tilt: 1.2, lean: 0.7, nod: [2000, 3800], dur: 360 },
      eyes: { list: ["wide", "tall", "dot"], hold: [1800, 3200], blink: [2600, 5600] },
      mouth: "smile", blush: 0.12,
      emotes: [{ kind: "question", every: [2600, 5200] }],
    },
    confused: {
      group: "reactions", label: "困惑", hint: "脑袋转不过弯", priority: 35,
      pose: { preset: "wobble", amp: 1, speed: 0.8 },
      eyes: { list: ["tall", "squint"], hold: [2200, 3800], blink: [3600, 7000] },
      mouth: "wavy", blush: 0,
      emotes: [{ kind: "question", at: 320 }],
    },
    bored: {
      group: "reactions", label: "无聊", hint: "好没意思", priority: 25,
      pose: { preset: "slump", sink: 8, breath: 1.4, lid: 0.55 },
      eyes: { list: ["half", "line"], hold: [3600, 6200], blink: [5000, 9000], wink: false },
      mouth: "flat", blush: 0,
      // 平嘴保持一会儿，忽然抿嘴一样拉长，再慢慢恢复
      mouthFx: { kind: "pucker", every: [4200, 7800], dur: 1300, first: [1900, 3400] },
      wants: [{ every: [7000, 13000], chance: 0.4, do: "hop", power: 0.2 }],
    },
    proud: {
      group: "reactions", label: "得意", hint: "挺起胸膛", priority: 30,
      pose: { preset: "chestUp", lift: 1, sway: 1 },
      eyes: { list: ["moon", "star"], hold: [3200, 5600], blink: [3800, 7200], wink: true },
      mouth: "smirk", blush: 0.25,
      emotes: [{ kind: "sparkle", at: 400 }],
    },
    shy: {
      group: "reactions", label: "害羞", hint: "脸红了，往一边躲", priority: 30,
      pose: { preset: "leanSide", tilt: 1, gaze: -0.8, back: 0.6 },
      eyes: { list: ["dot", "heart", "half"], hold: [2800, 5000], blink: [3000, 6000], wink: true },
      mouth: "smile", blush: 1,
    },
    sad: {
      group: "reactions", label: "难过", hint: "低落，快哭了", priority: 30,
      pose: { preset: "slump", sink: 14, breath: 0.8, lid: 0.75 },
      eyes: { list: ["tear", "half"], hold: [3600, 6200], blink: [4600, 8200], wink: false },
      mouth: "frown", blush: 0.1,
    },
    laughing: {
      group: "reactions", label: "大笑", hint: "笑到打滚", priority: 35,
      pose: { preset: "bounce", speed: 3.1, lift: 16, sway: 9, squash: 0.045 },
      eyes: { list: ["arc", "moon"], hold: [1200, 2000], blink: null },
      mouth: "open", blush: 0.5,
      emotes: [{ kind: "sparkle", every: [1000, 2200] }],
      wants: [{ every: [1800, 3200], chance: 0.4, do: "hop", power: 0.5 }],
    },
    scared: {
      group: "reactions", label: "害怕", hint: "瑟瑟发抖", priority: 70,
      pose: { preset: "flinch", height: 12, decay: 3.2, shake: 14 },
      eyes: { list: ["wide", "tall"], hold: [900, 1600], blink: [1400, 3000] },
      mouth: "wavy", blush: 0,
      emotes: [{ kind: "sweat", every: [1400, 2800], hold: 2200 }],
      wants: [{ every: [1200, 2400], chance: 0.5, do: "wiggle" }],
    },
    playful: {
      group: "reactions", label: "调皮", hint: "想逗你玩", priority: 30,
      pose: { preset: "sway", speed: 1.6, amp: 1, tilt: 1 },
      eyes: { list: ["moon", "sparkle", "arc"], hold: [1500, 2800], blink: [2400, 4600], wink: true },
      mouth: "smirk", blush: 0.3,
      wants: [{ every: [3600, 6600], chance: 1, do: "spin" }],
    },
    celebrate: {
      group: "reactions", label: "庆祝", hint: "转一圈，撒一点面包屑", priority: 40,
      transient: 6200, next: "idle",
      pose: { preset: "bounce", speed: 2.1, lift: 20, sway: 11, squash: 0.034, wild: true },
      eyes: { list: ["star", "heart", "arc"], hold: [1400, 2600], blink: [2200, 4200], wink: false },
      mouth: "grin", blush: 0.66,
      emotes: [{ kind: "sparkle", every: [1400, 2600] }],
      enter: { blink: true, hop: 0, wild: true },
    },
    dizzy: {
      group: "reactions", label: "头晕", hint: "晃晕了，摇摇头缓一缓", priority: 40,
      transient: 2200, next: "idle",
      pose: { preset: "wobble", amp: 1.25, speed: 5.2 },
      eyes: { list: ["line"], hold: [1800, 2600], blink: null, wink: false },
      mouth: "wavy", blush: 0.15,
      emotes: [{ kind: "dizzy", at: 120, hold: 1700 }],
      enter: { blink: false, hop: 0 },
    },

    /* -------- agent morphs -------- */
    // agent 三态复用 thinking 的 morph：`replica` 会把俯视盘的脸和波浪顶环一起
    // 收掉，落成干净的 232 整圆再按 `wre` 缩小；旧 `orb` 保留的是 14 瓣波浪顶环，
    // 缩小后像一圈生菜领子，和小圆盘道具不匹配。
    orbit: {
      group: "agent", label: "环绕", hint: "绕着一颗看不见的星球", priority: 45,
      form: "replica", formDur: 1.05,
      pose: { preset: "breathe", amp: 0.5, speed: 0.9, yaw: 0.35 },
      eyes: { list: ["dot", "tall"], hold: [3800, 7000], blink: [3400, 7000] },
      mouth: "line", blush: 0.1,
      overlay: "orbit",
    },
    radar: {
      group: "agent", label: "扫描", hint: "一圈一圈地扫", priority: 45,
      form: "replica", formDur: 1.05,
      pose: { preset: "breathe", amp: 0.4, speed: 0.8, yaw: 0.3 },
      eyes: { list: ["dot", "half"], hold: [3600, 6400], blink: null },
      mouth: "line",
      overlay: "radar",
    },
    progress: {
      group: "agent", label: "进度", hint: "正在处理", priority: 45,
      form: "replica", formDur: 1.05,
      pose: { preset: "breathe", amp: 0.4, speed: 0.9, yaw: 0.3 },
      eyes: { list: ["dot", "tall"], hold: [4000, 7400], blink: [3400, 6800] },
      mouth: "line",
      overlay: "progress",
    },

    /* -------- product lifecycle -------- */
    spawning: {
      group: "product", label: "启动", hint: "从一颗种子长出来", priority: 55,
      transient: 1800, next: "idle",
      form: "replica", formDur: 0.7,
      pose: { preset: "still" },
      eyes: { list: ["wide", "dot"], hold: [1000, 1400], blink: null, wink: false },
      mouth: "smile", blush: 0.2,
      overlay: "gather",
      enter: { blink: false, hop: 0 },
    },
    humming: {
      group: "product", label: "哼歌", hint: "心情不错地哼两句", priority: 20,
      pose: { preset: "sway", speed: 1.2, amp: 0.7, tilt: 0.6 },
      eyes: { list: ["dot", "arc"], hold: [3400, 6200], blink: [3600, 7200] },
      mouth: "chew", blush: 0.3,
      overlay: "notes",
    },
    loading: {
      group: "product", label: "加载", hint: "转啊转", priority: 55,
      form: "replica", formDur: 0.7,
      pose: { preset: "still" },
      eyes: { list: ["dot", "tall"], hold: [4000, 7600], blink: null },
      mouth: "line",
      overlay: "whirl",
    },
    dictating: {
      group: "product", label: "语音输入", hint: "在听，也在记", priority: 60,
      // 与 thinking 同一套 morph：进/出都收成干净的整圆小盘，wave 道具
      // 才不会被波浪生菜领子包住。
      form: "replica", formDur: 1.05,
      pose: { preset: "peer", tilt: 0.6, lean: 1, nod: [800, 1500], dur: 300 },
      eyes: { list: ["wide", "half"], hold: [2400, 4200], blink: [2600, 5000] },
      mouth: "open", blush: 0.2,
      overlay: "wave",
    },
    writing: {
      group: "product", label: "写作", hint: "笔尖停不下来", priority: 55,
      form: "replica", formDur: 0.7,
      pose: { preset: "still" },
      eyes: { list: ["tall", "half"], hold: [2400, 4200], blink: null, wink: false },
      mouth: "line",
      overlay: "pencil",
    },
    sending: {
      group: "product", label: "发送", hint: "把消息推出去", priority: 55,
      transient: 1500, next: "idle",
      form: "replica", formDur: 0.7,
      pose: { preset: "still" },
      eyes: { list: ["wide", "moon"], hold: [1200, 2200], blink: null },
      mouth: "smile", blush: 0.2,
      overlay: "send",
      enter: { blink: true, hop: 0 },
    },
    receiving: {
      group: "product", label: "接收", hint: "有条消息进来了", priority: 55,
      transient: 1700, next: "idle",
      form: "replica", formDur: 0.7,
      pose: { preset: "still" },
      eyes: { list: ["wide", "star"], hold: [1200, 2000], blink: null },
      mouth: "grin", blush: 0.35,
      overlay: "receive",
      enter: { blink: true, hop: 0 },
    },
    uploading: {
      group: "product", label: "上传", hint: "往上托一点", priority: 55,
      form: "replica", formDur: 0.7,
      pose: { preset: "still" },
      eyes: { list: ["tall", "half"], hold: [2600, 4600], blink: null },
      mouth: "line",
      overlay: "dock",
    },
    notifying: {
      group: "product", label: "通知", hint: "有件事要告诉你", priority: 80,
      transient: 2600, next: "idle",
      pose: { preset: "pop", lift: 1, shake: 1 },
      eyes: { list: ["wide", "tall"], hold: [1600, 2600], blink: null },
      mouth: "smile", blush: 0.25,
      overlay: "bubble",
      enter: { blink: true, hop: 0.28 },
    },
    alerting: {
      group: "product", label: "警告", hint: "出问题了", priority: 100,
      transient: null,
      form: "replica", formDur: 0.7,
      pose: { preset: "still" },
      eyes: { list: ["wide", "cross"], hold: [900, 1600], blink: null },
      mouth: "frown", blush: 0,
      // pip 的 abstract=1 会把 face（含 emote 层）全部隐掉，青筋永远看不到；
      // 语义改由 bang 道具承担。若以后要保留，需先把 emote 层移出 face。
      overlay: "bang",
      enter: { blink: true, hop: 0.2 },
    },
    dragging: {
      group: "product", label: "被拖动", hint: "被抓着晃来晃去", priority: 90,
      transient: null,
      pose: { preset: "drag" },
      eyes: { list: ["wide", "tall"], hold: [1600, 3000], blink: null },
      mouth: "open", blush: 0.1,
    },
    bouncing: {
      group: "product", label: "弹跳", hint: "掉下来，再弹一下", priority: 60,
      transient: 1200, next: "idle",
      form: "replica", formDur: 0.7,
      pose: { preset: "still" },
      eyes: { list: ["moon", "sparkle"], hold: [900, 1400], blink: null },
      mouth: "open", blush: 0.25,
      overlay: "ball",
      enter: { blink: true, hop: 0 },
    },
    "powering-down": {
      group: "product", label: "关机", hint: "收工，晚安", priority: 85,
      transient: 1800, next: "sleeping",
      form: "replica", formDur: 0.7,
      pose: { preset: "still" },
      eyes: { list: ["line", "half"], hold: [900, 1200], blink: null, wink: false },
      mouth: "line", blush: 0,
      overlay: "standby",
      enter: { blink: false, hop: 0 },
    },
  };

  const STATES = {};
  for (const id of Object.keys(RAW_STATES)) {
    STATES[id] = merge(DEFAULTS, RAW_STATES[id]);
    STATES[id].id = id;
    if (!STATES[id].label) STATES[id].label = id;
  }

  const ALIASES = {
    sleepy: "drowsy",
    work: "working",
    search: "searching",
    notify: "notifying",
    alert: "alerting",
    shutdown: "powering-down",
    powerdown: "powering-down",
    powersave: "powering-down",
    wake: "waking",
  };

  const resolveState = (name) => {
    if (!name) return null;
    if (STATES[name]) return name;
    const a = ALIASES[name];
    return a && STATES[a] ? a : null;
  };

  const GROUPS = [
    { id: "lifecycle", label: "Lifecycle", cn: "生命周期" },
    { id: "reactions", label: "Reactions", cn: "情绪反应" },
    { id: "agent", label: "Agent", cn: "智能体形态" },
    { id: "product", label: "Product", cn: "助手生命周期" },
  ];

  const byGroup = (gid) => Object.keys(STATES).filter((id) => STATES[id].group === gid);

  // legacy exports: kept so older pages keep working
  const STATE_META = {};
  for (const id of Object.keys(STATES)) {
    STATE_META[id] = { label: STATES[id].label, hint: STATES[id].hint };
  }
  const STATE_ORDER = Object.keys(STATES);

  /* ------------------------------------------------------------------ LINT */

  function lint(tables) {
    const problems = [];
    const need = ["group", "priority", "pose", "eyes"];
    for (const id of Object.keys(STATES)) {
      const s = STATES[id];
      for (const k of need) if (s[k] == null) problems.push(`${id}: missing ${k}`);
      // pose presets drive the hamburger body (src/burger/body-pose.js); eyes
      // and overlay remain the Grok engine's
      const presets = g.BURGER_BODY_POSE?.PRESETS;
      if (presets && !presets[s.pose.preset]) {
        problems.push(`${id}: unknown pose preset ${s.pose.preset}`);
      }
      if (!s.eyes.list.length) problems.push(`${id}: empty eye list`);
      for (const e of s.eyes.list) if (!EYES[e]) problems.push(`${id}: unknown eye ${e}`);
      if (!MOUTHS[s.mouth]) problems.push(`${id}: unknown mouth ${s.mouth}`);
      if (s.overlay && !OVERLAY_ORDER.includes(s.overlay)) problems.push(`${id}: unknown overlay ${s.overlay}`);
      for (const em of s.emotes) if (!EMOTES[em.kind]) problems.push(`${id}: unknown emote ${em.kind}`);
      if (s.transient != null && s.next && !STATES[s.next]) problems.push(`${id}: bad next ${s.next}`);
    }
    // overlay tiers: every kind has exactly one tier, and pip-tier props only
    // ride the abstracted dot body
    for (const k of OVERLAY_ORDER) {
      if (!OVERLAY_TIER[k]) problems.push(`overlay ${k}: missing OVERLAY_TIER entry`);
    }
    for (const id of Object.keys(STATES)) {
      const s = STATES[id];
      if (s.overlay && OVERLAY_TIER[s.overlay] === "replica" && s.form !== "replica") {
        problems.push(`${id}: overlay ${s.overlay} wants form replica, got ${s.form}`);
      }
    }
    if (OVERLAY_ORDER.length !== 17) problems.push(`overlay count ${OVERLAY_ORDER.length}, want 17`);
    const counts = { lifecycle: 0, reactions: 0, agent: 0, product: 0 };
    for (const id of Object.keys(STATES)) counts[STATES[id].group]++;
    const want = { lifecycle: 7, reactions: 16, agent: 3, product: 13 };
    for (const k of Object.keys(want)) {
      if (counts[k] !== want[k]) problems.push(`group ${k}: ${counts[k]} states, want ${want[k]}`);
    }
    if (Object.keys(STATES).length !== 39) problems.push(`state count ${Object.keys(STATES).length}, want 39`);
    // decorative contrast floor: face ink on bun, and overlay --fg on stage
    const derive = g.BURGER_PALETTE?.derive;
    for (const id of Object.keys(PALETTES)) {
      const p = PALETTES[id];
      const c = M.contrast(p.ink, p.bun[0]);
      if (c < 3) problems.push(`palette ${id}: ink/bun contrast ${c.toFixed(2)} < 3`);
      if (derive) {
        const { fg } = derive(p);
        const fc = M.contrast(fg, p.bg[0]);
        if (fc < 3) problems.push(`palette ${id}: overlay fg/bg contrast ${fc.toFixed(2)} < 3`);
      }
    }
    return problems;
  }

  g.BURGER_TABLES = {
    GEO, FACE_CY, FACE_RY, rowHalf, LETTUCE_GEN, lettuceBasePoints, lettuceSag,
    PALETTES, STATES, STATE_META, STATE_ORDER, RESOLVE: resolveState,
    ALIASES, GROUPS, byGroup,
    EYES, EYE_ORDER, MOUTHS, MOUTH_ORDER,
    EMOTES, EMOTE_ORDER, OVERLAY_MAP, OVERLAY_ORDER, OVERLAY_TIER,
    EYE_POINTS, lint,
  };
})(window);

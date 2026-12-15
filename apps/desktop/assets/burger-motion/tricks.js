/* L3 — spin/hop trick curves, rolled once per action and shared by instances. */
(function (g) {
  const M = g.BURGER_MATH;
  const { rand, easeInOutCubic, clamp } = M;
  const TAU = Math.PI * 2;

  const dirSign = () => (Math.random() < 0.5 ? -1 : 1);
  const REDUCE = !!(g.matchMedia && g.matchMedia("(prefers-reduced-motion: reduce)").matches);
  const snapTurn = (v) => Math.round(v / TAU) * TAU;

  // Open-loop curves evaluated from elapsed time and written straight into the
  // turn channel. A chasing spring can't land a dizzy's quadratic ramp or a
  // wild's four-segment profile exactly on a whole turn, and the 2D roll must
  // stay phase-locked to the same progress, so none of this goes through
  // springs. All channels are additive and decay to identity at the end.
  function evalTrick(trick, now) {
    const Et = (now - trick.t0) / 1000;
    const out = {
      turn: trick.from, roll: 0, swayX: 0, bobY: 0,
      lidMul: 1, wide: 1, gazeX: 0, gazeY: 0,
      done: false, wantHop: false,
      end: snapTurn(trick.from + TAU * trick.turns * trick.dir),
    };

    if (trick.kind === "bounce") {
      const dur = 0.62;
      out.turn = trick.from + TAU * trick.dir * easeInOutCubic(Math.min(Et / dur, 1));
      if (Et >= dur) { out.done = true; out.wantHop = true; }
    } else if (trick.kind === "dizzy") {
      const on = 0.5 + trick.turns * 0.14;
      const p = Math.min(Et / on, 1);
      out.turn = trick.from + TAU * trick.turns * trick.dir * p * p;
      if (Et > on) {
        const Cn = Et - on;
        const bi = Math.pow(Math.max(0, 1 - Cn / 1.4), 1.25);
        out.roll = Math.sin(Cn * 8.6) * 14 * trick.dir * bi;
        out.swayX = Math.cos(Cn * 8.6) * 8 * trick.dir * bi;
        out.bobY = Math.sin(Cn * 17.2) * 2.4 * bi;
        out.lidMul = 1 - bi * (0.5 - 0.15 * Math.sin(Cn * 18));
        if (Et >= on + 1.4) out.done = true;
      }
    } else if (trick.kind === "wild") {
      const turns = trick.turns;
      const Pc = 0.42;
      const gm = (turns * TAU + Pc) / (0.28 / 2 + 1.7 + 1.1 / 4);
      let cr;
      if (Et < 0.22) cr = (-Pc * (1 - Math.cos((Et / 0.22) * Math.PI))) / 2;
      else if (Et < 0.5) cr = -Pc + (gm * (Et - 0.22) ** 2) / 0.56;
      else if (Et < 2.2) cr = -Pc + gm * (0.14 + Et - 0.5);
      else if (Et < 3.3) cr = -Pc + gm * 1.84 + (gm * 1.1 * (1 - (1 - (Et - 2.2) / 1.1) ** 4)) / 4;
      else cr = turns * TAU;
      out.turn = trick.from + cr * trick.dir;
      const Yl = Math.max(Et - 2.2, 0);
      let pl = 0;
      if (Et >= 2.64 && Et <= 3.3) pl = ((Et - 2.64) / 0.66) ** 2;
      else if (Et > 3.3) pl = Math.pow(Math.max(0, 1 - (Et - 3.3) / 1.6), 1.6);
      out.roll = ((cr / (turns * TAU)) * 720) * trick.dir + Math.sin(Yl * 8.1) * 9 * trick.dir * pl;
      out.swayX = (Math.cos(Yl * 8.1) - 1) * 5 * trick.dir * pl;
      out.bobY = Math.sin(Yl * 16.2) * 2.2 * pl;
      out.gazeX = Math.sin(Yl * 10.2) * 11 * trick.dir * pl;
      out.gazeY = (Math.cos(Yl * 8) - 1) * 3 * pl;
      out.lidMul = 1.1 - 0.4 * pl + 0.09 * Math.sin(Yl * 15) * pl;
      out.wide = 1.1 - 0.08 * pl;
      if (Et >= 3.3 + 1.6) out.done = true;
    }
    return out;
  }

  // Actions roll their direction per action, so four previews agree.
  function rollHop(power = 1) {
    const sway = dirSign();
    return {
      power: power * rand(0.92, 1.08),
      gain: rand(0.85, 1.35),
      tilt: sway * rand(0.1, 0.55),
      sway,
    };
  }

  function rollWiggle() {
    return { dir: dirSign(), power: rand(0.85, 1.2) };
  }

  function rollSpin() {
    const z = REDUCE ? 0 : Math.random();
    const variant = z < 0.45 ? "plain" : z < 0.75 ? "bounce" : "dizzy";
    return { dir: dirSign(), variant, g: rollHop(0.92) };
  }

  function startTrick(state, kind, dir, gesture, now) {
    return {
      kind,
      t0: now ?? performance.now(),
      dir,
      turns: kind === "dizzy" ? 3 + (Math.random() < 0.5 ? 1 : 0) : kind === "wild" ? 7 : 1,
      from: state.turn.x,
      hopG: gesture && gesture.g ? gesture.g : rollHop(0.92),
    };
  }

  // Ballistic hop channel: launch, gravity, land, small rebound.
  const GRAVITY = 2600;
  function launch(state, power) {
    const height = 150 * clamp(power, 0.05, 1.6);
    state.jumpV = -Math.sqrt(2 * GRAVITY * height);
    state.jumpY = Math.min(state.jumpY, -1);
  }

  function stepJump(state, dt, onLand) {
    if (state.jumpY >= 0 && state.jumpV === 0) return;
    if (!Number.isFinite(state.jumpY)) state.jumpY = 0;
    if (!Number.isFinite(state.jumpV)) state.jumpV = 0;
    state.jumpV += GRAVITY * dt;
    state.jumpY += state.jumpV * dt;
    if (state.jumpY >= 0) {
      const impact = state.jumpV;
      state.jumpY = 0;
      state.jumpV = 0;
      onLand?.(impact);
    }
  }

  g.BURGER_TRICKS = {
    evalTrick, rollHop, rollWiggle, rollSpin, dirSign, snapTurn,
    startTrick, launch, stepJump, GRAVITY, TAU,
  };
})(window);

/* L3 — scheduler: base / temp / force layers, priorities, transients, wants. */
(function (g) {
  const T = g.BURGER_TABLES;

  const MAX_TEMP = 2;
  const DEFAULT_TEMP = 2200;

  class Scheduler {
    constructor(now = performance.now()) {
      this.base = "idle";
      this.baseSince = now;
      this.baseUntil = 0;
      this.temp = [];       // [{ id, until, at, hold }]
      this.force = null;    // { id, until, at }
      this.freeze = false;  // dragging pauses every clock
      this.current = "idle";
      this.since = now;
      this.wantAt = now + 6000;
      this.onChange = null;
      this.now = now;
      this._setBaseTimer(now);
    }

    priority(id) {
      return T.STATES[id]?.priority ?? 0;
    }

    meta(id) {
      return T.STATES[id] || T.STATES.idle;
    }

    _setBaseTimer(now) {
      const meta = this.meta(this.base);
      this.baseUntil = meta.transient ? now + meta.transient : 0;
      this.baseSince = now;
    }

    /* ------------- requests ------------- */

    setBase(name, now = performance.now()) {
      const id = T.RESOLVE(name);
      if (!id) return false;
      this.base = id;
      this._setBaseTimer(now);
      this._resolve(now);
      return true;
    }

    play(name, opts = {}) {
      const now = opts.at ?? performance.now();
      const id = T.RESOLVE(name);
      if (!id) return false;
      const meta = this.meta(id);
      const layer = opts.force || meta.priority >= 80 || opts.layer === "force" ? "force" : "temp";
      const hold = opts.hold ?? meta.transient ?? DEFAULT_TEMP;
      if (layer === "force") {
        this.force = { id, until: opts.hold === Infinity ? 0 : now + hold, at: now, hold };
        if (id === "dragging") this.freeze = true;
      } else {
        // sleeping is locked: only waking or a force layer may wake it
        if (this.current === "sleeping" && id !== "waking") return false;
        this.temp.push({ id, until: now + hold, at: now, hold });
        if (this.temp.length > MAX_TEMP) {
          let worst = 0;
          for (let i = 1; i < this.temp.length; i++) {
            if (this.priority(this.temp[i].id) < this.priority(this.temp[worst].id)) worst = i;
          }
          this.temp.splice(worst, 1);
        }
      }
      this._resolve(now);
      return true;
    }

    clearForce(kind, now = performance.now()) {
      if (!this.force) return false;
      if (kind && this.force.id !== kind) return false;
      this.force = null;
      this.freeze = false;
      this._resolve(now);
      return true;
    }

    release(now = performance.now()) {
      // only a drag release does this: 400 ms of grace, then back to base
      this.freeze = false;
      if (this.force && this.force.id === "dragging") {
        this.force.until = now + 400;
      }
      this._resolve(now);
    }

    wake(now = performance.now()) {
      if (this.current !== "sleeping") return false;
      if (this.base === "sleeping") {
        this.base = "idle";
        this._setBaseTimer(now);
      }
      this.play("waking", { at: now, hold: this.meta("waking").transient ?? 1600, layer: "force" });
      return true;
    }

    sleep(now = performance.now()) {
      this.temp.length = 0;
      this.force = null;
      this.base = "sleeping";
      this._setBaseTimer(now);
      this._resolve(now);
    }

    /* ------------- resolve ------------- */

    _resolve(now) {
      // a forced state can always time out, even while a drag freezes the clocks
      if (this.force && this.force.until && now > this.force.until) {
        this.force = null;
        this.freeze = false;
      }
      if (!this.freeze) {
        // base transients roll on to their `next`
        if (this.baseUntil && now > this.baseUntil) {
          this.base = this.meta(this.base).next || "idle";
          this._setBaseTimer(now);
        }
        if (this.temp.length) this.temp = this.temp.filter((t) => !t.until || now < t.until);
      }
      const next = this._pick(now);
      if (next !== this.current) {
        const from = this.current;
        this.current = next;
        this.since = now;
        this._resetWant(now);
        this.onChange?.(next, from, this.meta(next), this);
      }
      return this.current;
    }

    _pick(now) {
      if (this.force) return this.force.id;
      if (this.temp.length) {
        let best = this.temp[0];
        for (let i = 1; i < this.temp.length; i++) {
          const a = this.temp[i];
          const p = this.priority(a.id);
          const bp = this.priority(best.id);
          if (p > bp || (p === bp && a.at >= best.at)) best = a;
        }
        return best.id;
      }
      return this.base;
    }

    _resetWant(now) {
      const wants = this.meta(this.current).wants || [];
      if (!wants.length) { this.wantAt = 0; return; }
      const w = wants[0];
      const [a, b] = w.every || [4000, 8000];
      this.wantAt = now + a + Math.random() * Math.max(0, b - a);
    }

    tick(now) {
      this.now = now;
      return this._resolve(now);
    }

    // Shift every absolute deadline forward when the character resumes from an
    // offscreen/hidden pause so transient states do not jump straight to their end.
    shift(delta) {
      if (!delta || delta <= 0) return;
      this.baseSince += delta;
      if (this.baseUntil) this.baseUntil += delta;
      this.since += delta;
      if (this.wantAt) this.wantAt += delta;
      this.now += delta;
      if (this.force) {
        this.force.at += delta;
        if (this.force.until) this.force.until += delta;
      }
      for (let i = 0; i < this.temp.length; i++) {
        this.temp[i].at += delta;
        if (this.temp[i].until) this.temp[i].until += delta;
      }
    }

    /* ------------- wants ------------- */

    wantsTick(now, busy) {
      if (this.freeze || this.force || busy) return null;
      if (!this.wantAt || now < this.wantAt) return null;
      const wants = this.meta(this.current).wants || [];
      if (!wants.length) { this.wantAt = 0; return null; }
      const w = wants[Math.floor(Math.random() * wants.length)];
      const [a, b] = w.every || [4000, 8000];
      this.wantAt = now + a + Math.random() * Math.max(0, b - a);
      if (Math.random() > (w.chance ?? 1)) return null;
      return w;
    }

    snapshot() {
      return {
        state: this.current,
        base: this.base,
        baseUntil: this.baseUntil,
        temp: this.temp.map((t) => ({ id: t.id, until: t.until })),
        force: this.force ? { id: this.force.id, until: this.force.until } : null,
        since: this.since,
      };
    }
  }

  g.BURGER_SCHEDULER = { Scheduler, MAX_TEMP };
})(window);

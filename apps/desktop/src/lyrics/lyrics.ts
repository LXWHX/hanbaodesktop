import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { icon } from "../shared/icons";
import {
  applyBurgerTheme,
  applyCachedBurgerTheme,
  resolveEffectivePalette,
  subscribeUiTheme,
} from "../shared/theme";
import type {
  AppEvent,
  AppSnapshot,
  MediaSmtcPayload,
  PaletteId,
  PetGameSnapshot,
} from "../shared/types";

applyCachedBurgerTheme();

const root = document.getElementById("lyrics-root") as HTMLElement;
const lyricsLines = document.getElementById("lyrics-lines") as HTMLDivElement;
const btnDrag = document.getElementById("btn-drag") as HTMLButtonElement;
const btnPrev = document.getElementById("btn-prev") as HTMLButtonElement;
const btnToggle = document.getElementById("btn-toggle") as HTMLButtonElement;
const btnNext = document.getElementById("btn-next") as HTMLButtonElement;
const btnOffsetMinus = document.getElementById("btn-offset-minus") as HTMLButtonElement;
const btnOffsetPlus = document.getElementById("btn-offset-plus") as HTMLButtonElement;
const btnFontMinus = document.getElementById("btn-font-minus") as HTMLButtonElement;
const btnFontPlus = document.getElementById("btn-font-plus") as HTMLButtonElement;
const btnLock = document.getElementById("btn-lock") as HTMLButtonElement;
const btnClose = document.getElementById("btn-close") as HTMLButtonElement;

btnDrag.innerHTML = icon("grip", 14);
btnPrev.innerHTML = icon("prev", 14);
btnToggle.innerHTML = icon("play", 14);
btnNext.innerHTML = icon("next", 14);
btnLock.innerHTML = icon("pin", 14);
btnClose.innerHTML = icon("close", 14);

let basePalette: PaletteId = "teal";
let equippedGamePalette: string | null = null;
let media: MediaSmtcPayload | null = null;
let mediaSettings: Record<string, unknown> = {};
let lastRenderedKey = "";

function syncTheme() {
  const effective = resolveEffectivePalette(basePalette, equippedGamePalette);
  applyBurgerTheme(effective);
  const accent = getComputedStyle(document.documentElement)
    .getPropertyValue("--accent")
    .trim();
  const accent2 = getComputedStyle(document.documentElement)
    .getPropertyValue("--accent-2")
    .trim();
  if (accent) root.style.setProperty("--lyrics-accent", accent);
  if (accent2) root.style.setProperty("--lyrics-accent-2", accent2);
}

subscribeUiTheme(() => syncTheme());

function currentPositionSecs(m: MediaSmtcPayload): number {
  let pos = m.position_secs;
  if (m.playback_status === "playing" && m.position_updated_at_ms > 0) {
    const elapsed = Math.max(0, (Date.now() - m.position_updated_at_ms) / 1000);
    pos += elapsed;
  }
  pos += (m.offset_ms || 0) / 1000;
  if (m.duration_secs > 1) {
    pos = Math.min(pos, m.duration_secs);
  }
  return Math.max(0, pos);
}

function findActiveLineIndex(m: MediaSmtcPayload, posSecs: number): number {
  if (!m.lines || m.lines.length === 0) return -1;
  let lo = 0;
  let hi = m.lines.length - 1;
  let best = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (m.lines[mid].time_secs <= posSecs + 0.08) {
      best = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return best;
}

type OverlayRowKind = "roma" | "main" | "trans" | "next";

function buildOverlayRows(
  m: MediaSmtcPayload,
  maxLines: number
): { kind: OverlayRowKind; text: string }[] {
  const hasSynced = m.lines && m.lines.length > 0 && m.lyrics_status === "synced";
  const idx = hasSynced ? findActiveLineIndex(m, currentPositionSecs(m)) : -1;
  const activeLine = hasSynced ? (idx >= 0 ? m.lines[idx] : m.lines[0]) : null;
  const fallbackTitle = m.artist ? `${m.title} — ${m.artist}` : m.title;

  let main = "";
  let roma = "";
  let trans = "";
  let next1 = "";
  let next2 = "";

  if (hasSynced && activeLine) {
    const safeIdx = idx >= 0 ? idx : 0;
    main = activeLine.text?.trim() || "";
    roma = m.show_roma ? (activeLine.roma?.trim() || "") : "";
    trans = m.show_trans ? (activeLine.trans?.trim() || "") : "";
    next1 = m.lines[safeIdx + 1]?.text?.trim() || "";
    next2 = m.lines[safeIdx + 2]?.text?.trim() || "";
  } else if (m.lines && m.lines.length > 0) {
    main = m.lines[0].text?.trim() || "";
    next1 = m.lines[1]?.text?.trim() || "";
    next2 = m.lines[2]?.text?.trim() || "";
  } else if (m.title) {
    main = fallbackTitle;
  }

  if (!main) main = fallbackTitle;

  if (maxLines >= 3) {
    if (roma && trans) {
      return [
        { kind: "roma", text: roma },
        { kind: "main", text: main },
        { kind: "trans", text: trans },
      ];
    }
    if (trans && next1) {
      return [
        { kind: "main", text: main },
        { kind: "trans", text: trans },
        { kind: "next", text: next1 },
      ];
    }
    if (roma && next1) {
      return [
        { kind: "roma", text: roma },
        { kind: "main", text: main },
        { kind: "next", text: next1 },
      ];
    }
    if (next1 && next2) {
      return [
        { kind: "main", text: main },
        { kind: "next", text: next1 },
        { kind: "next", text: next2 },
      ];
    }
  }

  if (maxLines >= 2) {
    if (trans) {
      return [
        { kind: "main", text: main },
        { kind: "trans", text: trans },
      ];
    }
    if (roma) {
      return [
        { kind: "roma", text: roma },
        { kind: "main", text: main },
      ];
    }
    if (next1) {
      return [
        { kind: "main", text: main },
        { kind: "next", text: next1 },
      ];
    }
  }

  return [{ kind: "main", text: main }];
}

function renderLyrics() {
  const m = media;
  if (!m || !m.has_session || (m.hide_lyrics_when_paused && m.playback_status !== "playing")) {
    root.classList.add("is-empty");
    return;
  }
  root.classList.remove("is-empty");
  root.classList.toggle("is-locked", Boolean(m.overlay_locked));
  root.style.setProperty("--lyrics-font-size", `${Math.max(16, Math.min(48, m.overlay_font_size || 24))}px`);
  root.style.setProperty("--lyrics-opacity", String(Math.max(0.35, Math.min(1, m.overlay_opacity || 0.92))));

  const isPlaying = m.playback_status === "playing";
  btnToggle.innerHTML = icon(isPlaying ? "pause" : "play", 14);

  const maxLines = Math.max(1, Math.min(3, m.overlay_max_lines || 2));
  const rows = buildOverlayRows(m, maxLines);
  const key = rows.map((r) => `${r.kind}:${r.text}`).join("\u0001");
  if (key === lastRenderedKey) return;
  lastRenderedKey = key;

  lyricsLines.replaceChildren(
    ...rows.map((r) => {
      const div = document.createElement("div");
      div.className = `lyric-${r.kind}`;
      div.textContent = r.text;
      return div;
    })
  );
}

btnDrag.addEventListener("pointerdown", (e) => {
  if (e.button !== 0) return;
  e.preventDefault();
  void invoke("lyrics_overlay_begin_drag").catch(() => {});
});
btnPrev.addEventListener("click", () => {
  void invoke("media_control", { action: "previous" }).catch(() => {});
});
btnToggle.addEventListener("click", () => {
  void invoke("media_control", { action: "play_pause" }).catch(() => {});
});
btnNext.addEventListener("click", () => {
  void invoke("media_control", { action: "next" }).catch(() => {});
});
btnOffsetMinus.addEventListener("click", () => {
  if (!media) return;
  void invoke("media_lyrics_set_offset", {
    trackKey: media.track_key,
    offsetMs: (media.offset_ms || 0) - 500,
  }).catch(() => {});
});
btnOffsetPlus.addEventListener("click", () => {
  if (!media) return;
  void invoke("media_lyrics_set_offset", {
    trackKey: media.track_key,
    offsetMs: (media.offset_ms || 0) + 500,
  }).catch(() => {});
});
btnFontMinus.addEventListener("click", () => {
  if (!media) return;
  const next = Math.max(16, (media.overlay_font_size || 24) - 2);
  mediaSettings = { ...mediaSettings, overlay_font_size: next };
  void invoke("set_module_settings", {
    moduleId: "media-smtc",
    settings: mediaSettings,
  }).catch(() => {});
});
btnFontPlus.addEventListener("click", () => {
  if (!media) return;
  const next = Math.min(48, (media.overlay_font_size || 24) + 2);
  mediaSettings = { ...mediaSettings, overlay_font_size: next };
  void invoke("set_module_settings", {
    moduleId: "media-smtc",
    settings: mediaSettings,
  }).catch(() => {});
});
btnLock.addEventListener("click", () => {
  void invoke("lyrics_overlay_set_locked", { locked: true }).catch(() => {});
});
btnClose.addEventListener("click", () => {
  void invoke("lyrics_overlay_set_visible", { visible: false }).catch(() => {});
});

async function bootstrap() {
  const ch = new Channel<AppEvent & { seq: number }>();
  ch.onmessage = (env) => {
    switch (env.type) {
      case "module_data_updated":
        if (env.payload.module_id === "media-smtc") {
          media = env.payload.payload as unknown as MediaSmtcPayload;
          renderLyrics();
        }
        break;
      case "pet_palette_changed":
        basePalette = env.payload.palette;
        syncTheme();
        break;
      case "config_updated":
        basePalette = env.payload.config.pet.palette;
        mediaSettings = { ...(env.payload.config.modules["media-smtc"]?.settings ?? {}) };
        syncTheme();
        break;
    }
  };

  const snap = await invoke<AppSnapshot>("subscribe_events", {
    windowLabel: "lyrics-overlay",
    onEvent: ch,
  });
  basePalette = snap.config.pet.palette;
  mediaSettings = { ...(snap.config.modules["media-smtc"]?.settings ?? {}) };
  media = (snap.module_data["media-smtc"] as MediaSmtcPayload | undefined) ?? null;
  syncTheme();
  renderLyrics();

  void listen<PetGameSnapshot>("pet-game:state-changed", (ev) => {
    equippedGamePalette = ev.payload?.equipped?.palette ?? null;
    syncTheme();
  }).catch(() => {});
  void listen<{ palette?: string }>("pet_palette_changed", (ev) => {
    if (ev.payload?.palette) {
      basePalette = ev.payload.palette as PaletteId;
      syncTheme();
    }
  }).catch(() => {});

  // Keep local lyric sync smooth at 10Hz with zero IPC overhead.
  window.setInterval(() => {
    if (media?.playback_status === "playing") {
      renderLyrics();
    }
  }, 100);
}

void bootstrap();

import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ensureExtraPalettesRegistered } from "@hanbao-pro/pet-renderer";
import { paletteFallbackColor, resolveDeviceThemeColor } from "../shared/battery-theme";
import { icon, type IconName } from "../shared/icons";
import { getCachedEffectivePalette, resolveEffectivePalette } from "../shared/theme";
import type {
  AppCapabilities,
  AppConfig,
  AppEvent,
  AppSnapshot,
  BatteryResidentStyle,
  PetGameSnapshot,
  WirelessBatteryDevice,
  WirelessBatteryPayload,
} from "../shared/types";

ensureExtraPalettesRegistered();

const root = document.getElementById("tb-root") as HTMLDivElement;

let snapshot: AppSnapshot | null = null;
let equippedGamePalette: string | null = null;
let gameStateLoaded = false;
let darkTaskbar = true;
let lastSentWidth = 0;
let lastSentHeight = 0;

function escapeHtml(s: string): string {
  return s
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function deviceIconName(kind: string): IconName {
  switch (kind) {
    case "headphones":
    case "earbuds":
      return "headphones";
    case "mouse":
      return "mouse";
    case "keyboard":
      return "keyboard";
    case "gamepad":
      return "gamepad";
    case "watch":
      return "watch";
    case "speaker":
      return "speaker";
    case "laptop":
      return "laptop";
    default:
      return "battery";
  }
}

function ringColor(
  dev: WirelessBatteryDevice,
  lowThreshold: number,
  customColors: Record<string, string> | undefined,
  fallbackColor: string,
): string {
  if (dev.charging) return "var(--tb-charge)";
  if (dev.percent <= lowThreshold) return "var(--tb-red)";
  return resolveDeviceThemeColor(dev, customColors, fallbackColor).color;
}

function buildRingSvg(percent: number, size: number, stroke: number, color: string): string {
  const clamped = Math.max(0, Math.min(100, percent));
  const r = (size - stroke) / 2;
  const c = 2 * Math.PI * r;
  const dash = (clamped / 100) * c;
  return `<svg class="tb-ring-svg" width="${size}" height="${size}" viewBox="0 0 ${size} ${size}" style="transform:rotate(-90deg)">
    <circle cx="${size / 2}" cy="${size / 2}" r="${r}" fill="none" stroke="var(--tb-track)" stroke-width="${stroke}" />
    <circle cx="${size / 2}" cy="${size / 2}" r="${r}" fill="none" stroke="${color}" stroke-width="${stroke}" stroke-linecap="round" stroke-dasharray="${dash.toFixed(2)} ${c.toFixed(2)}" />
  </svg>`;
}

function formatDurationShort(mins: number): string {
  if (mins < 60) return `${mins} 分钟`;
  const h = Math.floor(mins / 60);
  const m = mins % 60;
  return m > 0 ? `${h} 小时 ${m} 分钟` : `${h} 小时`;
}

function selectDevices(
  devices: WirelessBatteryDevice[],
  pinnedIds: string[],
): WirelessBatteryDevice[] {
  if (devices.length === 0) return [];
  if (pinnedIds.length > 0) {
    const byId = new Map(devices.map((d) => [d.id, d]));
    const picked: WirelessBatteryDevice[] = [];
    for (const id of pinnedIds) {
      const dev = byId.get(id);
      if (dev) picked.push(dev);
    }
    if (picked.length > 0) return picked.slice(0, 8);
  }
  const peripherals = devices.filter((d) => !d.id.startsWith("system:"));
  return (peripherals.length > 0 ? peripherals : devices).slice(0, 8);
}

function deviceTooltip(d: WirelessBatteryDevice): string {
  const parts = [`${d.name}：${d.percent}%`];
  if (d.charging) parts.push("充电中");
  if (d.estimated_minutes_left != null && !d.charging) {
    parts.push(`预计可用 ${formatDurationShort(d.estimated_minutes_left)}`);
  }
  parts.push(d.source);
  return parts.join(" · ");
}

function renderItem(
  d: WirelessBatteryDevice,
  style: BatteryResidentStyle,
  showPercent: boolean,
  lowThreshold: number,
  customColors: Record<string, string> | undefined,
  fallbackColor: string,
): string {
  const col = ringColor(d, lowThreshold, customColors, fallbackColor);
  const tip = escapeHtml(deviceTooltip(d));
  const ic = icon(deviceIconName(d.kind), 11);
  const bolt = d.charging ? `<span class="tb-bolt">${icon("bolt", 9)}</span>` : "";
  const cls = `tb-item style-${style}${d.charging ? " is-charging" : ""}`;

  if (style === "ring") {
    return `<div class="${cls}" title="${tip}">
      <span class="tb-ring-wrap">
        ${buildRingSvg(d.percent, 22, 2.2, col)}
        <span class="tb-ring-icon" style="color:${col}">${ic}</span>
      </span>
      ${showPercent ? `<span class="tb-pct">${d.percent}%</span>` : ""}
      ${bolt}
    </div>`;
  }

  if (style === "pill") {
    return `<div class="${cls}" title="${tip}" style="border-color:${col}">
      <span style="display:inline-flex;color:${col}">${ic}</span>
      <span class="tb-pct">${d.percent}%</span>
      ${bolt}
    </div>`;
  }

  if (style === "bar") {
    const w = Math.max(8, Math.min(100, d.percent));
    return `<div class="${cls}" title="${tip}">
      <span style="display:inline-flex;color:${col}">${ic}</span>
      <span class="tb-bar-shell" style="color:${col}">
        <span class="tb-bar-fill" style="width:${w}%;background:${col}"></span>
      </span>
      <span class="tb-pct">${d.percent}%</span>
      ${bolt}
    </div>`;
  }

  if (style === "vertical") {
    return `<div class="${cls}" title="${tip}">
      <span class="tb-v-icon" style="color:${col}">${icon(deviceIconName(d.kind), 13)}${d.charging ? `<span class="tb-bolt">${icon("bolt", 8)}</span>` : ""}</span>
      <span class="tb-pct tb-v-pct">${d.percent}%</span>
    </div>`;
  }

  // minimal
  return `<div class="${cls}" title="${tip}">
    ${d.charging ? bolt : `<span class="tb-dot" style="background:${col}"></span>`}
    <span class="tb-pct">${d.percent}%</span>
  </div>`;
}

function syncWindowSize() {
  requestAnimationFrame(() => {
    const isVert = snapshot?.config.battery_widget?.style === "vertical";
    const h = isVert ? 36 : 30;
    const rect = root.getBoundingClientRect();
    const contentW = Math.max(root.scrollWidth, Math.ceil(rect.width));
    const w = Math.max(36, Math.min(640, contentW + 6));
    if (Math.abs(w - lastSentWidth) >= 2 || h !== lastSentHeight) {
      lastSentWidth = w;
      lastSentHeight = h;
      void invoke("resize_taskbar_battery", { width: w, height: h }).catch(() => {});
    }
  });
}

function render() {
  document.documentElement.dataset.tbTheme = darkTaskbar ? "dark" : "light";
  if (!snapshot) {
    root.innerHTML = "";
    return;
  }

  const bw = snapshot.config.battery_widget;
  const payload = snapshot.module_data["wireless-battery"] as WirelessBatteryPayload | undefined;
  const allDevices = payload?.devices ?? [];
  const devices = selectDevices(allDevices, bw?.pinned_device_ids ?? []);

  if (devices.length === 0) {
    root.classList.remove("is-vertical");
    root.innerHTML = `<div class="tb-empty" title="未检测到支持电量读取的无线设备 · 点击查看">${icon("battery", 13)}<span>--</span></div>`;
    syncWindowSize();
    return;
  }

  const style: BatteryResidentStyle = bw?.style ?? "ring";
  root.classList.toggle("is-vertical", style === "vertical");
  const showPercent = bw?.taskbar_show_percent ?? true;
  const lowThreshold = bw?.low_battery_threshold ?? 20;
  const customColors = bw?.device_colors;
  const fallbackColor = paletteFallbackColor(
    gameStateLoaded
      ? resolveEffectivePalette(snapshot.config.pet.palette, equippedGamePalette)
      : (getCachedEffectivePalette() ?? snapshot.config.pet.palette)
  );

  root.innerHTML = devices
    .map((d) => renderItem(d, style, showPercent, lowThreshold, customColors, fallbackColor))
    .join("");
  syncWindowSize();
}

function handleEvent(ev: AppEvent) {
  if (!snapshot) return;
  if (ev.type === "taskbar_theme_changed") {
    darkTaskbar = ev.payload.dark;
    render();
    return;
  }
  if (ev.type === "pet_palette_changed") {
    snapshot.config.pet.palette = ev.payload.palette;
    render();
    return;
  }
  if (ev.type === "config_updated") {
    snapshot.config = ev.payload.config as AppConfig;
    render();
    return;
  }
  if (ev.type === "module_data_updated" && ev.payload.module_id === "wireless-battery") {
    snapshot.module_data["wireless-battery"] = ev.payload.payload;
    render();
    return;
  }
  if (ev.type === "module_state_changed" && ev.payload.module_id === "wireless-battery") {
    const m = snapshot.modules.find((x) => x.manifest.id === "wireless-battery");
    if (m) {
      m.enabled = ev.payload.enabled;
      m.running = ev.payload.running;
    }
    render();
  }
}

root.addEventListener("click", () => {
  void invoke("open_battery_island").catch(() => {});
});

root.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  void invoke("open_onboarding", { section: "wireless-battery" }).catch(() => {});
});

if (typeof ResizeObserver !== "undefined") {
  new ResizeObserver(() => {
    syncWindowSize();
  }).observe(root);
}

async function bootstrap() {
  const pendingEvents: AppEvent[] = [];
  const ch = new Channel<AppEvent>();
  ch.onmessage = (ev) => {
    if (!snapshot) {
      pendingEvents.push(ev);
      return;
    }
    handleEvent(ev);
  };
  snapshot = await invoke<AppSnapshot>("subscribe_events", { onEvent: ch });
  const caps = await invoke<AppCapabilities>("get_app_capabilities").catch(() => ({
    has_pet_window: false,
    has_pro_pet: false,
    has_pet_game: false,
    has_wardrobe: false,
  }));
  if (caps.has_pet_game) {
    let snap: PetGameSnapshot | null = null;
    for (let attempt = 0; attempt < 3; attempt++) {
      try {
        snap = await invoke<PetGameSnapshot>("plugin:hanbao-pro|pet_game_get_state");
        break;
      } catch {
        if (attempt < 2) {
          await new Promise<void>((resolve) => window.setTimeout(resolve, 40));
        }
      }
    }
    equippedGamePalette = snap?.equipped.palette ?? null;
    gameStateLoaded = true;
    void listen<PetGameSnapshot>("pet-game:state-changed", (ev) => {
      const next = ev.payload.equipped.palette;
      if (next !== equippedGamePalette) {
        equippedGamePalette = next;
        render();
      }
    });
  } else {
    gameStateLoaded = true;
  }
  render();
  if (pendingEvents.length > 0) {
    const queued = pendingEvents.splice(0, pendingEvents.length);
    for (const ev of queued) {
      handleEvent(ev);
    }
  }
}

void bootstrap();

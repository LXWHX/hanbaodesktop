import { Channel, invoke } from "@tauri-apps/api/core";
import { icon, type IconName } from "../shared/icons";
import { applyBurgerTheme, subscribeUiTheme } from "../shared/theme";
import {
  PALETTES,
  type AppEvent,
  type AppSnapshot,
  type MediaSmtcPayload,
  type PaletteId,
  type PomodoroFocusPayload,
} from "../shared/types";

const root = document.getElementById("menu-root") as HTMLElement;

let state: AppSnapshot | null = null;
let menuOpen = false;
let menuMode: "radial" | "context" = "radial";
let anchorX = 180;
let anchorY = 180;
let sectorDir = "full";
let activeDrawer: "palette" | "toys" | null = null;
let lastRadialKey = "";

interface RadialNodeDef {
  id: string;
  label: string;
  iconName: IconName;
  active?: boolean;
  onClick: () => void;
}

function getArcSpan(dir: string): { startDeg: number; endDeg: number; fullCircle: boolean } {
  switch (dir) {
    case "bottom":
      return { startDeg: 15, endDeg: 165, fullCircle: false };
    case "top":
      return { startDeg: -165, endDeg: -15, fullCircle: false };
    case "right":
      return { startDeg: -75, endDeg: 75, fullCircle: false };
    case "left":
      return { startDeg: 105, endDeg: 255, fullCircle: false };
    case "bottom-right":
      return { startDeg: 5, endDeg: 95, fullCircle: false };
    case "bottom-left":
      return { startDeg: 85, endDeg: 175, fullCircle: false };
    case "top-right":
      return { startDeg: -95, endDeg: -5, fullCircle: false };
    case "top-left":
      return { startDeg: -175, endDeg: -85, fullCircle: false };
    default:
      return { startDeg: -90, endDeg: 270, fullCircle: true };
  }
}

function isModuleEnabled(id: string): boolean {
  return Boolean(state?.modules.find((m) => m.manifest.id === id)?.enabled);
}

function computeRadialKey(): string {
  if (!state) return "";
  const pomoEnabled = isModuleEnabled("pomodoro-focus");
  const pomo = pomoEnabled
    ? (state.module_data["pomodoro-focus"] as PomodoroFocusPayload | undefined)
    : undefined;
  const healthEnabled = isModuleEnabled("health-reminder");
  const mediaEnabled = isModuleEnabled("media-smtc");
  const media = mediaEnabled
    ? (state.module_data["media-smtc"] as MediaSmtcPayload | undefined)
    : undefined;
  const clipEnabled = isModuleEnabled("clipboard-shelf");
  return JSON.stringify([
    activeDrawer,
    activeDrawer === "palette" ? state.config.pet.palette : "",
    activeDrawer === "toys" ? Boolean(state.pet_sleep_dnd) : false,
    pomoEnabled,
    Boolean(pomo?.running),
    healthEnabled,
    mediaEnabled,
    Boolean(media?.has_session),
    Boolean(media?.playing),
    clipEnabled,
  ]);
}

function buildRadialNodes(): RadialNodeDef[] {
  const nodes: RadialNodeDef[] = [
    {
      id: "palette",
      label: "换装配色",
      iconName: "spark",
      active: activeDrawer === "palette",
      onClick: () => {
        activeDrawer = activeDrawer === "palette" ? null : "palette";
        render(false, activeDrawer !== null);
      },
    },
    {
      id: "toys",
      label: "互动玩具",
      iconName: "burger",
      active: activeDrawer === "toys",
      onClick: () => {
        activeDrawer = activeDrawer === "toys" ? null : "toys";
        render(false, activeDrawer !== null);
      },
    },
    {
      id: "island",
      label: "灵动岛",
      iconName: "layout",
      onClick: () => {
        void invoke("close_pet_menu");
        void invoke("toggle_island");
      },
    },
  ];

  const dynamicSlots: RadialNodeDef[] = [];
  if (isModuleEnabled("pomodoro-focus")) {
    const pomo = state?.module_data["pomodoro-focus"] as PomodoroFocusPayload | undefined;
    const running = Boolean(pomo?.running);
    dynamicSlots.push({
      id: "pomo-toggle",
      label: running ? "暂停专注" : "开始专注",
      iconName: running ? "pause" : "timer",
      active: running,
      onClick: () => {
        void invoke("pomodoro_action", { action: running ? "pause" : "start" });
        void invoke("close_pet_menu");
      },
    });
  }

  if (isModuleEnabled("health-reminder")) {
    dynamicSlots.push({
      id: "pomo-water",
      label: "喝水 +1",
      iconName: "droplet",
      onClick: () => {
        void invoke("health_action", { action: "drink_water" });
        void invoke("close_pet_menu");
      },
    });
  }

  if (isModuleEnabled("media-smtc")) {
    const media = state?.module_data["media-smtc"] as MediaSmtcPayload | undefined;
    if (media?.has_session) {
      dynamicSlots.push({
        id: "media-pp",
        label: media.playing ? "暂停音乐" : "继续播放",
        iconName: media.playing ? "pause" : "play",
        active: media.playing,
        onClick: () => {
          void invoke("media_control", { action: "play_pause" });
          void invoke("close_pet_menu");
        },
      });
    }
  }

  if (isModuleEnabled("clipboard-shelf") && dynamicSlots.length < 3) {
    dynamicSlots.push({
      id: "shelf",
      label: "暂存架",
      iconName: "clipboard",
      onClick: () => {
        void invoke("close_pet_menu");
        void invoke("toggle_island");
      },
    });
  }

  return [...nodes, ...dynamicSlots.slice(0, 3)];
}

function renderRadial(animateEntrance = false, animateDrawer = false) {
  const nodes = buildRadialNodes();
  const radius = 112;
  const arc = getArcSpan(sectorDir);
  const count = nodes.length;

  const stage = document.createElement("div");
  stage.className = animateEntrance ? "radial-stage is-entering" : "radial-stage";
  stage.addEventListener("click", (e) => {
    if (e.target === stage) {
      void invoke("close_pet_menu");
    }
  });

  const orbit = document.createElement("div");
  orbit.className = "radial-orbit";
  orbit.style.left = `${anchorX}px`;
  orbit.style.top = `${anchorY}px`;
  stage.appendChild(orbit);

  const centerClose = document.createElement("button");
  centerClose.className = "radial-center-close";
  centerClose.type = "button";
  centerClose.title = "收起菜单";
  centerClose.style.left = `${anchorX}px`;
  centerClose.style.top = `${anchorY}px`;
  centerClose.innerHTML = icon("close", 18);
  centerClose.addEventListener("click", () => {
    void invoke("close_pet_menu");
  });
  stage.appendChild(centerClose);

  nodes.forEach((n, idx) => {
    const deg = arc.fullCircle
      ? arc.startDeg + (360 / count) * idx
      : count === 1
        ? (arc.startDeg + arc.endDeg) / 2
        : arc.startDeg + ((arc.endDeg - arc.startDeg) * idx) / (count - 1);
    const rad = (deg * Math.PI) / 180;
    const x = Math.max(34, Math.min(326, anchorX + Math.cos(rad) * radius));
    const y = Math.max(34, Math.min(326, anchorY + Math.sin(rad) * radius));

    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = `radial-node${n.active ? " is-active" : ""}`;
    btn.style.left = `${x.toFixed(1)}px`;
    btn.style.top = `${y.toFixed(1)}px`;
    if (animateEntrance) {
      btn.style.animationDelay = `${idx * 24}ms`;
    }
    btn.innerHTML = `${icon(n.iconName, 17)}<span class="radial-node-label">${n.label}</span>`;
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      n.onClick();
    });
    stage.appendChild(btn);
  });

  if (activeDrawer === "palette") {
    const drawer = document.createElement("div");
    drawer.className = animateDrawer ? "radial-drawer is-entering" : "radial-drawer";
    const currentPal = state?.config.pet.palette || "teal";
    for (const pal of PALETTES) {
      const dot = document.createElement("button");
      dot.type = "button";
      dot.className = `swatch-dot${pal.id === currentPal ? " is-current" : ""}`;
      dot.title = pal.name;
      dot.style.background = `linear-gradient(135deg, ${pal.bun} 0%, ${pal.lettuce} 55%, ${pal.accent} 100%)`;
      dot.addEventListener("click", (e) => {
        e.stopPropagation();
        void invoke("set_palette", { palette: pal.id as PaletteId });
      });
      drawer.appendChild(dot);
    }
    stage.appendChild(drawer);
  } else if (activeDrawer === "toys") {
    const drawer = document.createElement("div");
    drawer.className = animateDrawer ? "radial-drawer is-entering" : "radial-drawer";
    const sleepy = Boolean(state?.pet_sleep_dnd);
    const toys: Array<{ label: string; run: () => void }> = [
      {
        label: "🧀 喂芝士",
        run: () => {
          void invoke("trigger_pet_toy", { toy: "munch" });
          void invoke("close_pet_menu");
        },
      },
      {
        label: "🌀 转圈",
        run: () => {
          void invoke("trigger_pet_toy", { toy: "spin" });
          void invoke("close_pet_menu");
        },
      },
      {
        label: sleepy ? "☀️ 唤醒" : "💤 哄睡",
        run: () => {
          void invoke("toggle_pet_sleep");
          void invoke("close_pet_menu");
        },
      },
      {
        label: "🎭 逗它玩",
        run: () => {
          void invoke("trigger_pet_toy", { toy: "random_mood" });
          void invoke("close_pet_menu");
        },
      },
    ];
    for (const t of toys) {
      const pill = document.createElement("button");
      pill.type = "button";
      pill.className = "toy-pill";
      pill.textContent = t.label;
      pill.addEventListener("click", (e) => {
        e.stopPropagation();
        t.run();
      });
      drawer.appendChild(pill);
    }
    stage.appendChild(drawer);
  }

  root.replaceChildren(stage);
  lastRadialKey = computeRadialKey();
}

function renderContext(animateEntrance = false) {
  const cfg = state?.config;
  const coexist = Boolean(cfg?.general.coexistence_mode);
  const sleepy = Boolean(state?.pet_sleep_dnd);
  const sizePx = cfg?.pet.size_px ?? 220;
  const hoverIsland = cfg?.pet.hover_island_enabled !== false;
  const autoAvoid = Boolean(cfg?.general.auto_avoid);
  const hideCap = Boolean(cfg?.general.hide_from_capture);

  const panel = document.createElement("div");
  panel.className = animateEntrance ? "ctx-panel is-entering" : "ctx-panel";

  panel.innerHTML = `
    <div class="ctx-head">
      <span class="ctx-head-accent"><span class="ctx-head-dot"></span>HANBAO // CMD</span>
      <span>${(cfg?.pet.palette || "teal").toUpperCase()}</span>
    </div>
    <div class="ctx-body">
      <button class="ctx-item" data-cmd="toggle_island">
        <span class="ctx-left">${icon("layout", 14)}<span>展开 / 停靠灵动岛</span></span>
      </button>
      <button class="ctx-item" data-cmd="toggle_coexist">
        <span class="ctx-left">${icon("sliders", 14)}<span>双形态共存模式</span></span>
        <span class="ctx-badge${coexist ? " is-on" : ""}">${coexist ? "ON" : "OFF"}</span>
      </button>
      <button class="ctx-item" data-cmd="toggle_sleep">
        <span class="ctx-left">${icon("moon", 14)}<span>${sleepy ? "唤醒汉堡" : "哄睡勿扰"}</span></span>
        <span class="ctx-badge${sleepy ? " is-on" : ""}">${sleepy ? "SLEEP" : "AWAKE"}</span>
      </button>
      <div class="ctx-sep"></div>
      <div class="ctx-seg-row">
        <span>体型尺寸</span>
        <div class="ctx-segs">
          <button class="ctx-seg${sizePx <= 180 ? " is-active" : ""}" data-size="160">小</button>
          <button class="ctx-seg${sizePx > 180 && sizePx <= 250 ? " is-active" : ""}" data-size="220">中</button>
          <button class="ctx-seg${sizePx > 250 ? " is-active" : ""}" data-size="280">大</button>
        </div>
      </div>
      <button class="ctx-item" data-cmd="toggle_hover_island">
        <span class="ctx-left">${icon("spark", 14)}<span>悬停呼出灵动岛</span></span>
        <span class="ctx-badge${hoverIsland ? " is-on" : ""}">${hoverIsland ? "ON" : "OFF"}</span>
      </button>
      <button class="ctx-item" data-cmd="toggle_avoid">
        <span class="ctx-left">${icon("eye", 14)}<span>全屏自动避让</span></span>
        <span class="ctx-badge${autoAvoid ? " is-on" : ""}">${autoAvoid ? "ON" : "OFF"}</span>
      </button>
      <button class="ctx-item" data-cmd="toggle_capture">
        <span class="ctx-left">${icon("info", 14)}<span>录屏隐身模式</span></span>
        <span class="ctx-badge${hideCap ? " is-on" : ""}">${hideCap ? "ON" : "OFF"}</span>
      </button>
      <div class="ctx-sep"></div>
      <button class="ctx-item" data-cmd="open_settings">
        <span class="ctx-left">${icon("settings", 14)}<span>设置与模块中心</span></span>
      </button>
      <button class="ctx-item" data-cmd="reset_pos">
        <span class="ctx-left">${icon("refresh", 14)}<span>重置汉堡位置</span></span>
      </button>
      <button class="ctx-item" data-cmd="hide_pet">
        <span class="ctx-left">${icon("collapse", 14)}<span>隐藏悬浮汉堡</span></span>
      </button>
      <button class="ctx-item is-danger" data-cmd="quit">
        <span class="ctx-left">${icon("close", 14)}<span>退出汉堡桌宠</span></span>
      </button>
    </div>
  `;

  panel.querySelectorAll<HTMLButtonElement>("[data-size]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const sz = Number(btn.dataset.size || "220");
      void invoke("set_pet_size", { sizePx: sz });
    });
  });

  panel.querySelectorAll<HTMLButtonElement>("[data-cmd]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cmd = btn.dataset.cmd;
      switch (cmd) {
        case "toggle_island":
          await invoke("close_pet_menu");
          await invoke("toggle_island");
          break;
        case "toggle_coexist":
          await invoke("set_coexistence_mode", { enabled: !coexist });
          break;
        case "toggle_sleep": {
          const next = await invoke<boolean>("toggle_pet_sleep");
          if (state) state.pet_sleep_dnd = next;
          render();
          break;
        }
        case "toggle_hover_island":
          await invoke("update_pet_settings", { patch: { hover_island_enabled: !hoverIsland } });
          break;
        case "toggle_avoid":
          await invoke("update_general_settings", { patch: { auto_avoid: !autoAvoid } });
          break;
        case "toggle_capture":
          await invoke("update_general_settings", { patch: { hide_from_capture: !hideCap } });
          break;
        case "open_settings":
          await invoke("close_pet_menu");
          await invoke("open_onboarding", { step: 2 });
          break;
        case "reset_pos":
          await invoke("close_pet_menu");
          await invoke("reset_pet_position");
          break;
        case "hide_pet":
          await invoke("close_pet_menu");
          await invoke("toggle_pet_visibility");
          break;
        case "quit":
          await invoke("quit_app");
          break;
        default:
          break;
      }
    });
  });

  root.replaceChildren(panel);
}

function render(animateEntrance = false, animateDrawer = false) {
  root.dataset.mode = menuMode;
  if (menuMode === "context") {
    renderContext(animateEntrance);
  } else {
    renderRadial(animateEntrance, animateDrawer);
  }
}

function handleEvent(ev: AppEvent) {
  if (!state) return;
  switch (ev.type) {
    case "pet_menu_state_changed":
      if (ev.payload.open) {
        menuOpen = true;
        menuMode = ev.payload.mode === "context" ? "context" : "radial";
        anchorX = ev.payload.anchor_x;
        anchorY = ev.payload.anchor_y;
        sectorDir = ev.payload.sector_dir || "full";
        activeDrawer = null;
        render(true, false);
      } else {
        menuOpen = false;
        activeDrawer = null;
      }
      break;
    case "pet_palette_changed":
      state.config.pet.palette = ev.payload.palette;
      applyBurgerTheme(ev.payload.palette);
      if (menuOpen) render(false, false);
      break;
    case "config_updated":
      state.config = ev.payload.config;
      applyBurgerTheme(state.config.pet.palette);
      if (menuOpen) render(false, false);
      break;
    case "module_data_updated":
      state.module_data[ev.payload.module_id] = ev.payload.payload;
      if (
        menuOpen &&
        menuMode === "radial" &&
        (ev.payload.module_id === "pomodoro-focus" ||
          ev.payload.module_id === "health-reminder" ||
          ev.payload.module_id === "media-smtc") &&
        computeRadialKey() !== lastRadialKey
      ) {
        render(false, false);
      }
      break;
    case "module_state_changed": {
      const m = state.modules.find((x) => x.manifest.id === ev.payload.module_id);
      if (m) {
        m.enabled = ev.payload.enabled;
        m.running = ev.payload.running;
      }
      if (menuOpen && menuMode === "radial" && computeRadialKey() !== lastRadialKey) {
        render(false, false);
      }
      break;
    }
    case "pet_mood_changed":
      state.mood = ev.payload.mood;
      if (ev.payload.mood === "sleeping") state.pet_sleep_dnd = true;
      else if (ev.payload.mood === "waking") state.pet_sleep_dnd = false;
      if (
        menuOpen &&
        menuMode === "radial" &&
        activeDrawer === "toys" &&
        computeRadialKey() !== lastRadialKey
      ) {
        render(false, false);
      }
      break;
    default:
      break;
  }
}

async function main() {
  subscribeUiTheme(() => {});

  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      void invoke("close_pet_menu");
    }
  });
  window.addEventListener("contextmenu", (e) => e.preventDefault());

  const channel = new Channel<AppEvent>();
  channel.onmessage = handleEvent;
  state = await invoke<AppSnapshot>("subscribe_events", { onEvent: channel });
  applyBurgerTheme(state.config.pet.palette);
  render(false, false);
}

main().catch((err) => {
  console.error("[hanbao-pet-menu] init error:", err);
});

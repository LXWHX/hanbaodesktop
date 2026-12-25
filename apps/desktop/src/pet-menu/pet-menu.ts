import { Channel, invoke } from "@tauri-apps/api/core";
import { createPetMenuExtension } from "@hanbao-pro/pet-menu-ext";
import { icon, type IconName } from "../shared/icons";
import {
  applyBurgerTheme,
  applyCachedBurgerTheme,
  resolveEffectivePalette,
  subscribeUiTheme,
} from "../shared/theme";
import {
  PALETTES,
  type AppCapabilities,
  type AppEvent,
  type AppSnapshot,
  type PaletteId,
  type PetIslandMode,
} from "../shared/types";

const root = document.getElementById("menu-root") as HTMLElement;

const LS_CONTEXT_TAB = "hanbao.pet_menu.context_tab";
const LS_PANEL_EXPANDED = "hanbao.pet_menu.expanded";

let state: AppSnapshot | null = null;
let bannerMsg: { text: string; isError: boolean } | null = null;
let bannerTimer: number | null = null;
let menuOpen = false;
let menuMode: "radial" | "context" | "game" = "radial";
let contextTab: "control" | "game" = (() => {
  try {
    return localStorage.getItem(LS_CONTEXT_TAB) === "game" ? "game" : "control";
  } catch {
    return "control";
  }
})();
let panelExpanded = (() => {
  try {
    return localStorage.getItem(LS_PANEL_EXPANDED) === "true";
  } catch {
    return false;
  }
})();
let panelPinned = false;
let anchorX = 180;
let anchorY = 180;
let sectorDir = "full";
let activeDrawer: "palette" | "toys" | null = null;
let lastRadialKey = "";

const ext = createPetMenuExtension();
applyCachedBurgerTheme();

function syncActiveBurgerTheme() {
  if (!state) return;
  applyBurgerTheme(
    resolveEffectivePalette(state.config.pet.palette, ext.getEquippedPaletteOverride())
  );
}

function syncMenuWindowGeometry(activeTab: "control" | "game") {
  if (!menuOpen || (menuMode !== "context" && menuMode !== "game")) return;
  if (activeTab === "game" && ext.hasGameTab()) {
    const w = panelExpanded ? 720 : 400;
    const h = panelExpanded ? 640 : 610;
    void invoke("resize_pet_menu", { width: w, height: h, pinned: panelPinned }).catch(() => {});
  } else {
    panelPinned = false;
    const w = ext.hasGameTab() ? 276 : 228;
    const h = ext.hasGameTab()
      ? 440
      : state?.config.pet.pet_island_mode === "orbit"
        ? 372
        : 342;
    void invoke("resize_pet_menu", { width: w, height: h, pinned: false }).catch(() => {});
  }
}

function updateBannerInPlace() {
  const slot = root.querySelector<HTMLElement>("#ext-game-slot");
  if (!slot) return false;
  let bar = slot.querySelector<HTMLElement>(".game-msg-bar");
  if (bannerMsg) {
    if (!bar) {
      bar = document.createElement("div");
      slot.insertBefore(bar, slot.firstChild);
    }
    bar.className = `game-msg-bar${bannerMsg.isError ? " is-error" : ""}`;
    bar.textContent = bannerMsg.text;
  } else if (bar) {
    bar.remove();
  }
  return true;
}

function tryUpdateGamePanelInPlace(): boolean {
  if (!menuOpen || !ext.hasGameTab()) return false;
  const activeTab: "control" | "game" = menuMode === "game" ? "game" : contextTab;
  if (activeTab !== "game") return false;
  const extBody = root.querySelector<HTMLElement>("#ext-game-slot .ext-game-body");
  if (!extBody || !ext.updateGamePanel) return false;
  const ok = ext.updateGamePanel(extBody);
  if (!ok) return false;

  updateBannerInPlace();
  const tabBtn = root.querySelector<HTMLButtonElement>('[data-ctx-tab="game"]');
  if (tabBtn) {
    tabBtn.textContent = `汉堡养成${ext.getGameTabBadge()}`;
  }
  const headStatus = root.querySelector<HTMLElement>("[data-ctx-head-status]");
  if (headStatus) {
    headStatus.textContent = ext.getHeaderBadge() || (state?.config.pet.palette || "teal").toUpperCase();
  }
  return true;
}

function showBanner(text: string, isError = false) {
  bannerMsg = { text, isError };
  if (bannerTimer !== null) {
    window.clearTimeout(bannerTimer);
  }
  bannerTimer = window.setTimeout(() => {
    bannerTimer = null;
    bannerMsg = null;
    if (menuOpen && (menuMode === "game" || (menuMode === "context" && contextTab === "game"))) {
      if (!updateBannerInPlace()) {
        render(false, false);
      }
    }
  }, 2600);
  if (menuOpen) {
    if (!tryUpdateGamePanelInPlace() && !updateBannerInPlace()) {
      render(false, false);
    }
  }
}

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

function computeRadialKey(): string {
  if (!state) return "";
  return JSON.stringify([
    activeDrawer,
    activeDrawer === "palette" ? state.config.pet.palette : "",
    activeDrawer === "toys" ? Boolean(state.pet_sleep_dnd) : false,
    ...ext.getRadialStateKey(),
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
      id: "settings",
      label: "设置中心",
      iconName: "settings",
      onClick: () => {
        void invoke("close_pet_menu");
        void invoke("open_onboarding", { section: "pet" });
      },
    },
  ];

  const baseNodes = ext.filterBaseRadialNodes ? ext.filterBaseRadialNodes(nodes) : nodes;
  const extra = ext.buildExtraRadialNodes();
  return extra.length > 0 ? [...extra, ...baseNodes] : baseNodes;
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
        ext.onBasePaletteSelected(pal.id as PaletteId);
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

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function renderContext(animateEntrance = false) {
  const cfg = state?.config;
  const coexist = Boolean(cfg?.general.coexistence_mode);
  const sleepy = Boolean(state?.pet_sleep_dnd);
  const sizePx = cfg?.pet.size_px ?? 220;
  const currentPal = cfg?.pet.palette || "teal";
  const petIslandMode: PetIslandMode =
    cfg?.pet.pet_island_mode ?? (cfg?.pet.hover_island_enabled === false ? "off" : "orbit");
  const orbitAutoRotate = cfg?.pet.orbit_auto_rotate !== false;
  const hideCap = Boolean(cfg?.general.hide_from_capture);
  const islandActionLabel =
    state?.docked || coexist ? "展开 / 收起灵动岛" : "停靠为边缘灵动岛";
  const showGameTab = ext.hasGameTab();
  const activeTab: "control" | "game" =
    menuMode === "game" && showGameTab ? "game" : showGameTab ? contextTab : "control";

  const panel = document.createElement("div");
  const isExpandedGame = activeTab === "game" && panelExpanded;
  panel.className = [
    "ctx-panel",
    animateEntrance ? "is-entering" : "",
    isExpandedGame ? "is-expanded" : "",
  ]
    .filter(Boolean)
    .join(" ");

  const orbitRotateRow =
    petIslandMode === "orbit"
      ? `
      <button class="ctx-item" data-cmd="toggle_orbit_rotate">
        <span class="ctx-left">${icon("refresh", 14)}<span>环轨自动旋转</span></span>
        <span class="ctx-badge${orbitAutoRotate ? " is-on" : ""}">${orbitAutoRotate ? "ON" : "OFF"}</span>
      </button>`
      : "";

  const paletteDotsHtml = PALETTES.map(
    (pal) =>
      `<button type="button" class="ctx-pal-dot${pal.id === currentPal ? " is-current" : ""}" data-ctx-palette="${pal.id}" title="${pal.name}" style="background:linear-gradient(135deg, ${pal.bun} 0%, ${pal.lettuce} 55%, ${pal.accent} 100%)"></button>`
  ).join("");

  const tabsHtml = showGameTab
    ? `<div class="ctx-tabs">
        <button type="button" class="ctx-tab${activeTab === "control" ? " is-active" : ""}" data-ctx-tab="control">控制台</button>
        <button type="button" class="ctx-tab${activeTab === "game" ? " is-active" : ""}" data-ctx-tab="game">汉堡养成${ext.getGameTabBadge()}</button>
      </div>`
    : "";

  const controlBodyHtml = `
    <div class="ctx-body">
      <button class="ctx-item" data-cmd="toggle_island">
        <span class="ctx-left">${icon("layout", 14)}<span>${islandActionLabel}</span></span>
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
      <div class="ctx-seg-row">
        <span>汉堡灵动岛</span>
        <div class="ctx-segs">
          <button class="ctx-seg${petIslandMode === "off" ? " is-active" : ""}" data-pet-island="off">关</button>
          <button class="ctx-seg${petIslandMode === "hover" ? " is-active" : ""}" data-pet-island="hover">悬停</button>
          <button class="ctx-seg${petIslandMode === "orbit" ? " is-active" : ""}" data-pet-island="orbit">环绕</button>
        </div>
      </div>${orbitRotateRow}
      <div class="ctx-palette-row" role="group" aria-label="快捷配色">
        <span class="ctx-palette-label">配色</span>
        <div class="ctx-palette-dots">${paletteDotsHtml}</div>
      </div>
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

  const headerBadge = activeTab === "game" ? ext.getHeaderBadge() : null;
  const gameHeadControls =
    activeTab === "game"
      ? `<span class="ctx-head-tools">
          <button type="button" class="ctx-head-btn${panelPinned ? " is-active" : ""}" data-ctx-pin title="${panelPinned ? "取消钉住（点桌面将关闭）" : "钉住面板（试穿时点桌面不关闭）"}">📌</button>
          <button type="button" class="ctx-head-btn ctx-head-expand" data-ctx-expand title="${panelExpanded ? "收起为紧凑面板" : "展开宽幅汉堡工坊"}">${panelExpanded ? "‹ 收起" : "展开 ›"}</button>
        </span>`
      : "";
  panel.innerHTML = `
    <div class="ctx-head">
      <span class="ctx-head-accent"><span class="ctx-head-dot"></span>HANBAO // ${activeTab === "game" ? "WORKSHOP" : "CMD"}</span>
      <span class="ctx-head-right">
        <span data-ctx-head-status>${headerBadge || currentPal.toUpperCase()}</span>
        ${gameHeadControls}
      </span>
    </div>
    ${tabsHtml}
    ${activeTab === "game" ? `<div id="ext-game-slot"></div>` : controlBodyHtml}
  `;

  panel.querySelector<HTMLButtonElement>("[data-ctx-expand]")?.addEventListener("click", () => {
    panelExpanded = !panelExpanded;
    try {
      localStorage.setItem(LS_PANEL_EXPANDED, String(panelExpanded));
    } catch {
      // ignore storage errors
    }
    syncMenuWindowGeometry(activeTab);
    render(false, false);
  });

  panel.querySelector<HTMLButtonElement>("[data-ctx-pin]")?.addEventListener("click", () => {
    panelPinned = !panelPinned;
    syncMenuWindowGeometry(activeTab);
    const btn = panel.querySelector<HTMLButtonElement>("[data-ctx-pin]");
    if (btn) btn.classList.toggle("is-active", panelPinned);
  });

  panel.querySelectorAll<HTMLButtonElement>("[data-ctx-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const next = btn.dataset.ctxTab === "game" ? "game" : "control";
      contextTab = next;
      try {
        localStorage.setItem(LS_CONTEXT_TAB, next);
      } catch {
        // ignore storage errors
      }
      if (menuMode === "game" && next === "control") {
        menuMode = "context";
      }
      syncMenuWindowGeometry(next);
      render(false, false);
    });
  });

  if (activeTab === "game") {
    const slot = panel.querySelector<HTMLElement>("#ext-game-slot");
    if (slot) {
      if (bannerMsg) {
        const bar = document.createElement("div");
        bar.className = `game-msg-bar${bannerMsg.isError ? " is-error" : ""}`;
        bar.textContent = bannerMsg.text;
        slot.appendChild(bar);
      }
      const extContainer = document.createElement("div");
      extContainer.className = "ext-game-body";
      slot.appendChild(extContainer);
      ext.renderGamePanel(extContainer);
    }
    root.replaceChildren(panel);
    return;
  }

  panel.querySelectorAll<HTMLButtonElement>("[data-size]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const sz = Number(btn.dataset.size || "220");
      void invoke("set_pet_size", { sizePx: sz });
    });
  });

  panel.querySelectorAll<HTMLButtonElement>("[data-pet-island]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const mode = btn.dataset.petIsland as PetIslandMode;
      if (!mode) return;
      void invoke("update_pet_settings", { patch: { pet_island_mode: mode } });
    });
  });

  panel.querySelectorAll<HTMLButtonElement>("[data-ctx-palette]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const pal = btn.dataset.ctxPalette as PaletteId;
      if (!pal) return;
      void invoke("set_palette", { palette: pal });
      ext.onBasePaletteSelected(pal);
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
        case "toggle_sleep": {
          const next = await invoke<boolean>("toggle_pet_sleep");
          if (state) state.pet_sleep_dnd = next;
          render();
          break;
        }
        case "toggle_orbit_rotate":
          await invoke("update_pet_settings", {
            patch: { orbit_auto_rotate: !orbitAutoRotate },
          });
          break;
        case "toggle_capture":
          await invoke("update_general_settings", { patch: { hide_from_capture: !hideCap } });
          break;
        case "open_settings":
          await invoke("close_pet_menu");
          await invoke("open_onboarding", { section: "pet" });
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
  void escapeHtml;
}

function render(animateEntrance = false, animateDrawer = false) {
  root.dataset.mode = menuMode === "game" ? "context" : menuMode;
  if (menuMode === "context" || menuMode === "game") {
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
        document.body.classList.remove("is-menu-hidden");
        menuMode =
          ev.payload.mode === "game"
            ? "game"
            : ev.payload.mode === "context"
              ? "context"
              : "radial";
        if (menuMode === "game") {
          contextTab = "game";
          try {
            localStorage.setItem(LS_CONTEXT_TAB, "game");
          } catch {
            // ignore storage errors
          }
        }
        anchorX = ev.payload.anchor_x;
        anchorY = ev.payload.anchor_y;
        sectorDir = ev.payload.sector_dir || "full";
        activeDrawer = null;
        panelPinned = false;
        void ext.refresh();
        render(true, false);
        const effTab: "control" | "game" =
          menuMode === "game" && ext.hasGameTab()
            ? "game"
            : ext.hasGameTab()
              ? contextTab
              : "control";
        if ((menuMode === "context" || menuMode === "game") && effTab === "game") {
          syncMenuWindowGeometry("game");
        }
      } else {
        menuOpen = false;
        document.body.classList.add("is-menu-hidden");
        panelPinned = false;
        activeDrawer = null;
        ext.onMenuClosed?.();
      }
      break;
    case "pet_palette_changed":
      state.config.pet.palette = ev.payload.palette;
      syncActiveBurgerTheme();
      if (menuOpen) render(false, false);
      break;
    case "config_updated":
      state.config = ev.payload.config;
      syncActiveBurgerTheme();
      if (menuOpen) render(false, false);
      break;
    case "module_data_updated":
      state.module_data[ev.payload.module_id] = ev.payload.payload;
      break;
    case "module_state_changed": {
      const m = state.modules.find((x) => x.manifest.id === ev.payload.module_id);
      if (m) {
        m.enabled = ev.payload.enabled;
        m.running = ev.payload.running;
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
    case "update_status_changed":
      state.update = ev.payload;
      if (menuOpen) render(false, false);
      break;
    default:
      break;
  }
}

function isEditableElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement) {
    return true;
  }
  if (target instanceof HTMLInputElement) {
    const t = target.type.toLowerCase();
    return t !== "range" && t !== "checkbox" && t !== "radio" && t !== "button" && t !== "submit" && t !== "color";
  }
  return target.isContentEditable;
}

function hasActiveTextInput(): boolean {
  return isEditableElement(document.activeElement);
}

async function main() {
  subscribeUiTheme(() => {});

  document.addEventListener(
    "pointerdown",
    (e) => {
      if (isEditableElement(e.target)) {
        void invoke("set_pet_menu_input_active", { active: true }).catch(() => {});
      }
    },
    true
  );
  document.addEventListener("focusin", (e) => {
    if (isEditableElement(e.target)) {
      void invoke("set_pet_menu_input_active", { active: true }).catch(() => {});
    }
  });
  document.addEventListener("focusout", () => {
    window.setTimeout(() => {
      if (!hasActiveTextInput()) {
        void invoke("set_pet_menu_input_active", { active: false }).catch(() => {});
      }
    }, 0);
  });

  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      if (hasActiveTextInput()) {
        (document.activeElement as HTMLElement | null)?.blur();
        return;
      }
      if (document.querySelector(".hb-dlg-backdrop, .gm-reveal-overlay, .hb-tuner-backdrop, .hb-bdg-backdrop, .hb-npc-modal-backdrop, .soc-modal-backdrop, .ws-ch-modal-backdrop, .hb-chroma-showcase-backdrop, .hb-spot-root:not(.is-hidden)")) {
        return;
      }
      void invoke("close_pet_menu");
    }
  });
  window.addEventListener("contextmenu", (e) => {
    if (!isEditableElement(e.target)) {
      e.preventDefault();
    }
  });

  const pendingEvents: AppEvent[] = [];
  const channel = new Channel<AppEvent>();
  channel.onmessage = (ev) => {
    if (!state) {
      pendingEvents.push(ev);
      return;
    }
    handleEvent(ev);
  };
  state = await invoke<AppSnapshot>("subscribe_events", { onEvent: channel });
  const caps = await invoke<AppCapabilities>("get_app_capabilities").catch(() => ({
    has_pet_window: true,
    has_pro_pet: false,
    has_pet_game: false,
    has_wardrobe: false,
  }));
  if (caps.has_pet_game) {
    try {
      if (!localStorage.getItem(LS_CONTEXT_TAB)) {
        contextTab = "game";
      }
    } catch {
      contextTab = "game";
    }
    await ext.init({
      getAppSnapshot: () => state,
      requestRender: (animateEntrance = false, animateDrawer = false) => {
        if (!menuOpen) return;
        if (menuMode === "radial") {
          if (computeRadialKey() !== lastRadialKey) {
            render(animateEntrance, animateDrawer);
          }
          return;
        }
        if (menuMode === "game" || (menuMode === "context" && contextTab === "game")) {
          if (!animateEntrance && tryUpdateGamePanelInPlace()) {
            return;
          }
          render(animateEntrance, animateDrawer);
        }
      },
      showBanner,
      syncTheme: syncActiveBurgerTheme,
      openGameMode: () => {
        void invoke("open_pet_menu", { mode: "game" });
      },
      setPanelLayout: ({ expanded, pinned }) => {
        panelExpanded = expanded;
        panelPinned = pinned;
        try {
          localStorage.setItem(LS_PANEL_EXPANDED, String(expanded));
        } catch {
          // ignore storage errors
        }
        syncMenuWindowGeometry(menuMode === "game" || contextTab === "game" ? "game" : "control");
        render(false, false);
      },
      isPanelExpanded: () => panelExpanded,
    });
  }
  syncActiveBurgerTheme();

  render(false, false);
  if (pendingEvents.length > 0) {
    const queued = pendingEvents.splice(0, pendingEvents.length);
    for (const ev of queued) {
      handleEvent(ev);
    }
  }
}

main().catch((err) => {
  console.error("[hanbao-pet-menu] init error:", err);
});

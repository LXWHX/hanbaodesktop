import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { icon, type IconName } from "../shared/icons";
import {
  applyBurgerTheme,
  resolveEffectivePalette,
  subscribeUiTheme,
} from "../shared/theme";
import {
  PALETTES,
  type AppEvent,
  type AppSnapshot,
  type ChestOpenResult,
  type PaletteId,
  type PetGameSnapshot,
  type PetGameToast,
  type PetIslandMode,
} from "../shared/types";

const root = document.getElementById("menu-root") as HTMLElement;

let state: AppSnapshot | null = null;
let gameSnap: PetGameSnapshot | null = null;
let gameBanner: { text: string; isError: boolean } | null = null;
let gameBannerTimer: number | null = null;
let menuOpen = false;
let menuMode: "radial" | "context" | "game" = "radial";
let contextTab: "control" | "game" = "control";
let anchorX = 180;
let anchorY = 180;
let sectorDir = "full";
let activeDrawer: "palette" | "toys" | null = null;
let lastRadialKey = "";

const GAME_SWATCH_COLORS: Record<string, string> = {
  none: "linear-gradient(135deg, #FFFBEF 0%, #8CBA67 55%, #32667B 100%)",
  lava_truffle: "linear-gradient(135deg, #18181F 0%, #FF5E3A 100%)",
  matcha: "linear-gradient(135deg, #E2F3CE 0%, #3D9956 100%)",
  mango_sunset: "linear-gradient(135deg, #FFE382 0%, #FF6B6B 100%)",
  cyber: "linear-gradient(135deg, #1D2247 0%, #00F5D4 100%)",
};

function syncActiveBurgerTheme() {
  if (!state) return;
  applyBurgerTheme(
    resolveEffectivePalette(state.config.pet.palette, gameSnap?.equipped.palette)
  );
}

function showGameBanner(text: string, isError = false) {
  gameBanner = { text, isError };
  if (gameBannerTimer !== null) {
    window.clearTimeout(gameBannerTimer);
  }
  gameBannerTimer = window.setTimeout(() => {
    gameBannerTimer = null;
    gameBanner = null;
    if (menuOpen && (menuMode === "game" || (menuMode === "context" && contextTab === "game"))) {
      render(false, false);
    }
  }, 2600);
  if (menuOpen) render(false, false);
}

async function refreshGameSnapshot() {
  try {
    gameSnap = await invoke<PetGameSnapshot>("pet_game_get_state");
    if (menuOpen && (menuMode === "game" || (menuMode === "context" && contextTab === "game"))) {
      render(false, false);
    }
  } catch {
    gameSnap = null;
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
    gameSnap?.unopened_chests ?? 0,
    gameSnap?.pending_offline_coins ?? 0,
  ]);
}

function buildRadialNodes(): RadialNodeDef[] {
  const nodes: RadialNodeDef[] = [
    {
      id: "game",
      label: "汉堡养成",
      iconName: "bolt",
      onClick: () => {
        void invoke("open_pet_menu", { mode: "game" });
      },
    },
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
  ];

  if (gameSnap && gameSnap.unopened_chests > 0) {
    nodes.push({
      id: "open-chest",
      label: `开盲盒 ×${gameSnap.unopened_chests}`,
      iconName: "spark",
      active: true,
      onClick: () => {
        void (async () => {
          try {
            const res = await invoke<ChestOpenResult>("pet_game_open_chest");
            gameSnap = res.snapshot;
            showGameBanner(`开箱获得：${res.item_name}`);
          } catch (err) {
            showGameBanner(String(err), true);
          }
          if (menuOpen && menuMode === "radial") {
            render(false, false);
          }
        })();
      },
    });
  }

  if (gameSnap && gameSnap.pending_offline_coins > 0) {
    nodes.push({
      id: "claim-offline",
      label: `领收益 +${gameSnap.pending_offline_coins}`,
      iconName: "bolt",
      active: true,
      onClick: () => {
        void (async () => {
          try {
            gameSnap = await invoke<PetGameSnapshot>("pet_game_claim_offline");
          } catch (err) {
            showGameBanner(String(err), true);
          }
          if (menuOpen && menuMode === "radial") {
            render(false, false);
          }
        })();
      },
    });
  }

  return nodes;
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
        if (gameSnap && gameSnap.equipped.palette !== "none") {
          void invoke<PetGameSnapshot>("pet_game_equip_item", {
            slot: "palette",
            itemId: "none",
          })
            .then((snap) => {
              gameSnap = snap;
            })
            .catch(() => {});
        }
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

function buildGameBodyHtml(): string {
  if (!gameSnap) {
    return `<div class="game-panel"><div class="game-stats-card">正在载入汉堡养成数据…</div></div>`;
  }
  const expPct = Math.min(
    100,
    Math.round((gameSnap.exp / Math.max(1, gameSnap.exp_to_next)) * 100)
  );
  const heatPct = Math.min(100, Math.round(gameSnap.sizzle_heat));
  const chestPct = Math.min(
    100,
    Math.round((gameSnap.chest_progress / Math.max(1, gameSnap.chest_target)) * 100)
  );
  const buffText =
    gameSnap.active_buff_mult > 1.001 ? ` · Buff ×${gameSnap.active_buff_mult.toFixed(2)}` : "";

  const actionBtns: string[] = [];
  if (gameSnap.pending_offline_coins > 0) {
    actionBtns.push(
      `<button type="button" class="game-action-btn is-offline" data-game-cmd="claim_offline">🧀 领离线 +${gameSnap.pending_offline_coins}</button>`
    );
  }
  if (gameSnap.unopened_chests > 0) {
    actionBtns.push(
      `<button type="button" class="game-action-btn" data-game-cmd="open_chest">🎁 开盲盒 ×${gameSnap.unopened_chests}</button>`
    );
  }

  const palettesHtml = gameSnap.palettes
    .map((p) => {
      const swatch = GAME_SWATCH_COLORS[p.id] || GAME_SWATCH_COLORS.none;
      const tag = p.equipped ? "已装备" : p.unlocked ? "换上" : `${p.price}币`;
      return `<button type="button" class="game-item-btn${p.equipped ? " is-equipped" : ""}" data-game-slot="palette" data-game-id="${p.id}" data-game-unlocked="${p.unlocked}">
        <span class="game-item-left"><span class="game-item-swatch" style="background:${swatch}"></span><span class="game-item-name">${escapeHtml(p.name)}</span></span>
        <span class="game-item-tag">${tag}</span>
      </button>`;
    })
    .join("");

  const hatsHtml = gameSnap.hats
    .map((h) => {
      const tag = h.equipped ? "已装备" : h.unlocked ? "戴上" : `${h.price}币`;
      return `<button type="button" class="game-item-btn${h.equipped ? " is-equipped" : ""}" data-game-slot="hat" data-game-id="${h.id}" data-game-unlocked="${h.unlocked}">
        <span class="game-item-left"><span class="game-item-name">${escapeHtml(h.name)}</span></span>
        <span class="game-item-tag">${tag}</span>
      </button>`;
    })
    .join("");

  const recipesHtml = gameSnap.recipes
    .map(
      (r) => `<div class="game-recipe-row${r.discovered ? " is-discovered" : ""}">
        <span>${r.discovered ? `🍽️ ${escapeHtml(r.name)}` : "❓ 隐藏配方 · ???"}</span>
        <span>${r.discovered ? `+${r.bonus_pct}%` : "待研发"}</span>
      </div>`
    )
    .join("");

  const bannerHtml = gameBanner
    ? `<div class="game-msg-bar${gameBanner.isError ? " is-error" : ""}">${escapeHtml(gameBanner.text)}</div>`
    : "";

  return `
    <div class="game-panel">
      ${bannerHtml}
      <div class="game-stats-card">
        <div class="game-stat-top">
          <span class="game-lv-badge">Lv.${gameSnap.level}</span>
          <span class="game-coins-pill">🧀 ${gameSnap.cheese_coins} 币</span>
        </div>
        <div class="game-rate-sub">挂机 +${gameSnap.idle_coins_per_min.toFixed(2)} 币/分（等级 +${gameSnap.level_bonus_pct}% · 菜谱 +${gameSnap.recipe_bonus_pct}%${buffText}）</div>
        <div class="game-meter-row">
          <div class="game-meter-label"><span>EXP</span><span>${gameSnap.exp}/${gameSnap.exp_to_next}</span></div>
          <div class="game-meter-track"><div class="game-meter-fill" style="width:${expPct}%"></div></div>
        </div>
        <div class="game-meter-row">
          <div class="game-meter-label"><span>滋滋热度</span><span class="${gameSnap.is_fever ? "is-fever" : ""}">${gameSnap.is_fever ? `FEVER ×1.5 · ${gameSnap.fever_remaining_secs}s` : `${heatPct}%`}</span></div>
          <div class="game-meter-track"><div class="game-meter-fill is-sizzle" style="width:${heatPct}%"></div></div>
        </div>
        <div class="game-meter-row">
          <div class="game-meter-label"><span>阶梯盲盒</span><span>${Math.floor(gameSnap.chest_progress)}/${gameSnap.chest_target}</span></div>
          <div class="game-meter-track"><div class="game-meter-fill is-chest" style="width:${chestPct}%"></div></div>
        </div>
        ${actionBtns.length > 0 ? `<div class="game-actions-row">${actionBtns.join("")}</div>` : ""}
      </div>
      <div class="game-sec-title">限定皮肤配色（不选则随系统配色）</div>
      <div class="game-wardrobe-grid">${palettesHtml}</div>
      <div class="game-sec-title">头饰槽位</div>
      <div class="game-wardrobe-grid">${hatsHtml}</div>
      <div class="game-sec-title">隐藏菜谱 (${gameSnap.discovered_recipes.length}/${gameSnap.recipes.length})</div>
      <div class="game-recipe-list">${recipesHtml}</div>
      <div class="game-receipt">🧾 今日小票 · 敲击 ${gameSnap.daily_receipt.today_taps} · 叠层 ${gameSnap.daily_receipt.daily_stack_layers}/4 · 最高 ${gameSnap.daily_receipt.max_daily_stack} 层</div>
    </div>
  `;
}

function wireGamePanelEvents(panel: HTMLElement) {
  panel.querySelectorAll<HTMLButtonElement>("[data-game-cmd]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cmd = btn.dataset.gameCmd;
      try {
        if (cmd === "claim_offline") {
          gameSnap = await invoke<PetGameSnapshot>("pet_game_claim_offline");
          showGameBanner("已领取离线挂机芝士币！");
        } else if (cmd === "open_chest") {
          const res = await invoke<ChestOpenResult>("pet_game_open_chest");
          gameSnap = res.snapshot;
          showGameBanner(`开箱获得：${res.item_name}`);
        }
      } catch (err) {
        showGameBanner(String(err), true);
      }
    });
  });

  panel.querySelectorAll<HTMLButtonElement>("[data-game-slot]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const slot = btn.dataset.gameSlot;
      const itemId = btn.dataset.gameId;
      const unlocked = btn.dataset.gameUnlocked === "true";
      if (!slot || !itemId) return;
      try {
        if (unlocked) {
          gameSnap = await invoke<PetGameSnapshot>("pet_game_equip_item", {
            slot,
            itemId,
          });
        } else {
          await invoke<PetGameSnapshot>("pet_game_unlock_item", { slot, itemId });
          gameSnap = await invoke<PetGameSnapshot>("pet_game_equip_item", {
            slot,
            itemId,
          });
          showGameBanner("解锁并已装备！");
        }
        syncActiveBurgerTheme();
        render(false, false);
      } catch (err) {
        showGameBanner(String(err), true);
      }
    });
  });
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
  const showGameTab = Boolean(gameSnap);
  const activeTab: "control" | "game" =
    menuMode === "game" ? "game" : showGameTab ? contextTab : "control";

  const panel = document.createElement("div");
  panel.className = animateEntrance ? "ctx-panel is-entering" : "ctx-panel";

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
        <button type="button" class="ctx-tab${activeTab === "game" ? " is-active" : ""}" data-ctx-tab="game">汉堡养成${gameSnap && gameSnap.unopened_chests > 0 ? ` (${gameSnap.unopened_chests})` : ""}</button>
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

  panel.innerHTML = `
    <div class="ctx-head">
      <span class="ctx-head-accent"><span class="ctx-head-dot"></span>HANBAO // ${activeTab === "game" ? "BAKERY" : "CMD"}</span>
      <span>${activeTab === "game" && gameSnap ? `LV.${gameSnap.level}` : currentPal.toUpperCase()}</span>
    </div>
    ${tabsHtml}
    ${activeTab === "game" ? buildGameBodyHtml() : controlBodyHtml}
  `;

  panel.querySelectorAll<HTMLButtonElement>("[data-ctx-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const next = btn.dataset.ctxTab === "game" ? "game" : "control";
      contextTab = next;
      if (menuMode === "game" && next === "control") {
        menuMode = "context";
      }
      render(false, false);
    });
  });

  if (activeTab === "game") {
    wireGamePanelEvents(panel);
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
      if (gameSnap && gameSnap.equipped.palette !== "none") {
        void invoke<PetGameSnapshot>("pet_game_equip_item", {
          slot: "palette",
          itemId: "none",
        })
          .then((snap) => {
            gameSnap = snap;
          })
          .catch(() => {});
      }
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
        menuMode =
          ev.payload.mode === "game"
            ? "game"
            : ev.payload.mode === "context"
              ? "context"
              : "radial";
        if (menuMode === "game") {
          contextTab = "game";
        } else if (menuMode === "context") {
          contextTab = "control";
        }
        anchorX = ev.payload.anchor_x;
        anchorY = ev.payload.anchor_y;
        sectorDir = ev.payload.sector_dir || "full";
        activeDrawer = null;
        void refreshGameSnapshot();
        render(true, false);
      } else {
        menuOpen = false;
        activeDrawer = null;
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
  syncActiveBurgerTheme();
  await refreshGameSnapshot();
  syncActiveBurgerTheme();
  void listen<PetGameSnapshot>("pet-game:state-changed", (ev) => {
    gameSnap = ev.payload;
    syncActiveBurgerTheme();
    if (
      menuOpen &&
      (menuMode === "game" ||
        (menuMode === "context" && contextTab === "game") ||
        (menuMode === "radial" && computeRadialKey() !== lastRadialKey))
    ) {
      render(false, false);
    }
  });
  void listen<PetGameToast>("pet-game:toast", (ev) => {
    if (ev.payload.kind === "recipe_discovered" || ev.payload.kind === "level_up") {
      showGameBanner(`${ev.payload.title} · ${ev.payload.detail}`);
    }
  });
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

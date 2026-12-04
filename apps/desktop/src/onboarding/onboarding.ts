import { Channel, invoke } from "@tauri-apps/api/core";
import { DEVICE_COLOR_PRESETS, paletteFallbackColor, resolveDeviceThemeColor } from "../shared/battery-theme";
import { loadBurgerRuntime, type BurgerCharacterInstance } from "../shared/burger-loader";
import { icon, type IconName } from "../shared/icons";
import { applyBurgerTheme, getUiTheme, setUiTheme, subscribeUiTheme } from "../shared/theme";
import {
  PALETTES,
  type AppEvent,
  type AppSnapshot,
  type AvoidAppEntry,
  type BatteryResidentLocation,
  type BatteryResidentStyle,
  type ClipboardShelfPayload,
  type DockEdge,
  type HealthReminderPayload,
  type IslandLayoutMode,
  type ModuleStatus,
  type PaletteId,
  type PomodoroFocusPayload,
  type UiTheme,
  type WeatherPayload,
  type WirelessBatteryPayload,
} from "../shared/types";

type SettingsSectionId =
  | "general"
  | "appearance"
  | "position"
  | "pages"
  | "sysinfo"
  | "wireless-battery"
  | "media-smtc"
  | "weather"
  | "pomodoro-focus"
  | "health-reminder"
  | "clipboard-shelf"
  | "about";

interface SidebarItem {
  id: SettingsSectionId;
  label: string;
  iconName: IconName;
  moduleId?: string;
}

const SYSTEM_NAV: SidebarItem[] = [
  { id: "general", label: "通用", iconName: "sliders" },
  { id: "appearance", label: "外观", iconName: "burger" },
  { id: "position", label: "位置", iconName: "mapPin" },
  { id: "pages", label: "页面管理", iconName: "layout" },
];

const FEATURE_META: Record<string, SidebarItem> = {
  sysinfo: { id: "sysinfo", label: "系统性能", iconName: "cpu", moduleId: "sysinfo" },
  "wireless-battery": {
    id: "wireless-battery",
    label: "无线设备",
    iconName: "battery",
    moduleId: "wireless-battery",
  },
  "media-smtc": {
    id: "media-smtc",
    label: "媒体与歌词",
    iconName: "music",
    moduleId: "media-smtc",
  },
  weather: { id: "weather", label: "天气", iconName: "sun", moduleId: "weather" },
  "pomodoro-focus": {
    id: "pomodoro-focus",
    label: "番茄专注",
    iconName: "timer",
    moduleId: "pomodoro-focus",
  },
  "health-reminder": {
    id: "health-reminder",
    label: "健康提醒",
    iconName: "droplet",
    moduleId: "health-reminder",
  },
  "clipboard-shelf": {
    id: "clipboard-shelf",
    label: "剪贴板与暂存架",
    iconName: "clipboard",
    moduleId: "clipboard-shelf",
  },
};

const LS_ISLAND_LYRICS = "hanbao.islandLyrics";
const LS_SAVED_CITIES = "hanbao.savedCities";
const LS_TEMP_UNIT = "hanbao.tempUnit";
const LS_DEFAULT_LYRICS_SPLIT = "hanbao.defaultLyricsSplit";
const LS_LYRIC_OFFSET = "hanbao.lyricOffsetSecs";
const LS_SYS_CAPSULE_MODE = "hanbao.sysCapsuleMode";

let currentStep = 1;
let activeSection: SettingsSectionId = "general";
let snapshot: AppSnapshot | null = null;
let previewBot: BurgerCharacterInstance | null = null;
let settingsToast = "";
let avoidPickerOpen = false;
let avoidLoading = false;
let avoidCandidates: AvoidAppEntry[] = [];
let avoidSearch = "";

const pageTitle = document.getElementById("page-title") as HTMLElement;
const pageSubtitle = document.getElementById("page-subtitle") as HTMLElement;
const statusNote = document.getElementById("status-note") as HTMLElement;
const btnThemeLight = document.getElementById("btn-theme-light") as HTMLButtonElement;
const btnThemeConsole = document.getElementById("btn-theme-console") as HTMLButtonElement;
const btnCloseTop = document.getElementById("btn-close-top") as HTMLButtonElement;

const wizardShell = document.getElementById("wizard-shell") as HTMLElement;
const stepTabs = Array.from(document.querySelectorAll<HTMLButtonElement>(".step-tab"));
const stepPanes = Array.from(document.querySelectorAll<HTMLElement>(".step-pane"));
const btnPrev = document.getElementById("btn-prev") as HTMLButtonElement;
const btnNext = document.getElementById("btn-next") as HTMLButtonElement;
const btnFinish = document.getElementById("btn-finish") as HTMLButtonElement;
const btnSkip = document.getElementById("btn-skip") as HTMLButtonElement;

const settingsShell = document.getElementById("settings-shell") as HTMLElement;
const sidebarScroll = document.getElementById("sidebar-scroll") as HTMLElement;
const sidebarFooter = document.getElementById("sidebar-footer") as HTMLElement;
const settingsMain = document.getElementById("settings-main") as HTMLElement;

function escapeHtml(raw: string): string {
  return raw
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function isWizardMode(): boolean {
  return snapshot ? !snapshot.config.onboarding_completed : false;
}

function renderThemeButtons(theme: UiTheme) {
  btnThemeLight.innerHTML = icon("themeLight", 13);
  btnThemeConsole.innerHTML = icon("themeDark", 13);
  btnThemeLight.classList.toggle("is-active", theme === "light");
  btnThemeConsole.classList.toggle("is-active", theme === "console");
}

function switchHtml(id: string, on: boolean, label: string, dataAttr = ""): string {
  return `<button ${id ? `id="${id}"` : ""} ${dataAttr} class="np-switch${on ? " on" : ""}"><span class="np-led${on ? " is-live" : ""}"></span><span>${escapeHtml(label)}</span></button>`;
}

function shortcutHtml(raw: string): string {
  const parts = raw
    .split("+")
    .map((p) => p.trim())
    .filter(Boolean);
  const list = parts.length > 0 ? parts : ["Alt", "Space"];
  return `<span class="kbd-group">${list.map((p) => `<kbd class="np-kbd">${escapeHtml(p)}</kbd>`).join("<span>+</span>")}</span>`;
}

function showToast(msg: string) {
  settingsToast = msg;
  const el = document.getElementById("sec-toast");
  if (el) el.textContent = msg;
  window.setTimeout(() => {
    if (settingsToast === msg) {
      settingsToast = "";
      const cur = document.getElementById("sec-toast");
      if (cur) cur.textContent = "";
    }
  }, 1800);
}

function updateGeneralPatch(patch: Record<string, unknown>) {
  if (!snapshot) return;
  Object.assign(snapshot.config.general, patch);
  void invoke("update_general_settings", { patch });
}

function getOrderedFeatureIds(): string[] {
  const defaults = [
    "sysinfo",
    "wireless-battery",
    "media-smtc",
    "weather",
    "pomodoro-focus",
    "health-reminder",
    "clipboard-shelf",
  ];
  const saved = snapshot?.config.general.page_order ?? [];
  const valid = saved.filter((id) => FEATURE_META[id]);
  for (const id of defaults) {
    if (!valid.includes(id)) valid.push(id);
  }
  return valid;
}

function getSavedCities(): string[] {
  try {
    const raw = localStorage.getItem(LS_SAVED_CITIES);
    const parsed = raw ? (JSON.parse(raw) as unknown) : [];
    if (Array.isArray(parsed)) {
      return parsed.filter((x): x is string => typeof x === "string" && x.trim().length > 0).slice(0, 6);
    }
  } catch {
    // ignore
  }
  return [];
}

function removeSavedCity(city: string) {
  const next = getSavedCities().filter((c) => c !== city);
  localStorage.setItem(LS_SAVED_CITIES, JSON.stringify(next));
}

async function mountPreviewBot(svgId = "preview-bot") {
  const svg = document.getElementById(svgId) as unknown as SVGSVGElement | null;
  if (!svg || !snapshot) return;
  if (previewBot) {
    try {
      previewBot.destroy();
    } catch {
      // ignore
    }
    previewBot = null;
  }
  try {
    const BurgerCharacter = await loadBurgerRuntime();
    previewBot = new BurgerCharacter(svg, {
      state: "idle",
      palette: snapshot.config.pet.palette,
      followPointer: true,
      pauseOffscreen: true,
    });
  } catch (err) {
    console.warn("[hanbao-settings] preview runtime warning:", err);
  }
}

function renderPaletteCardsHtml(selected: PaletteId): string {
  return PALETTES.map((pal) => {
    const gradCss = `linear-gradient(90deg, ${pal.gradient[0]} 0%, ${pal.gradient[1]} 52%, ${pal.gradient[2]} 100%)`;
    return `
      <button class="palette-card${pal.id === selected ? " selected" : ""}" data-palette="${pal.id}">
        <div class="palette-top">
          <span class="swatch" style="background:${pal.bun};border-color:${pal.lettuce}"></span>
          <div class="palette-meta">
            <div class="palette-name">${escapeHtml(pal.name)}</div>
            <div class="palette-code">${escapeHtml(pal.id.toUpperCase())}</div>
          </div>
          <span class="np-tag${pal.id === selected ? " is-live" : ""}">${pal.code}</span>
        </div>
        <div class="palette-bar" style="background:${gradCss}"></div>
      </button>
    `;
  }).join("");
}

function bindAppearanceHandlers(container: HTMLElement) {
  container.querySelectorAll<HTMLButtonElement>("[data-palette]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const pal = btn.dataset.palette as PaletteId;
      if (!pal || !snapshot) return;
      snapshot.config.pet.palette = pal;
      applyBurgerTheme(pal);
      previewBot?.setPalette(pal);
      container.querySelectorAll<HTMLButtonElement>("[data-palette]").forEach((b) => {
        const sel = b.dataset.palette === pal;
        b.classList.toggle("selected", sel);
        b.querySelector(".np-tag")?.classList.toggle("is-live", sel);
      });
      void invoke("set_palette", { palette: pal });
    });
  });

  const slider = container.querySelector<HTMLInputElement>("#pet-size-slider");
  const sizeLabel = container.querySelector<HTMLElement>("#pet-size-label");
  const scaleTag = container.querySelector<HTMLElement>("#preview-scale-tag");
  slider?.addEventListener("input", () => {
    const val = Number(slider.value);
    if (sizeLabel) sizeLabel.textContent = `${val} px`;
    if (scaleTag) scaleTag.textContent = `SCALE: ${val} PX`;
    if (snapshot) snapshot.config.pet.size_px = val;
    void invoke("set_pet_size", { sizePx: val });
  });

  const fpsSel = container.querySelector<HTMLSelectElement>("#pet-fps-select");
  fpsSel?.addEventListener("change", () => {
    const fps = Number(fpsSel.value);
    if (snapshot) snapshot.config.pet.idle_fps = fps;
    void invoke("set_idle_fps", { fps });
  });

  container.querySelector("#btn-reset-pos")?.addEventListener("click", () => {
    void invoke("reset_pet_position");
    showToast("已将汉堡复位至屏幕中央");
  });
}

function renderModulesGridHtml(): string {
  if (!snapshot) return "";
  return snapshot.modules
    .map((mod) => {
      const statusText = mod.manifest.coming_soon
        ? mod.manifest.phase.toUpperCase()
        : mod.enabled
          ? mod.running
            ? "ACTIVE"
            : "ENABLED"
          : "STANDBY";
      return `
        <div class="mod-card${mod.manifest.coming_soon ? " coming-soon" : ""}">
          <div>
            <div class="mod-top">
              <div>
                <div class="mod-name">${escapeHtml(mod.manifest.name)}</div>
                <div class="mod-meta">${escapeHtml(mod.manifest.phase)} · ${escapeHtml(mod.manifest.overhead_hint)}</div>
              </div>
              <span class="np-tag${!mod.manifest.coming_soon && mod.enabled ? " is-live" : ""}">
                <span class="np-led${!mod.manifest.coming_soon && mod.enabled ? " is-live" : ""}"></span>
                <span>${statusText}</span>
              </span>
            </div>
            <div class="mod-desc">${escapeHtml(mod.manifest.description)}</div>
          </div>
          <div style="display:flex;justify-content:flex-end">
            ${
              mod.manifest.coming_soon
                ? `<span class="np-tag">SCHEDULED</span>`
                : `<button class="np-switch${mod.enabled ? " on" : ""}" data-mod-toggle="${escapeHtml(mod.manifest.id)}"><span class="np-led${mod.enabled ? " is-live" : ""}"></span><span>${mod.enabled ? "已开启" : "已关闭"}</span></button>`
            }
          </div>
        </div>
      `;
    })
    .join("");
}

function bindModulesHandlers(container: HTMLElement) {
  container.querySelectorAll<HTMLButtonElement>("[data-mod-toggle]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (!snapshot) return;
      const id = btn.dataset.modToggle;
      const mod = snapshot.modules.find((m) => m.manifest.id === id);
      if (!id || !mod) return;
      const nextEnabled = !mod.enabled;
      if (nextEnabled) {
        const hidden = snapshot.config.general.hidden_sidebar_modules ?? [];
        if (hidden.includes(id)) {
          updateGeneralPatch({
            hidden_sidebar_modules: hidden.filter((x) => x !== id),
          });
        }
      }
      void invoke("set_module_enabled", { moduleId: id, enabled: nextEnabled });
    });
  });
}

/* ================================================================
   WIZARD MODE RENDERING (First Launch 3 Steps)
   ================================================================ */

function setWizardStep(step: number) {
  currentStep = Math.max(1, Math.min(3, step));
  for (const tab of stepTabs) {
    tab.classList.toggle("active", Number(tab.dataset.step) === currentStep);
  }
  for (const pane of stepPanes) {
    pane.classList.toggle("active", Number(pane.dataset.pane) === currentStep);
  }
  btnPrev.disabled = currentStep === 1;
  btnNext.style.display = currentStep === 3 ? "none" : "inline-flex";
  btnFinish.style.display = currentStep === 3 ? "inline-flex" : "none";
}

function renderWizardView() {
  if (!snapshot) return;
  wizardShell.style.display = "flex";
  settingsShell.style.display = "none";
  btnCloseTop.style.display = "none";
  pageTitle.textContent = "汉堡桌宠 · 新手引导";
  pageSubtitle.textContent = "3 步带你领养汉堡桌宠并按需挑选功能模块";
  statusNote.textContent = "MODE: BRIEFING";

  const sz = snapshot.config.pet.size_px || 220;
  const fps = snapshot.config.pet.idle_fps || 30;

  const p1 = document.getElementById("wiz-pane-1") as HTMLElement;
  p1.innerHTML = `
    <div class="adopt-layout">
      <div>
        <div class="preview-shell">
          <div class="preview-box np-ticks">
            <div class="preview-reticle" aria-hidden="true"></div>
            <span class="preview-tag-tl">LIVE SVG</span>
            <span class="preview-tag-br" id="preview-scale-tag">SCALE: ${sz} PX</span>
            <svg id="preview-bot" role="img" aria-label="汉堡预览"></svg>
          </div>
        </div>
        <div style="display:flex;gap:8px;margin-top:8px">
          <button id="btn-reset-pos" class="np-btn" style="flex:1">回到屏幕中央</button>
        </div>
      </div>
      <div>
        <div style="margin-bottom:8px">
          <h3 style="margin:0 0 2px;font-size:14px">汉堡配色与形态校准</h3>
          <p class="sec-row-desc">桌面悬浮汉堡与灵动岛将实时同步该套主题色。</p>
        </div>
        <div class="palette-grid">${renderPaletteCardsHtml(snapshot.config.pet.palette)}</div>
        <div class="pet-controls">
          <div class="mini-setting">
            <div style="display:flex;justify-content:space-between;align-items:center">
              <span style="font-weight:600">桌宠尺寸</span>
              <strong class="np-mono" id="pet-size-label">${sz} px</strong>
            </div>
            <input id="pet-size-slider" class="np-range" type="range" min="140" max="300" step="10" value="${sz}" />
          </div>
          <div class="mini-setting">
            <div style="display:flex;justify-content:space-between;align-items:center">
              <span style="font-weight:600">静置节能帧率</span>
              <select id="pet-fps-select" class="ctrl-select">
                <option value="10" ${fps === 10 ? "selected" : ""}>10 FPS</option>
                <option value="20" ${fps === 20 ? "selected" : ""}>20 FPS</option>
                <option value="30" ${fps === 30 ? "selected" : ""}>30 FPS (推荐)</option>
                <option value="60" ${fps === 60 ? "selected" : ""}>60 FPS</option>
              </select>
            </div>
          </div>
        </div>
      </div>
    </div>
    <div class="practice-list" style="margin-top:12px">
      ${[
        ["drag", "01", "按住汉堡自由拖动位置", "不抢当前打字焦点；灵动岛向外拖出 68px 变回汉堡", snapshot.onboarding_progress.dragged],
        ["poke", "02", "单击或双击汉堡互动", "单击跳起冒星星，双击旋转特技", snapshot.onboarding_progress.poked],
        ["morph", "03", "拖到屏幕边缘停靠为灵动岛", "悬停或点击展开全部小组件", snapshot.onboarding_progress.morphed],
      ]
        .map(
          ([id, idx, title, desc, done]) => `
          <div class="task-item${done ? " done" : ""}">
            <div class="task-left">
              <div class="check-badge">${done ? icon("check", 13) : idx}</div>
              <div>
                <div class="sec-row-title">${title}</div>
                <div class="sec-row-desc">${desc}</div>
              </div>
            </div>
            ${
              id === "morph"
                ? `<button id="btn-try-morph" class="np-btn is-primary">立即停靠并展开体验</button>`
                : `<span class="np-tag${done ? " is-live" : ""}">${done ? "VERIFIED" : "PENDING"}</span>`
            }
          </div>
        `
        )
        .join("")}
    </div>
  `;
  bindAppearanceHandlers(p1);
  p1.querySelector("#btn-try-morph")?.addEventListener("click", () => {
    void invoke("report_pet_interaction", { action: "morph" });
    void invoke("toggle_island");
  });
  void mountPreviewBot("preview-bot");

  const p2 = document.getElementById("wiz-pane-2") as HTMLElement;
  p2.innerHTML = `
    <div class="modules-banner">${icon("cpu", 14)} <span>统一模块中心：<strong>关闭的模块会立即停止后台采集线程，零 CPU / 内存占用</strong>。</span></div>
    <div class="modules-grid">${renderModulesGridHtml()}</div>
  `;
  bindModulesHandlers(p2);

  const p3 = document.getElementById("wiz-pane-3") as HTMLElement;
  const g = snapshot.config.general;
  p3.innerHTML = `
    <div class="sec-card">
      <div class="sec-row">
        <div><div class="sec-row-title">开机自启动</div><div class="sec-row-desc">登录 Windows 后自动启动汉堡桌宠</div></div>
        ${switchHtml("wiz-autostart", g.autostart, g.autostart ? "已开启" : "已关闭")}
      </div>
      <div class="sec-row">
        <div><div class="sec-row-title">汉堡与灵动岛同时出现</div><div class="sec-row-desc">开启后两者共存；关闭则拖到边缘变形</div></div>
        ${switchHtml("wiz-coexist", g.coexistence_mode, g.coexistence_mode ? "同时出现" : "仅出现一个")}
      </div>
      <div class="sec-row">
        <div><div class="sec-row-title">全局快捷键</div><div class="sec-row-desc">随时展开 / 收起灵动岛</div></div>
        ${shortcutHtml(g.toggle_island_shortcut)}
      </div>
    </div>
  `;
  p3.querySelector("#wiz-autostart")?.addEventListener("click", () => {
    if (!snapshot) return;
    void invoke("set_autostart", { enabled: !snapshot.config.general.autostart });
  });
  p3.querySelector("#wiz-coexist")?.addEventListener("click", () => {
    if (!snapshot) return;
    void invoke("set_coexistence_mode", { enabled: !snapshot.config.general.coexistence_mode });
  });
}

/* ================================================================
   SETTINGS MODE RENDERING (Daozai Left Sidebar + Right Cards)
   ================================================================ */

function renderSidebar() {
  if (!snapshot) return;
  const modMap = new Map(snapshot.modules.map((m) => [m.manifest.id, m]));
  const hiddenSidebar = new Set(snapshot.config.general.hidden_sidebar_modules ?? []);
  const featureItems = getOrderedFeatureIds()
    .filter((id) => !hiddenSidebar.has(id))
    .map((id) => FEATURE_META[id])
    .filter((x): x is SidebarItem => Boolean(x));

  const renderGroup = (title: string, items: SidebarItem[]) => {
    if (items.length === 0) return "";
    const rows = items
      .map((item) => {
        const active = activeSection === item.id;
        const mod = item.moduleId ? modMap.get(item.moduleId) : undefined;
        const led = mod
          ? `<span class="np-led${mod.enabled ? " is-live" : ""}" title="${mod.enabled ? "已开启" : "已关闭"}"></span>`
          : "";
        return `
          <button class="nav-row${active ? " is-active" : ""}" data-nav-sec="${item.id}">
            <span class="nav-row-left">
              ${icon(item.iconName, 14)}
              <span class="nav-row-label">${escapeHtml(item.label)}</span>
            </span>
            ${led}
          </button>
        `;
      })
      .join("");
    return `<div class="sidebar-group-label">${title}</div>${rows}`;
  };

  sidebarScroll.innerHTML =
    renderGroup("汉堡与岛", SYSTEM_NAV) + renderGroup("功能模块", featureItems);

  sidebarFooter.innerHTML = `
    <button class="nav-row${activeSection === "about" ? " is-active" : ""}" data-nav-sec="about">
      <span class="nav-row-left">${icon("info", 14)}<span class="nav-row-label">关于</span></span>
    </button>
  `;

  document.querySelectorAll<HTMLButtonElement>("[data-nav-sec]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const next = btn.dataset.navSec as SettingsSectionId;
      if (next && next !== activeSection) {
        activeSection = next;
        renderSettingsView();
      }
    });
  });
}

function renderFeatureHeaderCard(mod: ModuleStatus, iconName: IconName): string {
  return `
    <div class="feature-header-card">
      <div class="feature-header-left">
        <div class="feature-icon-box">${icon(iconName, 18)}</div>
        <div style="min-width:0">
          <div style="display:flex;align-items:center;gap:8px">
            <strong style="font-size:14px;color:var(--np-ink-strong)">${escapeHtml(mod.manifest.name)}</strong>
            <span class="np-tag${mod.enabled ? " is-live" : ""}">${mod.enabled ? "已开启" : "已关闭"}</span>
          </div>
          <div class="sec-row-desc">${escapeHtml(mod.manifest.description)}</div>
        </div>
      </div>
      ${switchHtml(`feat-toggle-${mod.manifest.id}`, mod.enabled, mod.enabled ? "已开启" : "点击开启")}
    </div>
  `;
}

function bindFeatureHeaderToggle(modId: string) {
  settingsMain
    .querySelector<HTMLButtonElement>(`#feat-toggle-${modId}`)
    ?.addEventListener("click", () => {
      if (!snapshot) return;
      const mod = snapshot.modules.find((m) => m.manifest.id === modId);
      if (!mod) return;
      void invoke("set_module_enabled", { moduleId: modId, enabled: !mod.enabled });
    });
}

function renderSettingsMain() {
  if (!snapshot) return;
  const g = snapshot.config.general;
  const modMap = new Map(snapshot.modules.map((m) => [m.manifest.id, m]));
  const theme = getUiTheme();

  if (activeSection === "general") {
    const avoidApps = g.avoid_apps ?? [];
    const avoidOn = Boolean(g.auto_avoid);
    const avoidFullscreen = g.avoid_fullscreen !== false;
    const avoidBrowsers = g.avoid_browsers !== false;
    const hideCapture = Boolean(g.hide_from_capture);
    const avoidAddedSet = new Set(avoidApps.map((a) => a.process_name.toLowerCase()));
    const q = avoidSearch.trim().toLowerCase();
    const filteredCandidates = avoidCandidates.filter(
      (c) =>
        !q ||
        c.display_name.toLowerCase().includes(q) ||
        c.process_name.toLowerCase().includes(q)
    );

    const avoidChipsHtml =
      avoidApps.length > 0
        ? `<div class="avoid-chips">${avoidApps
            .map(
              (a) => `
              <span class="avoid-chip" title="${escapeHtml(a.process_name)}">
                <span>${escapeHtml(a.display_name)}</span>
                <button class="avoid-chip-rm" data-avoid-rm="${escapeHtml(a.process_name)}" title="移除">×</button>
              </span>
            `
            )
            .join("")}</div>`
        : `<div class="sec-row-desc" style="padding:2px 0 8px">暂无自定义应用，点击右侧按钮从正在运行的窗口中添加</div>`;

    const avoidPickerHtml = avoidPickerOpen
      ? `
        <div class="avoid-picker">
          <div style="display:flex;gap:6px;align-items:center">
            <input id="avoid-search-inp" class="np-input" style="flex:1;padding:4px 8px;font-size:11.5px" placeholder="搜索正在运行的应用…" value="${escapeHtml(avoidSearch)}" />
            <button id="btn-avoid-refresh" class="np-btn mini">${icon("refresh", 11)} 刷新</button>
            <button id="btn-avoid-close" class="np-btn mini">收起</button>
          </div>
          <div class="avoid-picker-list">
            ${
              avoidLoading
                ? `<div class="sec-row-desc" style="padding:6px 2px">正在读取运行中的应用列表…</div>`
                : filteredCandidates.length === 0
                  ? `<div class="sec-row-desc" style="padding:6px 2px">未找到匹配的可见窗口应用</div>`
                  : filteredCandidates
                      .map((c) => {
                        const added = avoidAddedSet.has(c.process_name.toLowerCase());
                        return `
                          <div class="avoid-picker-item">
                            <div style="min-width:0">
                              <strong style="color:var(--np-ink-strong)">${escapeHtml(c.display_name)}</strong>
                              <span class="np-mono muted" style="font-size:10px;margin-left:6px">${escapeHtml(c.process_name)}</span>
                            </div>
                            <button class="np-btn mini${added ? "" : " is-primary"}" data-avoid-add="${escapeHtml(c.process_name)}" data-avoid-name="${escapeHtml(c.display_name)}" ${added ? "disabled" : ""}>${added ? "已添加" : "添加"}</button>
                          </div>
                        `;
                      })
                      .join("")
            }
          </div>
        </div>
      `
      : "";

    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">通用</h2>
        <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
      </div>

      <div class="sec-label">设置页外观</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">主题色温</div>
            <div class="sec-row-desc">切换日间印刷质感与深空暗色控制台主题，灵动岛实时同步</div>
          </div>
          <div class="theme-seg">
            <button id="sec-theme-light" class="theme-seg-btn${theme === "light" ? " is-active" : ""}">${icon("themeLight", 12)} 亮色</button>
            <button id="sec-theme-console" class="theme-seg-btn${theme === "console" ? " is-active" : ""}">${icon("themeDark", 12)} 暗色</button>
          </div>
        </div>
      </div>

      <div class="sec-label">隐私与自动避让</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">在截图和录屏中隐藏</div>
            <div class="sec-row-desc">通过 Windows 窗口显示亲和性将桌面汉堡与灵动岛从截图、录屏和屏幕共享中排除</div>
          </div>
          ${switchHtml("set-hide-capture", hideCapture, hideCapture ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">自动避让</div>
            <div class="sec-row-desc">以下应用或全屏窗口遮住灵动岛时，胶囊自动收成主题色细线</div>
          </div>
          ${switchHtml("set-auto-avoid", avoidOn, avoidOn ? "已开启" : "已关闭")}
        </div>
        <div class="sec-subrows${avoidOn ? "" : " is-disabled"}">
          <div class="sec-row" style="border-top:1px solid var(--np-rule)">
            <div>
              <div class="sec-row-title">全屏应用与游戏</div>
              <div class="sec-row-desc">检测到全屏应用或全屏播放时自动避让</div>
            </div>
            ${switchHtml("set-avoid-fullscreen", avoidFullscreen, avoidFullscreen ? "已开启" : "已关闭")}
          </div>
          <div class="sec-row" style="border-top:1px solid var(--np-rule)">
            <div>
              <div class="sec-row-title">常用浏览器</div>
              <div class="sec-row-desc">前台浏览器（Chrome / Edge / Firefox 等）窗口覆盖灵动岛时自动避让</div>
            </div>
            ${switchHtml("set-avoid-browsers", avoidBrowsers, avoidBrowsers ? "已开启" : "已关闭")}
          </div>
          <div class="sec-row" style="border-top:1px solid var(--np-rule);padding-bottom:6px">
            <div>
              <div class="sec-row-title">自定义避让应用</div>
              <div class="sec-row-desc">指定窗口遮住灵动岛时自动收缩为细线</div>
            </div>
            <button id="btn-avoid-add-open" class="np-btn mini">${avoidPickerOpen ? "收起列表" : "＋ 添加应用"}</button>
          </div>
          ${avoidChipsHtml}
          ${avoidPickerHtml}
        </div>
      </div>

      <div class="sec-label">时间与日期格式</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">时间制式</div>
            <div class="sec-row-desc">选择灵动岛胶囊时钟使用 24 小时制或 12 小时制</div>
          </div>
          <div class="theme-seg">
            <button id="sec-clk-24" class="theme-seg-btn${!g.clock_12h ? " is-active" : ""}">24 小时</button>
            <button id="sec-clk-12" class="theme-seg-btn${g.clock_12h ? " is-active" : ""}">12 小时</button>
          </div>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">显示秒数</div>
            <div class="sec-row-desc">胶囊时钟精确到秒（如 14:32:08）</div>
          </div>
          ${switchHtml("sec-clk-sec", Boolean(g.clock_seconds), g.clock_seconds ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">日期常驻</div>
            <div class="sec-row-desc">在收起态横向胶囊时钟前显示月/日（如 12/3）</div>
          </div>
          ${switchHtml("sec-cap-date", Boolean(g.show_date_in_capsule), g.show_date_in_capsule ? "已开启" : "已关闭")}
        </div>
      </div>

      <div class="sec-label">启动与形态</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">汉堡与灵动岛同时出现</div>
            <div class="sec-row-desc">开启：桌面汉堡与边缘灵动岛共存；关闭：拖到屏幕边缘变形为胶囊，向外拖出变回汉堡</div>
          </div>
          ${switchHtml("set-coexist", g.coexistence_mode, g.coexistence_mode ? "同时出现" : "仅出现一个")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">开机自启动</div>
            <div class="sec-row-desc">登录 Windows 后自动启动汉堡桌宠</div>
          </div>
          ${switchHtml("set-autostart", g.autostart, g.autostart ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">全局展开 / 收起快捷键</div>
            <div class="sec-row-desc">在任意应用前快速呼出或收起灵动岛</div>
          </div>
          ${shortcutHtml(g.toggle_island_shortcut)}
        </div>
      </div>
    `;
    const loadRunningApps = async () => {
      avoidLoading = true;
      renderSettingsMain();
      try {
        avoidCandidates = await invoke<AvoidAppEntry[]>("list_running_apps");
      } catch {
        avoidCandidates = [];
      }
      avoidLoading = false;
      renderSettingsMain();
    };
    settingsMain.querySelector("#sec-theme-light")?.addEventListener("click", () => {
      setUiTheme("light");
      renderSettingsMain();
    });
    settingsMain.querySelector("#sec-theme-console")?.addEventListener("click", () => {
      setUiTheme("console");
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-hide-capture")?.addEventListener("click", () => {
      updateGeneralPatch({ hide_from_capture: !hideCapture });
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-auto-avoid")?.addEventListener("click", () => {
      updateGeneralPatch({ auto_avoid: !avoidOn });
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-avoid-fullscreen")?.addEventListener("click", () => {
      updateGeneralPatch({ avoid_fullscreen: !avoidFullscreen });
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-avoid-browsers")?.addEventListener("click", () => {
      updateGeneralPatch({ avoid_browsers: !avoidBrowsers });
      renderSettingsMain();
    });
    settingsMain.querySelector("#btn-avoid-add-open")?.addEventListener("click", () => {
      avoidPickerOpen = !avoidPickerOpen;
      if (avoidPickerOpen) {
        void loadRunningApps();
      } else {
        renderSettingsMain();
      }
    });
    settingsMain.querySelector("#btn-avoid-close")?.addEventListener("click", () => {
      avoidPickerOpen = false;
      renderSettingsMain();
    });
    settingsMain.querySelector("#btn-avoid-refresh")?.addEventListener("click", () => {
      void loadRunningApps();
    });
    settingsMain.querySelector<HTMLInputElement>("#avoid-search-inp")?.addEventListener("input", (e) => {
      avoidSearch = (e.target as HTMLInputElement).value;
      const list = settingsMain.querySelector(".avoid-picker-list");
      if (list) {
        const q2 = avoidSearch.trim().toLowerCase();
        const items = avoidCandidates.filter(
          (c) => !q2 || c.display_name.toLowerCase().includes(q2) || c.process_name.toLowerCase().includes(q2)
        );
        list.innerHTML =
          items.length === 0
            ? `<div class="sec-row-desc" style="padding:6px 2px">未找到匹配的可见窗口应用</div>`
            : items
                .map((c) => {
                  const added = avoidAddedSet.has(c.process_name.toLowerCase());
                  return `
                    <div class="avoid-picker-item">
                      <div style="min-width:0">
                        <strong style="color:var(--np-ink-strong)">${escapeHtml(c.display_name)}</strong>
                        <span class="np-mono muted" style="font-size:10px;margin-left:6px">${escapeHtml(c.process_name)}</span>
                      </div>
                      <button class="np-btn mini${added ? "" : " is-primary"}" data-avoid-add="${escapeHtml(c.process_name)}" data-avoid-name="${escapeHtml(c.display_name)}" ${added ? "disabled" : ""}>${added ? "已添加" : "添加"}</button>
                    </div>
                  `;
                })
                .join("");
        bindAvoidAddButtons();
      }
    });
    const bindAvoidAddButtons = () => {
      settingsMain.querySelectorAll<HTMLButtonElement>("[data-avoid-add]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const proc = btn.dataset.avoidAdd!;
          const name = btn.dataset.avoidName || proc;
          if (!avoidAddedSet.has(proc.toLowerCase())) {
            const next = [...avoidApps, { process_name: proc, display_name: name }];
            updateGeneralPatch({ avoid_apps: next });
            renderSettingsMain();
          }
        });
      });
    };
    bindAvoidAddButtons();
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-avoid-rm]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const proc = btn.dataset.avoidRm!.toLowerCase();
        updateGeneralPatch({
          avoid_apps: avoidApps.filter((a) => a.process_name.toLowerCase() !== proc),
        });
        renderSettingsMain();
      });
    });
    settingsMain.querySelector("#sec-clk-24")?.addEventListener("click", () => {
      updateGeneralPatch({ clock_12h: false });
      renderSettingsMain();
    });
    settingsMain.querySelector("#sec-clk-12")?.addEventListener("click", () => {
      updateGeneralPatch({ clock_12h: true });
      renderSettingsMain();
    });
    settingsMain.querySelector("#sec-clk-sec")?.addEventListener("click", () => {
      updateGeneralPatch({ clock_seconds: !g.clock_seconds });
      renderSettingsMain();
    });
    settingsMain.querySelector("#sec-cap-date")?.addEventListener("click", () => {
      updateGeneralPatch({ show_date_in_capsule: !g.show_date_in_capsule });
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-coexist")?.addEventListener("click", () => {
      void invoke("set_coexistence_mode", { enabled: !g.coexistence_mode });
    });
    settingsMain.querySelector("#set-autostart")?.addEventListener("click", () => {
      void invoke("set_autostart", { enabled: !g.autostart });
    });
    return;
  }

  if (activeSection === "appearance") {
    const sz = snapshot.config.pet.size_px || 220;
    const fps = snapshot.config.pet.idle_fps || 30;
    const mascotOn = g.show_mascot_in_capsule !== false;
    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">外观</h2>
        <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
      </div>

      <div class="sec-label">岛体显示</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">极简刘海模式</div>
            <div class="sec-row-desc">收起时隐藏内容仅显示一条精致窄条，鼠标悬停或点击立刻展开完整面板</div>
          </div>
          ${switchHtml("set-minimal", Boolean(g.minimal_capsule), g.minimal_capsule ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">灵动岛吉祥物表情脸</div>
            <div class="sec-row-desc">在收起态胶囊内展示汉堡双眸，跟随桌面鼠标视线移动，听歌/专注/提醒时同步表情</div>
          </div>
          ${switchHtml("set-cap-mascot", mascotOn, mascotOn ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">OLED 像素偏移</div>
            <div class="sec-row-desc">收起静止时沿停靠边每 45 秒缓慢微移 1 像素（±3px），减轻 OLED 屏幕静态显示残影，不改动保存的位置</div>
          </div>
          ${switchHtml("set-oled-shift", Boolean(g.oled_pixel_shift), g.oled_pixel_shift ? "已开启" : "已关闭")}
        </div>
      </div>

      <div class="sec-label">汉堡配色与形态校准</div>
      <div class="adopt-layout">
        <div>
          <div class="preview-shell">
            <div class="preview-box np-ticks">
              <div class="preview-reticle" aria-hidden="true"></div>
              <span class="preview-tag-tl">LIVE SVG</span>
              <span class="preview-tag-br" id="preview-scale-tag">SCALE: ${sz} PX</span>
              <svg id="preview-bot" role="img" aria-label="汉堡预览"></svg>
            </div>
          </div>
          <div style="display:flex;gap:8px;margin-top:8px">
            <button id="btn-reset-pos" class="np-btn" style="flex:1">回到屏幕中央</button>
          </div>
        </div>
        <div>
          <div class="palette-grid">${renderPaletteCardsHtml(snapshot.config.pet.palette)}</div>
          <div class="pet-controls">
            <div class="mini-setting">
              <div style="display:flex;justify-content:space-between;align-items:center">
                <span style="font-weight:600">桌宠尺寸</span>
                <strong class="np-mono" id="pet-size-label">${sz} px</strong>
              </div>
              <input id="pet-size-slider" class="np-range" type="range" min="140" max="300" step="10" value="${sz}" />
            </div>
            <div class="mini-setting">
              <div style="display:flex;justify-content:space-between;align-items:center">
                <span style="font-weight:600">静置节能帧率</span>
                <select id="pet-fps-select" class="ctrl-select">
                  <option value="10" ${fps === 10 ? "selected" : ""}>10 FPS</option>
                  <option value="20" ${fps === 20 ? "selected" : ""}>20 FPS</option>
                  <option value="30" ${fps === 30 ? "selected" : ""}>30 FPS (推荐)</option>
                  <option value="60" ${fps === 60 ? "selected" : ""}>60 FPS</option>
                </select>
              </div>
            </div>
          </div>
        </div>
      </div>
    `;
    settingsMain.querySelector("#set-minimal")?.addEventListener("click", () => {
      updateGeneralPatch({ minimal_capsule: !g.minimal_capsule });
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-cap-mascot")?.addEventListener("click", () => {
      updateGeneralPatch({ show_mascot_in_capsule: !mascotOn });
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-oled-shift")?.addEventListener("click", () => {
      updateGeneralPatch({ oled_pixel_shift: !g.oled_pixel_shift });
      renderSettingsMain();
    });
    bindAppearanceHandlers(settingsMain);
    void mountPreviewBot("preview-bot");
    return;
  }

  if (activeSection === "position") {
    const edge: DockEdge = snapshot.dock_edge || "top";
    const ratioPct = Math.round((snapshot.dock_ratio ?? 0.5) * 100);
    const isSide = edge === "left" || edge === "right";
    const posLabel =
      ratioPct === 50
        ? "居中 (50%)"
        : ratioPct < 50
          ? `${isSide ? "偏上" : "偏左"} ${ratioPct}%`
          : `${isSide ? "偏下" : "偏右"} ${ratioPct}%`;

    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">位置</h2>
        <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
      </div>

      <div class="sec-label">灵动岛停靠位置</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">停靠边缘</div>
            <div class="sec-row-desc">上下停靠为横向灵动岛；左右停靠自动转为竖向胶囊并支持侧边拖拽</div>
          </div>
          <div class="theme-seg">
            ${(["top", "bottom", "left", "right"] as DockEdge[])
              .map((e) => {
                const name = e === "top" ? "顶部" : e === "bottom" ? "底部" : e === "left" ? "左侧" : "右侧";
                return `<button class="theme-seg-btn${edge === e ? " is-active" : ""}" data-dock-edge="${e}">${name}</button>`;
              })
              .join("")}
          </div>
        </div>

        <div class="sec-row">
          <div>
            <div class="sec-row-title">${isSide ? "上下位置偏移" : "水平位置偏移"}</div>
            <div class="sec-row-desc">当前：${posLabel}（也可直接按住灵动岛胶囊或顶栏沿着屏幕边缘拖动）</div>
          </div>
          <div style="display:flex;align-items:center;gap:6px">
            <button id="btn-pos-dec" class="np-btn mini">${isSide ? "↑" : "←"}</button>
            <input id="dock-ratio-slider" class="np-range" style="width:128px" type="range" min="8" max="92" step="2" value="${ratioPct}" />
            <button id="btn-pos-inc" class="np-btn mini">${isSide ? "↓" : "→"}</button>
            <button id="btn-pos-center" class="np-btn mini" ${ratioPct === 50 ? "disabled" : ""}>居中</button>
          </div>
        </div>

        <div class="sec-row">
          <div>
            <div class="sec-row-title">多显示器与混合 DPI 自适应</div>
            <div class="sec-row-desc">自动锁定停靠时刻所在显示器的物理像素工作区，避免跨屏缩放偏移</div>
          </div>
          <span class="np-tag is-live">${snapshot.docked || g.coexistence_mode ? "已停靠" : "桌面形态"}</span>
        </div>
      </div>
    `;

    const commitPos = (nextEdge: DockEdge, nextPct: number) => {
      if (!snapshot) return;
      const ratio = Math.max(0.08, Math.min(0.92, nextPct / 100));
      snapshot.dock_edge = nextEdge;
      snapshot.dock_ratio = ratio;
      void invoke("set_dock_position", { edge: nextEdge, ratio });
      renderSettingsMain();
    };

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-dock-edge]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const nextEdge = btn.dataset.dockEdge as DockEdge;
        commitPos(nextEdge, 50);
      });
    });

    const slider = settingsMain.querySelector<HTMLInputElement>("#dock-ratio-slider");
    slider?.addEventListener("change", () => {
      commitPos(edge, Number(slider.value));
    });
    settingsMain.querySelector("#btn-pos-dec")?.addEventListener("click", () => {
      commitPos(edge, Math.max(8, ratioPct - 5));
    });
    settingsMain.querySelector("#btn-pos-inc")?.addEventListener("click", () => {
      commitPos(edge, Math.min(92, ratioPct + 5));
    });
    settingsMain.querySelector("#btn-pos-center")?.addEventListener("click", () => {
      commitPos(edge, 50);
    });
    return;
  }

  if (activeSection === "pages") {
    const layout: IslandLayoutMode = g.island_layout || "single";
    const showShortcuts = g.show_page_shortcuts !== false;
    const hideArrows = Boolean(g.hide_page_arrows);
    const hiddenSet = new Set(g.capsule_hidden_modules ?? []);
    const hiddenEntrySet = new Set(g.hidden_sidebar_modules ?? []);
    const orderedIds = getOrderedFeatureIds();
    const visibleEntryCount = orderedIds.filter((id) => !hiddenEntrySet.has(id)).length;

    const capsuleToggleRows = orderedIds
      .filter((id) => modMap.get(id)?.enabled)
      .map((id) => {
        const mod = modMap.get(id)!;
        const shown = !hiddenSet.has(id);
        return `
          <div class="sec-row">
            <div>
              <div class="sec-row-title">${escapeHtml(mod.manifest.name)}</div>
              <div class="sec-row-desc">在收起态胶囊芯片中显示状态摘要</div>
            </div>
            ${switchHtml("", shown, shown ? "显示" : "隐藏", `data-cap-vis="${escapeHtml(id)}"`)}
          </div>
        `;
      })
      .join("");

    const pageOrderRows = orderedIds
      .map((id) => {
        const mod = modMap.get(id);
        if (!mod) return "";
        const isHidden = hiddenEntrySet.has(id);
        const canHide = isHidden || visibleEntryCount > 1;
        const entryLabel = isHidden ? "显示入口" : mod.enabled ? "关闭并隐藏" : "隐藏入口";
        return `
          <div class="sec-row page-sort-row" data-sort-id="${escapeHtml(id)}">
            <div style="display:flex;align-items:center;gap:8px;min-width:0">
              <span class="drag-handle" title="按住拖动排序">${icon("grip", 14)}</span>
              <div style="min-width:0">
                <div class="sec-row-title">${escapeHtml(mod.manifest.name)} <span class="np-mono muted" style="font-size:10px">${escapeHtml(mod.manifest.overhead_hint)}</span></div>
                <div class="sec-row-desc">${escapeHtml(mod.manifest.description)}</div>
              </div>
            </div>
            <div style="display:flex;align-items:center;gap:6px;flex-shrink:0">
              <button class="np-btn mini" data-jump-sec="${escapeHtml(id)}">设置 ›</button>
              <button class="np-btn mini entry-vis-btn" data-toggle-entry="${escapeHtml(id)}" ${canHide ? "" : "disabled"} title="${canHide ? "控制左侧栏是否显示此功能入口" : "至少保留一个功能入口"}">${entryLabel}</button>
              ${switchHtml("", mod.enabled, mod.enabled ? "已开启" : "已关闭", `data-mod-toggle="${escapeHtml(id)}"`)}
            </div>
          </div>
        `;
      })
      .join("");

    settingsMain.innerHTML = `
      <h2 class="sec-page-title">页面管理</h2>

      <div class="sec-label">展开面板导览样式</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">展开详情视图</div>
            <div class="sec-row-desc">单页切换（默认）：单功能占满面板并带完整子视图；全功能列表：精简总览卡片</div>
          </div>
          <div class="theme-seg">
            <button id="sec-layout-single" class="theme-seg-btn${layout === "single" ? " is-active" : ""}">单页切换</button>
            <button id="sec-layout-grid" class="theme-seg-btn${layout === "grid" ? " is-active" : ""}">全功能列表</button>
          </div>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">底部快捷图标栏</div>
            <div class="sec-row-desc">在单页底部页码圆点旁显示各功能模块直达图标</div>
          </div>
          ${switchHtml("set-show-shortcuts", showShortcuts, showShortcuts ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">隐藏左右翻页箭头</div>
            <div class="sec-row-desc">隐藏单页两侧 ‹ › 箭头（仍支持鼠标滚轮、键盘方向键与底部圆点切换）</div>
          </div>
          ${switchHtml("set-hide-arrows", hideArrows, hideArrows ? "已隐藏" : "显示")}
        </div>
      </div>

      <div class="sec-label">岛上常驻芯片</div>
      <div class="sec-card">
        ${capsuleToggleRows || `<div class="sec-row"><div class="sec-row-desc">当前暂无已开启的功能模块</div></div>`}
      </div>

      <div class="sec-label">功能页面排序与入口管理（拖动左侧把手排序 · 关闭的模块零后台开销）</div>
      <div class="sec-card" id="page-sort-list">${pageOrderRows}</div>
    `;

    settingsMain.querySelector("#sec-layout-single")?.addEventListener("click", () => {
      void invoke("set_island_layout", { layout: "single" });
    });
    settingsMain.querySelector("#sec-layout-grid")?.addEventListener("click", () => {
      void invoke("set_island_layout", { layout: "grid" });
    });
    settingsMain.querySelector("#set-show-shortcuts")?.addEventListener("click", () => {
      updateGeneralPatch({ show_page_shortcuts: !showShortcuts });
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-hide-arrows")?.addEventListener("click", () => {
      updateGeneralPatch({ hide_page_arrows: !hideArrows });
      renderSettingsMain();
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-cap-vis]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.dataset.capVis!;
        const next = new Set(hiddenSet);
        if (next.has(id)) next.delete(id);
        else next.add(id);
        updateGeneralPatch({ capsule_hidden_modules: Array.from(next) });
        renderSettingsMain();
      });
    });

    const sortRows = Array.from(settingsMain.querySelectorAll<HTMLElement>(".page-sort-row"));
    let dragState: {
      srcId: string;
      srcEl: HTMLElement;
      startY: number;
      active: boolean;
      dropTargetId: string | null;
      dropAfter: boolean;
    } | null = null;

    const clearDropIndicators = () => {
      for (const r of sortRows) {
        r.classList.remove("is-dragging", "drop-before", "drop-after");
      }
    };

    const onSortPointerMove = (e: PointerEvent) => {
      if (!dragState) return;
      if (!dragState.active) {
        if (Math.abs(e.clientY - dragState.startY) < 4) return;
        dragState.active = true;
        dragState.srcEl.classList.add("is-dragging");
      }
      for (const r of sortRows) r.classList.remove("drop-before", "drop-after");
      dragState.dropTargetId = null;
      for (const r of sortRows) {
        const rect = r.getBoundingClientRect();
        if (e.clientY >= rect.top && e.clientY <= rect.bottom) {
          const id = r.dataset.sortId!;
          if (id !== dragState.srcId) {
            const after = e.clientY > rect.top + rect.height * 0.5;
            dragState.dropTargetId = id;
            dragState.dropAfter = after;
            r.classList.add(after ? "drop-after" : "drop-before");
          }
          break;
        }
      }
    };

    const onSortPointerUp = () => {
      window.removeEventListener("pointermove", onSortPointerMove);
      window.removeEventListener("pointerup", onSortPointerUp);
      window.removeEventListener("pointercancel", onSortPointerUp);
      if (!dragState) return;
      const { active, srcId, dropTargetId, dropAfter } = dragState;
      dragState = null;
      clearDropIndicators();
      if (active && dropTargetId && dropTargetId !== srcId) {
        const next = orderedIds.filter((x) => x !== srcId);
        let insertIdx = next.indexOf(dropTargetId);
        if (insertIdx >= 0) {
          if (dropAfter) insertIdx += 1;
          next.splice(insertIdx, 0, srcId);
          updateGeneralPatch({ page_order: next });
          renderSettingsView();
        }
      }
    };

    for (const row of sortRows) {
      row.addEventListener("pointerdown", (e) => {
        if (e.button !== 0) return;
        if ((e.target as HTMLElement).closest("button")) return;
        const srcId = row.dataset.sortId;
        if (!srcId) return;
        e.preventDefault();
        dragState = {
          srcId,
          srcEl: row,
          startY: e.clientY,
          active: false,
          dropTargetId: null,
          dropAfter: false,
        };
        window.addEventListener("pointermove", onSortPointerMove);
        window.addEventListener("pointerup", onSortPointerUp);
        window.addEventListener("pointercancel", onSortPointerUp);
      });
    }

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-toggle-entry]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.dataset.toggleEntry!;
        const mod = modMap.get(id);
        const nextHidden = new Set(hiddenEntrySet);
        if (nextHidden.has(id)) {
          nextHidden.delete(id);
        } else {
          nextHidden.add(id);
          if (mod?.enabled) {
            void invoke("set_module_enabled", { moduleId: id, enabled: false });
          }
        }
        updateGeneralPatch({ hidden_sidebar_modules: Array.from(nextHidden) });
        renderSettingsView();
      });
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-jump-sec]").forEach((btn) => {
      btn.addEventListener("click", () => {
        activeSection = btn.dataset.jumpSec as SettingsSectionId;
        renderSettingsView();
      });
    });
    bindModulesHandlers(settingsMain);
    return;
  }

  if (activeSection === "sysinfo") {
    const mod = modMap.get("sysinfo")!;
    const intervalMs = Number(snapshot.config.modules["sysinfo"]?.settings?.interval_ms ?? 2000);
    const capMode = (localStorage.getItem(LS_SYS_CAPSULE_MODE) || "cpu") as
      | "cpu"
      | "mem"
      | "both"
      | "rings"
      | "net";
    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">系统性能</h2>
        <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
      </div>
      ${renderFeatureHeaderCard(mod, "cpu")}
      <div class="sec-label">采样与常驻显示</div>
      <div class="sec-card${mod.enabled ? "" : " is-disabled"}">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">性能采样间隔</div>
            <div class="sec-row-desc">调整 CPU / 内存 / 网络采样周期，保存后自动热重启采集线程</div>
          </div>
          <div class="theme-seg">
            ${[1000, 2000, 5000]
              .map(
                (ms) =>
                  `<button class="theme-seg-btn${intervalMs === ms ? " is-active" : ""}" data-sys-ms="${ms}">${ms / 1000}s</button>`
              )
              .join("")}
          </div>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">胶囊常驻指标内容</div>
            <div class="sec-row-desc">选择收起态胶囊优先展示 CPU、内存、三联环或网速</div>
          </div>
          <div class="theme-seg">
            <button class="theme-seg-btn${capMode === "cpu" ? " is-active" : ""}" data-sys-cap="cpu">仅 CPU</button>
            <button class="theme-seg-btn${capMode === "mem" ? " is-active" : ""}" data-sys-cap="mem">仅内存</button>
            <button class="theme-seg-btn${capMode === "both" ? " is-active" : ""}" data-sys-cap="both">CPU+内存</button>
            <button class="theme-seg-btn${capMode === "rings" ? " is-active" : ""}" data-sys-cap="rings">三联环</button>
            <button class="theme-seg-btn${capMode === "net" ? " is-active" : ""}" data-sys-cap="net">网速</button>
          </div>
        </div>
      </div>
    `;
    bindFeatureHeaderToggle("sysinfo");
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-sys-ms]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const ms = Number(btn.dataset.sysMs);
        void invoke("set_module_settings", { moduleId: "sysinfo", settings: { interval_ms: ms } });
        showToast(`采样间隔已设为 ${ms / 1000} 秒`);
      });
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-sys-cap]").forEach((btn) => {
      btn.addEventListener("click", () => {
        localStorage.setItem(LS_SYS_CAPSULE_MODE, btn.dataset.sysCap!);
        renderSettingsMain();
      });
    });
    return;
  }

  if (activeSection === "wireless-battery") {
    const mod = modMap.get("wireless-battery")!;
    const data = (snapshot.module_data["wireless-battery"] ?? mod.last_data) as WirelessBatteryPayload | null;
    const bw = snapshot.config.battery_widget ?? {
      location: "both" as BatteryResidentLocation,
      style: "ring" as BatteryResidentStyle,
      pinned_device_ids: [] as string[],
      low_battery_threshold: 20,
      taskbar_show_percent: true,
      device_colors: {} as Record<string, string>,
    };
    const pinnedIds = bw.pinned_device_ids ?? [];
    const lowThr = bw.low_battery_threshold ?? 20;
    const customColors = bw.device_colors ?? {};
    const fallbackColor = paletteFallbackColor(snapshot.config.pet.palette);

    const devIcon = (kind: string): IconName => {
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
    };

    const devRows =
      data && data.devices.length > 0
        ? data.devices
            .map((d) => {
              const isPin = pinnedIds.includes(d.id);
              const resolved = resolveDeviceThemeColor(d, customColors, fallbackColor);
              return `
                <div class="sec-row" style="gap:10px">
                  <div style="display:flex;align-items:center;gap:10px;min-width:0;flex:1">
                    <span class="np-well" style="width:28px;height:28px;border-radius:6px;display:inline-flex;align-items:center;justify-content:center;flex-shrink:0;color:${resolved.color};border-color:${resolved.color}40">${icon(devIcon(d.kind), 14)}</span>
                    <div style="min-width:0">
                      <div class="sec-row-title" style="display:flex;align-items:center;gap:6px">
                        <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${escapeHtml(d.name)}</span>
                        <span class="np-mono" style="color:${resolved.color}">${d.charging ? "⚡" : ""}${d.percent}%</span>
                      </div>
                      <div class="sec-row-desc">${escapeHtml(d.source)}${d.charging ? " · 充电中" : ""} · <span style="color:${resolved.color}">${escapeHtml(resolved.label)}</span></div>
                    </div>
                  </div>
                  <div style="display:inline-flex;align-items:center;gap:6px;flex-shrink:0">
                    <label title="自定义设备主题色" style="position:relative;display:inline-flex;align-items:center;gap:4px;cursor:pointer;padding:2px 6px;border-radius:4px;border:1px solid var(--np-border);background:var(--np-bg-well);font-size:10.5px">
                      <span style="width:12px;height:12px;border-radius:50%;background:${resolved.color};border:1px solid rgba(255,255,255,0.35);display:inline-block"></span>
                      <span>配色</span>
                      <input type="color" data-bat-color="${escapeHtml(d.id)}" value="${resolved.color}" list="bat-color-presets" style="position:absolute;inset:0;opacity:0;width:100%;height:100%;cursor:pointer" />
                    </label>
                    ${resolved.isCustom ? `<button class="np-btn mini" data-bat-color-reset="${escapeHtml(d.id)}" title="恢复自动品牌色">重置</button>` : ""}
                    <button class="np-btn mini${isPin ? " is-active" : ""}" data-pin-bat="${escapeHtml(d.id)}">${isPin ? "常驻中" : "设为常驻"}</button>
                  </div>
                </div>
              `;
            })
            .join("")
        : `<div class="sec-row"><div class="sec-row-desc">当前未检测到无线电量设备（支持蓝牙/BLE、罗技 HID++、雷蛇、Xbox/PlayStation 手柄等）</div></div>`;

    const colorDatalist = `<datalist id="bat-color-presets">${DEVICE_COLOR_PRESETS.map((c) => `<option value="${c}"></option>`).join("")}</datalist>`;

    const styleCards: { id: BatteryResidentStyle; title: string; desc: string; preview: string }[] = [
      {
        id: "ring",
        title: "环形图标",
        desc: "圆环进度 + 设备图标",
        preview: `<svg width="44" height="22" viewBox="0 0 44 22"><circle cx="11" cy="11" r="8" fill="none" stroke="var(--np-rule)" stroke-width="2.2"/><circle cx="11" cy="11" r="8" fill="none" stroke="var(--np-accent)" stroke-width="2.2" stroke-dasharray="38 52" stroke-linecap="round"/><text x="24" y="14.5" font-size="9.5" font-family="monospace" font-weight="700" fill="currentColor">78%</text></svg>`,
      },
      {
        id: "pill",
        title: "胶囊徽章",
        desc: "半透明圆角徽章",
        preview: `<svg width="52" height="22" viewBox="0 0 52 22"><rect x="1" y="2" width="50" height="18" rx="9" fill="var(--np-accent)" fill-opacity="0.16" stroke="var(--np-accent)" stroke-width="1"/><circle cx="11" cy="11" r="3" fill="var(--np-accent)"/><text x="19" y="14.5" font-size="9.5" font-family="monospace" font-weight="700" fill="currentColor">78%</text></svg>`,
      },
      {
        id: "bar",
        title: "电量进度条",
        desc: "经典电池格 + 百分比",
        preview: `<svg width="56" height="22" viewBox="0 0 56 22"><rect x="2" y="6" width="20" height="10" rx="2" fill="none" stroke="currentColor" stroke-width="1.3"/><rect x="22.8" y="9" width="2" height="4" rx="0.6" fill="currentColor"/><rect x="4" y="8" width="13" height="6" rx="1" fill="var(--np-accent)"/><text x="29" y="14.5" font-size="9.5" font-family="monospace" font-weight="700" fill="currentColor">78%</text></svg>`,
      },
      {
        id: "minimal",
        title: "极简数字",
        desc: "状态点 + 百分比",
        preview: `<svg width="42" height="22" viewBox="0 0 42 22"><circle cx="7" cy="11" r="3.5" fill="var(--np-accent)"/><text x="14" y="14.5" font-size="10" font-family="monospace" font-weight="700" fill="currentColor">78%</text></svg>`,
      },
      {
        id: "vertical",
        title: "纵向堆叠",
        desc: "图标在上 + 百分比",
        preview: `<svg width="36" height="24" viewBox="0 0 36 24"><rect x="13" y="2" width="10" height="8" rx="2" fill="none" stroke="var(--np-accent)" stroke-width="1.4"/><line x1="18" y1="4" x2="18" y2="7.5" stroke="var(--np-accent)" stroke-width="1.3" stroke-linecap="round"/><text x="18" y="21.5" text-anchor="middle" font-size="9" font-family="monospace" font-weight="700" fill="currentColor">78%</text></svg>`,
      },
    ];

    const locOptions: { id: BatteryResidentLocation; label: string }[] = [
      { id: "island", label: "仅灵动岛" },
      { id: "taskbar", label: "仅任务栏" },
      { id: "both", label: "两者同时" },
    ];

    settingsMain.innerHTML = `
      <h2 class="sec-page-title">无线设备</h2>
      ${renderFeatureHeaderCard(mod, "battery")}
      <div class="sec-label">常驻位置与样式</div>
      <div class="sec-card${mod.enabled ? "" : " is-disabled"}">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">常驻地点</div>
            <div class="sec-row-desc">选择无线设备电量常驻显示在灵动岛胶囊、Windows 任务栏托盘箭头左侧，或同时展示</div>
          </div>
          <div class="theme-seg">
            ${locOptions
              .map(
                (opt) =>
                  `<button class="theme-seg-btn${bw.location === opt.id ? " is-active" : ""}" data-bat-loc="${opt.id}">${opt.label}</button>`,
              )
              .join("")}
          </div>
        </div>
        <div class="sec-row" style="flex-direction:column;align-items:stretch;gap:8px">
          <div class="row-between">
            <div>
              <div class="sec-row-title">常驻样式</div>
              <div class="sec-row-desc">同步作用于任务栏托盘左侧组件与灵动岛胶囊摘要</div>
            </div>
          </div>
          <div style="display:grid;grid-template-columns:repeat(5,minmax(0,1fr));gap:6px">
            ${styleCards
              .map(
                (st) => `
                  <button class="np-btn${bw.style === st.id ? " is-active" : ""}" data-bat-style="${st.id}" style="flex-direction:column;align-items:center;gap:4px;padding:8px 6px;height:auto;text-align:center">
                    <div style="display:flex;align-items:center;justify-content:center;height:24px">${st.preview}</div>
                    <div style="font-size:11.5px;font-weight:700">${st.title}</div>
                    <div style="font-size:9.5px;opacity:0.7">${st.desc}</div>
                  </button>
                `,
              )
              .join("")}
          </div>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">任务栏环形样式显示百分比</div>
            <div class="sec-row-desc">关闭后任务栏仅保留紧凑环形图标（悬停仍可查看完整电量与续航）</div>
          </div>
          ${switchHtml("set-bat-tb-pct", bw.taskbar_show_percent, bw.taskbar_show_percent ? "显示数字" : "仅图标")}
        </div>
      </div>

      <div class="sec-label">低电提醒阈值</div>
      <div class="sec-card${mod.enabled ? "" : " is-disabled"}">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">触发低电量警告与担心表情</div>
            <div class="sec-row-desc">任意无线设备电量低于此阈值且未充电时，吉祥物变为担心状态并标红环</div>
          </div>
          <div class="theme-seg">
            ${[10, 15, 20, 30]
              .map(
                (t) =>
                  `<button class="theme-seg-btn${lowThr === t ? " is-active" : ""}" data-bat-thr="${t}">${t}%</button>`,
              )
              .join("")}
          </div>
        </div>
      </div>

      <div class="sec-label" style="display:flex;align-items:center;justify-content:space-between">
        <span>常驻设备选择（${pinnedIds.length > 0 ? `已自定义 ${pinnedIds.length} 台` : "自动展示全部设备"}）</span>
        <span style="display:inline-flex;gap:6px">
          ${pinnedIds.length > 0 ? `<button id="btn-bat-clear-pins" class="np-btn mini">恢复自动</button>` : ""}
          <button id="btn-bat-scan-now" class="np-btn mini">${icon("refresh", 11)} 立即扫描设备</button>
        </span>
      </div>
      <div class="sec-card${mod.enabled ? "" : " is-disabled"}">${devRows}${colorDatalist}</div>
    `;

    bindFeatureHeaderToggle("wireless-battery");

    const patchBatteryWidget = (patch: Record<string, unknown>) => {
      void invoke("update_battery_widget_config", { patch }).then(() => {
        if (snapshot) {
          const nextColors = { ...(bw.device_colors ?? {}) };
          const patchColors = patch.device_colors as Record<string, string> | undefined;
          if (patchColors) {
            for (const [k, v] of Object.entries(patchColors)) {
              if (!v) delete nextColors[k];
              else nextColors[k] = v.toUpperCase();
            }
          }
          snapshot.config.battery_widget = {
            ...bw,
            ...patch,
            device_colors: nextColors,
          } as typeof bw;
        }
        renderSettingsMain();
      });
    };

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-bat-loc]").forEach((btn) => {
      btn.addEventListener("click", () => {
        patchBatteryWidget({ location: btn.dataset.batLoc });
      });
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-bat-style]").forEach((btn) => {
      btn.addEventListener("click", () => {
        patchBatteryWidget({ style: btn.dataset.batStyle });
      });
    });

    settingsMain.querySelector("#set-bat-tb-pct")?.addEventListener("click", () => {
      patchBatteryWidget({ taskbar_show_percent: !bw.taskbar_show_percent });
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-bat-thr]").forEach((btn) => {
      btn.addEventListener("click", () => {
        patchBatteryWidget({ low_battery_threshold: Number(btn.dataset.batThr) });
      });
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-pin-bat]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.dataset.pinBat!;
        const next = pinnedIds.includes(id)
          ? pinnedIds.filter((x) => x !== id)
          : [...pinnedIds, id];
        patchBatteryWidget({ pinned_device_ids: next });
      });
    });

    settingsMain.querySelector("#btn-bat-clear-pins")?.addEventListener("click", () => {
      patchBatteryWidget({ pinned_device_ids: [] });
    });

    settingsMain.querySelectorAll<HTMLInputElement>("[data-bat-color]").forEach((inp) => {
      inp.addEventListener("change", () => {
        const id = inp.dataset.batColor;
        if (!id) return;
        patchBatteryWidget({ device_colors: { [id]: inp.value.toUpperCase() } });
      });
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-bat-color-reset]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.dataset.batColorReset;
        if (!id) return;
        patchBatteryWidget({ device_colors: { [id]: "" } });
      });
    });

    settingsMain.querySelector("#btn-bat-scan-now")?.addEventListener("click", () => {
      void invoke("wireless_battery_refresh").catch(() => {});
    });
    return;
  }

  if (activeSection === "media-smtc") {
    const mod = modMap.get("media-smtc")!;
    const islandLyrics = localStorage.getItem(LS_ISLAND_LYRICS) === "1";
    const defaultSplit = localStorage.getItem(LS_DEFAULT_LYRICS_SPLIT) === "1";
    const offset = Number(localStorage.getItem(LS_LYRIC_OFFSET) ?? "0");
    settingsMain.innerHTML = `
      <h2 class="sec-page-title">媒体与歌词</h2>
      ${renderFeatureHeaderCard(mod, "music")}
      <div class="sec-label">歌词与同步</div>
      <div class="sec-card${mod.enabled ? "" : " is-disabled"}">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">岛上歌词</div>
            <div class="sec-row-desc">播放音乐时收起的胶囊滚动显示当前句歌词</div>
          </div>
          ${switchHtml("set-island-lyrics", islandLyrics, islandLyrics ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">展开时默认显示双栏歌词</div>
            <div class="sec-row-desc">展开媒体页时自动在右侧展开同步滚动歌词栏</div>
          </div>
          ${switchHtml("set-default-split", defaultSplit, defaultSplit ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">歌词时间偏移</div>
            <div class="sec-row-desc">歌词和歌声对不上时微调：正数提前显示，负数延后显示</div>
          </div>
          <div style="display:flex;align-items:center;gap:6px">
            <button id="btn-lyr-dec" class="np-btn mini">-0.2s</button>
            <strong class="np-mono" style="min-width:52px;text-align:center">${offset >= 0 ? "+" : ""}${offset.toFixed(1)}s</strong>
            <button id="btn-lyr-inc" class="np-btn mini">+0.2s</button>
            <button id="btn-lyr-reset" class="np-btn mini" ${Math.abs(offset) < 0.05 ? "disabled" : ""}>归零</button>
          </div>
        </div>
      </div>
    `;
    bindFeatureHeaderToggle("media-smtc");
    settingsMain.querySelector("#set-island-lyrics")?.addEventListener("click", () => {
      localStorage.setItem(LS_ISLAND_LYRICS, islandLyrics ? "0" : "1");
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-default-split")?.addEventListener("click", () => {
      localStorage.setItem(LS_DEFAULT_LYRICS_SPLIT, defaultSplit ? "0" : "1");
      renderSettingsMain();
    });
    const setOffset = (v: number) => {
      const clamped = Math.max(-5, Math.min(5, Math.round(v * 10) / 10));
      localStorage.setItem(LS_LYRIC_OFFSET, String(clamped));
      renderSettingsMain();
    };
    settingsMain.querySelector("#btn-lyr-dec")?.addEventListener("click", () => setOffset(offset - 0.2));
    settingsMain.querySelector("#btn-lyr-inc")?.addEventListener("click", () => setOffset(offset + 0.2));
    settingsMain.querySelector("#btn-lyr-reset")?.addEventListener("click", () => setOffset(0));
    return;
  }

  if (activeSection === "weather") {
    const mod = modMap.get("weather")!;
    const data = (snapshot.module_data["weather"] ?? mod.last_data) as WeatherPayload | null;
    const cfgCity = String(snapshot.config.modules["weather"]?.settings?.city ?? "");
    const unit = localStorage.getItem(LS_TEMP_UNIT) === "f" ? "f" : "c";
    const savedCities = getSavedCities();
    const fmtT = (c: number) =>
      unit === "f" ? `${Math.round((c * 9) / 5 + 32)}°F` : `${Math.round(c)}°C`;

    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">天气</h2>
        <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
      </div>
      ${renderFeatureHeaderCard(mod, "sun")}
      <div class="sec-label">单位与定位</div>
      <div class="sec-card${mod.enabled ? "" : " is-disabled"}">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">温度单位</div>
            <div class="sec-row-desc">全局切换摄氏度 (°C) 与华氏度 (°F)</div>
          </div>
          <div class="theme-seg">
            <button id="btn-unit-c" class="theme-seg-btn${unit === "c" ? " is-active" : ""}">°C 摄氏度</button>
            <button id="btn-unit-f" class="theme-seg-btn${unit === "f" ? " is-active" : ""}">°F 华氏度</button>
          </div>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">默认城市</div>
            <div class="sec-row-desc">留空表示根据 IP 自动定位；也可指定城市名称</div>
          </div>
          <div style="display:flex;gap:6px;align-items:center">
            <input id="set-weather-city" class="np-input" style="width:136px;padding:4px 8px;font-size:12px" placeholder="例如：北京 / 自动" value="${escapeHtml(cfgCity)}" />
            <button id="btn-save-city" class="np-btn is-primary">保存</button>
            <button id="btn-auto-city" class="np-btn">自动定位</button>
          </div>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">当前实况预览</div>
            <div class="sec-row-desc">${data ? `${escapeHtml(data.city)} · ${fmtT(data.temp_c)} ${escapeHtml(data.condition)} · 日出 ${data.sunrise || "--"} / 日落 ${data.sunset || "--"}` : "暂无缓存数据"}</div>
          </div>
          <button id="btn-wx-refresh-now" class="np-btn">${icon("refresh", 12)} 立即刷新</button>
        </div>
      </div>

      ${
        savedCities.length > 0
          ? `<div class="sec-label">常用城市快速切换</div>
             <div class="sec-card${mod.enabled ? "" : " is-disabled"}">
               ${savedCities
                 .map(
                   (c) => `
                   <div class="sec-row">
                     <span class="sec-row-title">${escapeHtml(c)}</span>
                     <div style="display:flex;gap:6px">
                       <button class="np-btn mini" data-pick-city="${escapeHtml(c)}">切到此城市</button>
                       <button class="np-btn mini" data-del-city="${escapeHtml(c)}">移除</button>
                     </div>
                   </div>
                 `
                 )
                 .join("")}
             </div>`
          : ""
      }
    `;
    bindFeatureHeaderToggle("weather");
    settingsMain.querySelector("#btn-unit-c")?.addEventListener("click", () => {
      localStorage.setItem(LS_TEMP_UNIT, "c");
      renderSettingsMain();
    });
    settingsMain.querySelector("#btn-unit-f")?.addEventListener("click", () => {
      localStorage.setItem(LS_TEMP_UNIT, "f");
      renderSettingsMain();
    });
    const inp = settingsMain.querySelector<HTMLInputElement>("#set-weather-city");
    settingsMain.querySelector("#btn-save-city")?.addEventListener("click", () => {
      const city = inp?.value.trim() || "";
      void invoke("weather_set_city", { city });
      showToast(city ? `已切换至 ${city}` : "已切换为自动定位");
    });
    settingsMain.querySelector("#btn-auto-city")?.addEventListener("click", () => {
      if (inp) inp.value = "";
      void invoke("weather_set_city", { city: "" });
      showToast("已恢复自动定位");
    });
    settingsMain.querySelector("#btn-wx-refresh-now")?.addEventListener("click", () => {
      void invoke("weather_refresh");
      showToast("正在刷新气象数据…");
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-pick-city]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const c = btn.dataset.pickCity!;
        if (inp) inp.value = c;
        void invoke("weather_set_city", { city: c });
        showToast(`已切换至 ${c}`);
      });
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-del-city]").forEach((btn) => {
      btn.addEventListener("click", () => {
        removeSavedCity(btn.dataset.delCity!);
        renderSettingsMain();
      });
    });
    return;
  }

  if (activeSection === "pomodoro-focus") {
    const mod = modMap.get("pomodoro-focus")!;
    const data = (snapshot.module_data["pomodoro-focus"] ?? mod.last_data) as PomodoroFocusPayload | null;
    const s = (snapshot.config.modules["pomodoro-focus"]?.settings ?? {}) as Record<string, unknown>;
    const fMin = data?.focus_minutes ?? Number(s.focus_minutes ?? 25);
    const bMin = data?.break_minutes ?? Number(s.break_minutes ?? 5);

    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">番茄专注</h2>
        <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
      </div>
      ${renderFeatureHeaderCard(mod, "timer")}

      <div class="sec-label">番茄钟与休息计时</div>
      <div class="sec-card${mod.enabled ? "" : " is-disabled"}">
        <div class="form-grid-2">
          <label class="num-field"><span>专注时长 (分钟)</span><input id="inp-focus-min" class="num-input" type="number" min="1" max="180" value="${fMin}" /></label>
          <label class="num-field"><span>休息时长 (分钟)</span><input id="inp-break-min" class="num-input" type="number" min="1" max="60" value="${bMin}" /></label>
        </div>
        <div class="sec-row">
          <div class="sec-row-desc">调整后从下一阶段开始生效 · 今日专注 ${data?.completed_today ?? 0} 轮（${data?.focus_minutes_today ?? 0} 分钟）</div>
          <button id="btn-save-pomo" class="np-btn is-primary">保存并应用</button>
        </div>
      </div>
    `;
    bindFeatureHeaderToggle("pomodoro-focus");

    settingsMain.querySelector("#btn-save-pomo")?.addEventListener("click", () => {
      const focusMins = Number((settingsMain.querySelector("#inp-focus-min") as HTMLInputElement).value);
      const breakMins = Number((settingsMain.querySelector("#inp-break-min") as HTMLInputElement).value);
      void invoke("pomodoro_action", {
        action: "set_durations",
        focusMins,
        breakMins,
      });
      showToast("番茄专注参数已保存");
    });
    return;
  }

  if (activeSection === "health-reminder") {
    const mod = modMap.get("health-reminder")!;
    const data = (snapshot.module_data["health-reminder"] ?? mod.last_data) as HealthReminderPayload | null;
    const s = (snapshot.config.modules["health-reminder"]?.settings ?? {}) as Record<string, unknown>;
    const wMin = data?.water_interval_minutes ?? Number(s.water_interval_minutes ?? 45);
    const sMin = data?.sedentary_interval_minutes ?? Number(s.sedentary_interval_minutes ?? 60);
    const wGoal = data?.water_goal_ml ?? Number(s.water_goal_ml ?? 2000);
    const wServ = data?.water_serving_ml ?? Number(s.water_serving_ml ?? 250);
    let wRem = data?.water_remind_enabled ?? (s.water_remind_enabled !== false);
    let sRem = data?.sedentary_remind_enabled ?? (s.sedentary_remind_enabled !== false);
    const rStart = data?.remind_start_hour ?? Number(s.remind_start_hour ?? 9);
    const rEnd = data?.remind_end_hour ?? Number(s.remind_end_hour ?? 22);
    let lunchRest = data?.lunch_rest_enabled ?? Boolean(s.lunch_rest_enabled);
    const lStartMin = data?.lunch_start_min ?? Number(s.lunch_start_min ?? 12 * 60);
    const lEndMin = data?.lunch_end_min ?? Number(s.lunch_end_min ?? 14 * 60);
    const fmtHhmm = (m: number) =>
      `${String(Math.floor(m / 60) % 24).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
    const parseHhmm = (val: string, fallback: number) => {
      const parts = val.split(":");
      if (parts.length !== 2) return fallback;
      const h = Number(parts[0]);
      const mm = Number(parts[1]);
      return Number.isFinite(h) && Number.isFinite(mm) ? h * 60 + mm : fallback;
    };
    const anyReminder = wRem || sRem;

    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">健康提醒</h2>
        <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
      </div>
      ${renderFeatureHeaderCard(mod, "droplet")}

      <div class="sec-label">喝水与久坐提醒</div>
      <div class="sec-card${mod.enabled ? "" : " is-disabled"}">
        <div class="sec-row">
          <div><div class="sec-row-title">喝水提醒</div><div class="sec-row-desc">点击气泡或喝水后记录一次并重新计时；达标后停止提醒</div></div>
          ${switchHtml("tog-water-rem", wRem, wRem ? "开启" : "关闭")}
        </div>
        <div class="form-grid-2${wRem ? "" : " is-disabled"}" style="grid-template-columns:repeat(3,minmax(0,1fr))">
          <label class="num-field"><span>提醒间隔 (分钟)</span><input id="inp-water-min" class="num-input" type="number" min="5" max="180" value="${wMin}" ${wRem ? "" : "disabled"} /></label>
          <label class="num-field"><span>每次记录 (ml)</span><input id="inp-water-serv" class="num-input" type="number" min="50" max="1000" step="25" value="${wServ}" ${wRem ? "" : "disabled"} /></label>
          <label class="num-field"><span>每日目标 (ml)</span><input id="inp-water-goal" class="num-input" type="number" min="500" max="6000" step="50" value="${wGoal}" ${wRem ? "" : "disabled"} /></label>
        </div>

        <div class="sec-row">
          <div><div class="sec-row-title">久坐提醒</div><div class="sec-row-desc">点击气泡或「起身活动」后记录一次并重新计时</div></div>
          ${switchHtml("tog-sit-rem", sRem, sRem ? "开启" : "关闭")}
        </div>
        <div class="form-grid-2${sRem ? "" : " is-disabled"}">
          <label class="num-field"><span>久坐时长 (分钟)</span><input id="inp-sit-min" class="num-input" type="number" min="15" max="180" value="${sMin}" ${sRem ? "" : "disabled"} /></label>
        </div>
      </div>

      <div class="sec-label">提醒时段与午休</div>
      <div class="sec-card${mod.enabled && anyReminder ? "" : " is-disabled"}">
        <div class="form-grid-2">
          <label class="num-field"><span>开始时段 (0-23 时)</span><input id="inp-rem-start" class="num-input" type="number" min="0" max="23" value="${rStart}" ${anyReminder ? "" : "disabled"} /></label>
          <label class="num-field"><span>结束时段 (0-24 时)</span><input id="inp-rem-end" class="num-input" type="number" min="0" max="24" value="${rEnd}" ${anyReminder ? "" : "disabled"} /></label>
        </div>
        <div class="sec-row">
          <div><div class="sec-row-title">午休不提醒</div><div class="sec-row-desc">午休时间内喝水和久坐都不弹提醒</div></div>
          ${switchHtml("tog-lunch-rest", lunchRest, lunchRest ? "开启" : "关闭")}
        </div>
        ${
          lunchRest
            ? `<div class="form-grid-2">
                <label class="num-field"><span>午休开始</span><input id="inp-lunch-start" class="num-input" type="time" value="${fmtHhmm(lStartMin)}" ${anyReminder ? "" : "disabled"} /></label>
                <label class="num-field"><span>午休结束</span><input id="inp-lunch-end" class="num-input" type="time" value="${fmtHhmm(lEndMin)}" ${anyReminder ? "" : "disabled"} /></label>
              </div>`
            : ""
        }
        <div class="sec-row">
          <div class="sec-row-desc">提醒时段和午休对喝水、久坐都生效；专注计时进行中不打扰，结束后再提醒。今日饮水 ${data?.water_ml_today ?? 0} / ${wGoal} ml · 今日起身 ${data?.stand_up_count_today ?? 0} 次</div>
          <button id="btn-save-health" class="np-btn is-primary">保存并应用</button>
        </div>
      </div>
    `;
    bindFeatureHeaderToggle("health-reminder");

    const saveAllHealth = (rerenderAfter = false) => {
      const waterMins = Number((settingsMain.querySelector("#inp-water-min") as HTMLInputElement).value);
      const sedentaryMins = Number((settingsMain.querySelector("#inp-sit-min") as HTMLInputElement).value);
      const waterServingMl = Number((settingsMain.querySelector("#inp-water-serv") as HTMLInputElement).value);
      const waterGoalMl = Number((settingsMain.querySelector("#inp-water-goal") as HTMLInputElement).value);
      const remindStartHour = Number((settingsMain.querySelector("#inp-rem-start") as HTMLInputElement).value);
      const remindEndHour = Number((settingsMain.querySelector("#inp-rem-end") as HTMLInputElement).value);
      const lunchStartInput = settingsMain.querySelector<HTMLInputElement>("#inp-lunch-start");
      const lunchEndInput = settingsMain.querySelector<HTMLInputElement>("#inp-lunch-end");
      const lunchStartMin = lunchStartInput ? parseHhmm(lunchStartInput.value, lStartMin) : lStartMin;
      const lunchEndMin = lunchEndInput ? parseHhmm(lunchEndInput.value, lEndMin) : lEndMin;
      void invoke("health_action", {
        action: "set_settings",
        waterMins,
        sedentaryMins,
        waterGoalMl,
        waterServingMl,
        waterRemindEnabled: wRem,
        sedentaryRemindEnabled: sRem,
        remindStartHour,
        remindEndHour,
        lunchRestEnabled: lunchRest,
        lunchStartMin,
        lunchEndMin,
      }).then(() => {
        if (rerenderAfter) renderSettingsMain();
      });
      showToast("健康提醒参数已保存");
    };

    settingsMain.querySelector("#tog-water-rem")?.addEventListener("click", () => {
      wRem = !wRem;
      saveAllHealth(true);
    });
    settingsMain.querySelector("#tog-sit-rem")?.addEventListener("click", () => {
      sRem = !sRem;
      saveAllHealth(true);
    });
    settingsMain.querySelector("#tog-lunch-rest")?.addEventListener("click", () => {
      lunchRest = !lunchRest;
      saveAllHealth(true);
    });
    settingsMain.querySelector("#btn-save-health")?.addEventListener("click", () => saveAllHealth(false));
    return;
  }

  if (activeSection === "clipboard-shelf") {
    const mod = modMap.get("clipboard-shelf")!;
    const data = (snapshot.module_data["clipboard-shelf"] ?? mod.last_data) as ClipboardShelfPayload | null;
    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">剪贴板与暂存架</h2>
        <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
      </div>
      ${renderFeatureHeaderCard(mod, "clipboard")}
      <div class="sec-label">数据管理</div>
      <div class="sec-card${mod.enabled ? "" : " is-disabled"}">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">剪贴板历史 (${data?.clips.length ?? 0} 条)</div>
            <div class="sec-row-desc">本机保存文本与 PNG 图片（SQLite 存储），清空会保留已置顶的重要条目</div>
          </div>
          <button id="btn-sec-clear-clips" class="np-btn">清空未置顶</button>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">文件暂存架 (${data?.shelf.length ?? 0} 项)</div>
            <div class="sec-row-desc">仅记录路径而不复制原文件；清空暂存架不会删除磁盘原文件</div>
          </div>
          <button id="btn-sec-clear-shelf" class="np-btn">清空暂存架</button>
        </div>
      </div>
    `;
    bindFeatureHeaderToggle("clipboard-shelf");
    settingsMain.querySelector("#btn-sec-clear-clips")?.addEventListener("click", () => {
      void invoke("clipboard_clear_recent");
      showToast("已清空未置顶剪贴板记录");
    });
    settingsMain.querySelector("#btn-sec-clear-shelf")?.addEventListener("click", () => {
      void invoke("shelf_clear_all");
      showToast("已清空文件暂存架");
    });
    return;
  }

  // About section
  settingsMain.innerHTML = `
    <h2 class="sec-page-title">关于汉堡桌宠</h2>
    <div class="sec-card">
      <div class="sec-row">
        <div>
          <div class="sec-row-title">Hanbao Desktop (汉堡桌宠)</div>
          <div class="sec-row-desc">Windows 原生「悬浮桌宠 ⇄ 屏幕边缘灵动岛」双形态个人效率助手</div>
        </div>
        <span class="np-tag is-live">v0.1.0</span>
      </div>
      <div class="sec-row">
        <div>
          <div class="sec-row-title">本地配置与数据存储</div>
          <div class="sec-row-desc">配置文件、剪贴板/暂存架与专注统计 SQLite 数据库均存放在本地 %APPDATA%\\hanbao</div>
        </div>
        <button id="btn-open-data-dir" class="np-btn">${icon("folder", 12)} 打开本地数据目录</button>
      </div>
      <div class="sec-row">
        <div>
          <div class="sec-row-title">核心架构与开源声明</div>
          <div class="sec-row-desc">Rust + Tauri 2 + Win32/WinRT 原生 API · 动态加载系统自带 winsqlite3.dll · 关闭的功能模块零后台占用</div>
        </div>
        <span class="np-tag">MIT</span>
      </div>
    </div>
  `;
  settingsMain.querySelector("#btn-open-data-dir")?.addEventListener("click", () => {
    void invoke("open_data_dir");
  });
}

function renderSettingsView() {
  if (!snapshot) return;
  wizardShell.style.display = "none";
  settingsShell.style.display = "grid";
  btnCloseTop.style.display = "inline-flex";
  pageTitle.textContent = "汉堡桌宠 · 设置中心";
  pageSubtitle.textContent = "左侧快速切换常规、外观、位置、页面管理与各功能模块设置";
  statusNote.textContent = "MODE: CONTROL DECK";
  renderSidebar();
  renderSettingsMain();
}

function renderRoot() {
  if (!snapshot) return;
  if (isWizardMode()) {
    renderWizardView();
  } else {
    renderSettingsView();
  }
}

function applyTargetFromParams(step?: number, section?: string) {
  if (section) {
    const mapped = section === "modules" ? "pages" : section;
    const validIds = new Set<SettingsSectionId>([
      "general",
      "appearance",
      "position",
      "pages",
      "sysinfo",
      "wireless-battery",
      "media-smtc",
      "weather",
      "pomodoro-focus",
      "health-reminder",
      "clipboard-shelf",
      "about",
    ]);
    if (validIds.has(mapped as SettingsSectionId)) {
      activeSection = mapped as SettingsSectionId;
    }
  }
  if (step && step >= 1 && step <= 3) {
    currentStep = step;
    if (!section && !isWizardMode()) {
      activeSection = step === 1 ? "appearance" : step === 2 ? "pages" : "general";
    }
  }
}

function handleEvent(ev: AppEvent) {
  if (!snapshot) return;
  switch (ev.type) {
    case "pet_palette_changed":
      snapshot.config.pet.palette = ev.payload.palette;
      applyBurgerTheme(ev.payload.palette);
      previewBot?.setPalette(ev.payload.palette);
      renderRoot();
      break;
    case "dock_state_changed":
      snapshot.docked = ev.payload.docked;
      snapshot.dock_edge = ev.payload.edge;
      snapshot.dock_ratio = ev.payload.ratio;
      if (!isWizardMode() && activeSection === "position") {
        renderSettingsMain();
      }
      break;
    case "onboarding_interaction":
      snapshot.onboarding_progress = ev.payload.progress;
      if (isWizardMode() && currentStep === 1) {
        renderWizardView();
      }
      break;
    case "onboarding_step_requested":
      applyTargetFromParams(ev.payload.step, ev.payload.section);
      if (isWizardMode()) {
        setWizardStep(currentStep);
      } else {
        renderSettingsView();
      }
      break;
    case "module_state_changed": {
      const m = snapshot.modules.find((x) => x.manifest.id === ev.payload.module_id);
      if (m) {
        m.enabled = ev.payload.enabled;
        m.running = ev.payload.running;
      }
      renderRoot();
      break;
    }
    case "module_data_updated":
      snapshot.module_data[ev.payload.module_id] = ev.payload.payload;
      break;
    case "config_updated":
      snapshot.config = ev.payload.config;
      applyBurgerTheme(snapshot.config.pet.palette);
      renderRoot();
      break;
    default:
      break;
  }
}

function bindStaticListeners() {
  for (const tab of stepTabs) {
    tab.addEventListener("click", () => {
      setWizardStep(Number(tab.dataset.step));
    });
  }

  btnThemeLight.addEventListener("click", () => {
    setUiTheme("light");
    renderThemeButtons("light");
  });
  btnThemeConsole.addEventListener("click", () => {
    setUiTheme("console");
    renderThemeButtons("console");
  });

  btnPrev.addEventListener("click", () => setWizardStep(currentStep - 1));
  btnNext.addEventListener("click", () => setWizardStep(currentStep + 1));
  btnFinish.addEventListener("click", () => {
    void invoke("complete_onboarding");
  });
  btnSkip.addEventListener("click", () => {
    void invoke("complete_onboarding");
  });
  btnCloseTop.addEventListener("click", () => {
    void invoke("hide_onboarding");
  });
}

async function main() {
  subscribeUiTheme((theme) => {
    renderThemeButtons(theme);
  });

  bindStaticListeners();

  const query = new URLSearchParams(window.location.search);
  const initialStep = Number(query.get("step") || "0") || undefined;
  const initialSection = query.get("section") || undefined;

  const channel = new Channel<AppEvent>();
  channel.onmessage = handleEvent;

  snapshot = await invoke<AppSnapshot>("subscribe_events", { onEvent: channel });
  applyBurgerTheme(snapshot.config.pet.palette);
  applyTargetFromParams(initialStep, initialSection);

  renderRoot();
  if (isWizardMode()) {
    setWizardStep(currentStep);
  }
}

main().catch((err) => {
  console.error("[hanbao-onboarding] init error:", err);
});

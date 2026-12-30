import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  AI_ACCENTS,
  AI_RELAY_ICONS,
  aiAccentColor,
  aiProviderIcon,
  getAiProviderMeta,
} from "../shared/ai-icons";
import { DEVICE_COLOR_PRESETS, paletteFallbackColor, resolveDeviceThemeColor } from "../shared/battery-theme";
import {
  createPetRenderer,
  ensureExtraPalettesRegistered,
  type PetRenderer,
} from "@hanbao-pro/pet-renderer";
import { bindDraggableChipGrid, renderChipGridHtml } from "../shared/chip-reorder";
import { icon, type IconName } from "../shared/icons";
import {
  DEFAULT_PERF_CUSTOM_METRICS,
  DEFAULT_PERF_METRIC_ORDER,
  PERF_BAR_STYLES,
  PERF_METRICS,
  normalizePerfMetricOrder,
  renderPerfBarHtml,
} from "../shared/perf-resident";
import {
  applyBurgerTheme,
  applyCachedBurgerTheme,
  getUiTheme,
  resolveEffectivePalette,
  setUiTheme,
  subscribeUiTheme,
} from "../shared/theme";
import {
  PALETTES,
  type AiAgentHudPayload,
  type AiQuotaAccountDto,
  type AiQuotaDiscoveredDto,
  type AiQuotaPayload,
  type AppCapabilities,
  type AppEvent,
  type AppSnapshot,
  type AvoidAppEntry,
  type BatteryResidentLocation,
  type BatteryResidentStyle,
  type ClipboardShelfLayout,
  type ClipboardShelfPayload,
  type DockEdge,
  type HealthReminderPayload,
  type InputStatusPayload,
  type IslandLayoutMode,
  type IslandPanelStyle,
  type LivePayBreakDto,
  type LivePayPayload,
  type MascotCapsulePosition,
  type ModuleStatus,
  type PaletteId,
  type PerfBarStyle,
  type PerfMetricId,
  type PetGameSnapshot,
  type PetIslandMode,
  type PomodoroFocusPayload,
  type SysinfoPayload,
  type UiTheme,
  type WeatherPayload,
  type WirelessBatteryPayload,
  type WordCardsPayload,
} from "../shared/types";

ensureExtraPalettesRegistered();
applyCachedBurgerTheme();

type SettingsSectionId =
  | "general"
  | "pet"
  | "island"
  | "modules"
  | "sysinfo"
  | "wireless-battery"
  | "weather"
  | "pomodoro-focus"
  | "health-reminder"
  | "clipboard-shelf"
  | "ai-quota"
  | "ai-agent-hud"
  | "live-pay"
  | "word-cards"
  | "media-smtc"
  | "about";

interface SidebarItem {
  id: SettingsSectionId;
  label: string;
  iconName: IconName;
  moduleId?: string;
}

const SYSTEM_NAV: SidebarItem[] = [
  { id: "general", label: "通用与系统", iconName: "sliders" },
  { id: "pet", label: "汉堡吉祥物", iconName: "burger" },
  { id: "island", label: "边缘灵动岛", iconName: "layout" },
  { id: "modules", label: "模块与常驻", iconName: "cpu" },
];

const FEATURE_META: Record<string, SidebarItem> = {
  sysinfo: { id: "sysinfo", label: "系统性能", iconName: "cpu", moduleId: "sysinfo" },
  "wireless-battery": {
    id: "wireless-battery",
    label: "无线设备",
    iconName: "battery",
    moduleId: "wireless-battery",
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
  "ai-quota": {
    id: "ai-quota",
    label: "AI 额度",
    iconName: "spark",
    moduleId: "ai-quota",
  },
  "ai-agent-hud": {
    id: "ai-agent-hud",
    label: "AI Agent 联动",
    iconName: "terminal",
    moduleId: "ai-agent-hud",
  },
  "live-pay": {
    id: "live-pay",
    label: "实时工资",
    iconName: "wallet",
    moduleId: "live-pay",
  },
  "word-cards": {
    id: "word-cards",
    label: "随手背词",
    iconName: "book",
    moduleId: "word-cards",
  },
  "media-smtc": {
    id: "media-smtc",
    label: "媒体与歌词",
    iconName: "lyrics",
    moduleId: "media-smtc",
  },
};

const LS_SAVED_CITIES = "hanbao.savedCities";
const LS_TEMP_UNIT = "hanbao.tempUnit";

let currentStep = 1;
/** Replaying the 3-step tutorial from the settings center (onboarding already completed). */
let tutorialReplay = false;
let activeSection: SettingsSectionId = "general";
let suppressSidebarClickUntil = 0;
let sidebarSearchQuery = "";
let pendingSearchHighlightSel: string | null = null;

interface SettingsSearchEntry {
  section: SettingsSectionId;
  label: string;
  sectionLabel: string;
  keywords: string;
  selector: string;
}

const SETTINGS_SEARCH_INDEX: SettingsSearchEntry[] = [
  { section: "island", label: "极简胶囊模式", sectionLabel: "灵动岛", keywords: "minimal 细线 隐身 胶囊", selector: "#set-minimal" },
  { section: "island", label: "展开方式（悬停 / 点击）", sectionLabel: "灵动岛", keywords: "click hover 展开 点击 悬停", selector: "[data-expand-mode]" },
  { section: "island", label: "极简细线宽感应区", sectionLabel: "灵动岛", keywords: "wide 感应 悬停 细线", selector: "#set-minimal-wide" },
  { section: "island", label: "多屏跟随鼠标", sectionLabel: "灵动岛", keywords: "follow mouse display 显示器 多屏", selector: "#set-follow-mouse" },
  { section: "island", label: "时钟时区", sectionLabel: "灵动岛", keywords: "timezone clock 时区 时间", selector: "#sel-clock-tz" },
  { section: "island", label: "消息边缘亮光", sectionLabel: "灵动岛", keywords: "glow light 边缘 亮光 提醒", selector: "#set-edge-glow" },
  { section: "island", label: "通知停留时长", sectionLabel: "灵动岛", keywords: "duration toast 停留 秒 通知", selector: "[data-notif-dur]" },
  { section: "island", label: "滑入 / 点击打开对应模组", sectionLabel: "灵动岛", keywords: "hover click open module 滑入 点击打开对应模组", selector: "#set-hover-open-mod" },
  { section: "island", label: "OLED 像素偏移", sectionLabel: "灵动岛", keywords: "oled burn 残影 偏移", selector: "#set-oled-shift" },
  { section: "island", label: "鼠标按键穿透", sectionLabel: "灵动岛", keywords: "passthrough 穿透 Alt", selector: "#set-passthrough-key" },
  { section: "island", label: "自动避让应用", sectionLabel: "灵动岛", keywords: "avoid store package 避让 全屏", selector: "#avoid-search-inp" },
  { section: "sysinfo", label: "性能常驻样式与圆环", sectionLabel: "系统性能", keywords: "cpu gpu ram vram ring 圆环 自由搭配", selector: "[data-perf-style='custom']" },
  { section: "wireless-battery", label: "无线设备电量", sectionLabel: "无线设备", keywords: "battery bluetooth usb 蓝牙 接收器", selector: "#sec-toast" },
  { section: "health-reminder", label: "健康提醒与提示音", sectionLabel: "健康提醒", keywords: "water sedentary sound 喝水 久坐 声音 提示音", selector: "#tog-health-sound" },
  { section: "clipboard-shelf", label: "剪贴板与暂存架", sectionLabel: "剪贴板", keywords: "clipboard shelf 排序 暂存", selector: "[data-clip-layout]" },
  { section: "ai-quota", label: "AI 额度与余额小数位", sectionLabel: "AI 额度", keywords: "ai quota decimal balance 小数 精度 排序", selector: "#sel-ai-decimals" },
  { section: "island", label: "悬停切换页面", sectionLabel: "灵动岛", keywords: "hover page nav switch 悬停 切页 快捷入口", selector: "#set-hover-page-nav" },
  { section: "media-smtc", label: "音乐媒体与实时歌词", sectionLabel: "媒体与歌词", keywords: "spotify netease qqmusic kugou kuwo qishui bodian anylisten billypro smtc lyrics romaji translate 歌词 翻译 罗马音 桌面歌词 浮窗 网易云 汽水 酷狗 酷我 波点", selector: "#ms-policy-sel" },
  { section: "about", label: "关于与版本更新", sectionLabel: "关于", keywords: "about update 版本 更新", selector: "#sec-toast" },
];
let snapshot: AppSnapshot | null = null;
let isProEdition = false;
let previewBot: PetRenderer | null = null;
let equippedGamePalette: string | null = null;
let latestGameSnap: PetGameSnapshot | null = null;
function syncActiveBurgerTheme() {
  if (!snapshot) return;
  const effective = resolveEffectivePalette(snapshot.config.pet.palette, equippedGamePalette);
  applyBurgerTheme(effective);
  if (previewBot && previewBot.paletteId !== effective) {
    previewBot.setPalette(effective);
  }
}
let previewMountSeq = 0;
let settingsToast = "";
let avoidPickerOpen = false;
let avoidLoading = false;
let avoidCandidates: AvoidAppEntry[] = [];
let avoidSearch = "";
let orbitDrawerOpen = false;
let aiAddOpen = false;
let aiSelectedProvider = "codex";
let aiExpandedIds = new Set<string>();
let aiDiscovered: AiQuotaDiscoveredDto[] = [];
let aiBusy = false;
let aiOauthBusy = false;

const pageTitle = document.getElementById("page-title") as HTMLElement;
const pageSubtitle = document.getElementById("page-subtitle") as HTMLElement;
const statusNote = document.getElementById("status-note") as HTMLElement;
const btnThemeLight = document.getElementById("btn-theme-light") as HTMLButtonElement;
const btnThemeConsole = document.getElementById("btn-theme-console") as HTMLButtonElement;
const btnCloseTop = document.getElementById("btn-close-top") as HTMLButtonElement;
const btnReplayTutorial = document.getElementById("btn-replay-tutorial") as HTMLButtonElement;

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
const sidebarSearchInp = document.getElementById("sidebar-search-inp") as HTMLInputElement | null;
const settingsMain = document.getElementById("settings-main") as HTMLElement;

function escapeHtml(raw: string): string {
  return raw
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function isWizardMode(): boolean {
  if (tutorialReplay) return true;
  return snapshot ? !snapshot.config.onboarding_completed : false;
}

function startTutorialReplay() {
  if (!snapshot) return;
  tutorialReplay = true;
  currentStep = 1;
  snapshot.onboarding_progress = { ...snapshot.onboarding_progress, dragged: false, poked: false, morphed: false };
  void invoke("report_pet_interaction", { action: "reset" });
  renderRoot();
  setWizardStep(1);
}

function finishWizard() {
  if (tutorialReplay) {
    tutorialReplay = false;
    renderSettingsView();
    return;
  }
  void invoke("complete_onboarding");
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
    "weather",
    "pomodoro-focus",
    "health-reminder",
    "clipboard-shelf",
    "ai-quota",
    "ai-agent-hud",
    "live-pay",
    "word-cards",
    "media-smtc",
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

function destroyPreviewBot() {
  previewMountSeq += 1;
  if (previewBot) {
    try {
      previewBot.destroy();
    } catch {
      // ignore
    }
    previewBot = null;
  }
}

async function mountPreviewBot(svg: SVGSVGElement | null) {
  destroyPreviewBot();
  if (!svg || !snapshot) return;
  const seq = previewMountSeq;
  try {
    const inst = await createPetRenderer({
      svg,
      stageEl: svg.parentElement ?? undefined,
      state: "idle",
      palette: resolveEffectivePalette(snapshot.config.pet.palette, equippedGamePalette),
      followPointer: true,
      nativeDrag: false,
      pauseOffscreen: true,
      initialGameSnapshot: latestGameSnap,
    });
    if (seq !== previewMountSeq || !svg.isConnected || !snapshot) {
      inst.destroy();
      return;
    }
    previewBot = inst;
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
      equippedGamePalette = null;
      if (latestGameSnap && latestGameSnap.equipped.palette !== "none") {
        latestGameSnap = {
          ...latestGameSnap,
          equipped: { ...latestGameSnap.equipped, palette: "none" },
        };
      }
      applyBurgerTheme(pal);
      previewBot?.setPalette(pal);
      if (latestGameSnap) {
        previewBot?.applyGameVisuals?.(latestGameSnap);
      }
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
    .filter((mod) => mod.manifest.id !== "input-status")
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
      void invoke("set_module_enabled", { moduleId: id, enabled: !mod.enabled });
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
  destroyPreviewBot();
  wizardShell.style.display = "flex";
  settingsShell.style.display = "none";
  btnCloseTop.style.display = "none";
  btnReplayTutorial.style.display = "none";
  btnSkip.textContent = tutorialReplay ? "退出教程，返回设置" : "跳过引导，进入设置";
  btnFinish.textContent = tutorialReplay ? "完成教程" : "开始使用";
  pageTitle.textContent = "汉堡桌宠 · 新手引导";
  pageSubtitle.textContent = "3 步完成汉堡领养、按需开启组件与灵动岛偏好设置";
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
            <svg id="wizard-preview-bot" role="img" aria-label="汉堡预览"></svg>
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
        ["drag", "01", "自由拖动与环状常驻", "不抢当前打字焦点；可在汉堡设置中开启环状常驻与环绕快捷芯片", snapshot.onboarding_progress.dragged],
        ["poke", "02", "单击 / 双击 / 长按圆盘 / 右键菜单", "单击跳起、双击特技；长按汉堡唤出高频快捷圆盘，右键打开完整面板与设置中心", snapshot.onboarding_progress.poked],
        ["morph", "03", "拖到屏幕四边变形灵动岛", "支持顶/底/左/右四边停靠；向外拖出即变回桌面汉堡", snapshot.onboarding_progress.morphed],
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
  void mountPreviewBot(p1.querySelector<SVGSVGElement>("#wizard-preview-bot"));

  const availableMods = snapshot.modules.filter((m) => !m.manifest.coming_soon && m.manifest.id !== "input-status");
  const enabledCount = availableMods.filter((m) => m.enabled).length;
  const p2 = document.getElementById("wiz-pane-2") as HTMLElement;
  p2.innerHTML = `
    <div class="modules-banner" style="justify-content:space-between;flex-wrap:wrap;gap:8px">
      <div style="display:flex;align-items:center;gap:8px">
        ${icon("cpu", 14)}
        <span><strong>默认全部组件关闭</strong>，零后台 CPU / 内存占用，请按需挑选要开启的功能（已开启 <strong>${enabledCount} / ${availableMods.length}</strong> 个）。</span>
      </div>
      <div style="display:flex;gap:6px;flex-shrink:0">
        <button id="wiz-mod-preset" type="button" class="np-btn mini is-primary">推荐组合</button>
        <button id="wiz-mod-clear" type="button" class="np-btn mini"${enabledCount === 0 ? " disabled" : ""}>全部关闭</button>
      </div>
    </div>
    <div class="modules-grid">${renderModulesGridHtml()}</div>
  `;
  bindModulesHandlers(p2);
  p2.querySelector("#wiz-mod-preset")?.addEventListener("click", () => {
    if (!snapshot) return;
    const preset = new Set(["wireless-battery", "weather", "clipboard-shelf", "health-reminder"]);
    for (const m of snapshot.modules) {
      if (m.manifest.coming_soon) continue;
      const want = preset.has(m.manifest.id);
      if (m.enabled !== want) {
        void invoke("set_module_enabled", { moduleId: m.manifest.id, enabled: want });
      }
    }
  });
  p2.querySelector("#wiz-mod-clear")?.addEventListener("click", () => {
    if (!snapshot) return;
    for (const m of snapshot.modules) {
      if (!m.manifest.coming_soon && m.enabled) {
        void invoke("set_module_enabled", { moduleId: m.manifest.id, enabled: false });
      }
    }
  });

  const p3 = document.getElementById("wiz-pane-3") as HTMLElement;
  const g = snapshot.config.general;
  const wizMinimal = Boolean(g.minimal_capsule);
  const wizHoverOpen = Boolean(g.hover_open_module);
  const wizAutoAvoid = Boolean(g.auto_avoid);
  const wizLayout: IslandLayoutMode = g.island_layout || "single";
  p3.innerHTML = `
    <div class="sec-label" style="margin-top:0">灵动岛与交互偏好</div>
    <div class="sec-card">
      <div class="sec-row">
        <div><div class="sec-row-title">汉堡与灵动岛同时出现</div><div class="sec-row-desc">开启后桌面汉堡与屏幕边缘灵动岛共存；关闭则拖到边缘变形</div></div>
        ${switchHtml("wiz-coexist", g.coexistence_mode, g.coexistence_mode ? "同时出现" : "仅出现一个")}
      </div>
      <div class="sec-row">
        <div><div class="sec-row-title">极简刘海模式</div><div class="sec-row-desc">收起时仅显示精致窄条，鼠标悬停或点击即可展开</div></div>
        ${switchHtml("wiz-minimal", wizMinimal, wizMinimal ? "已开启" : "已关闭")}
      </div>
      <div class="sec-row">
        <div><div class="sec-row-title">滑入打开对应模组</div><div class="sec-row-desc">鼠标滑入胶囊某个小组件区域时直接打开对应模组；滑入岛仔头像则打开上次页面</div></div>
        ${switchHtml("wiz-hover-open", wizHoverOpen, wizHoverOpen ? "已开启" : "已关闭")}
      </div>
      <div class="sec-row">
        <div><div class="sec-row-title">灵动岛自动避让</div><div class="sec-row-desc">浏览器或全屏窗口在前景时自动收窄胶囊，减少遮挡</div></div>
        ${switchHtml("wiz-auto-avoid", wizAutoAvoid, wizAutoAvoid ? "已开启" : "已关闭")}
      </div>
    </div>

    <div class="sec-label">启动与快捷操作</div>
    <div class="sec-card">
      <div class="sec-row">
        <div>
          <div class="sec-row-title">开机自启动</div>
          <div class="sec-row-desc">登录 Windows 后自动启动汉堡桌宠</div>
          <div id="wiz-autostart-err" class="np-mono" style="display:none;font-size:11px;color:var(--np-danger, #e5534b);margin-top:4px"></div>
        </div>
        ${switchHtml("wiz-autostart", g.autostart, g.autostart ? "已开启" : "已关闭")}
      </div>
      <div class="sec-row">
        <div><div class="sec-row-title">展开面板默认布局</div><div class="sec-row-desc">后续可在展开灵动岛顶栏或设置中心随时切换</div></div>
        <div class="theme-seg">
          ${(
            [
              ["single", "单页"],
              ["bento", "便当"],
              ["sidebar", "侧栏"],
              ["tabs", "标签"],
              ["grid", "网格"],
              ["stack", "纵览"],
            ] as [IslandLayoutMode, string][]
          )
            .map(
              ([id, lbl]) =>
                `<button type="button" class="theme-seg-btn${wizLayout === id ? " is-active" : ""}" data-wiz-layout="${id}">${lbl}</button>`
            )
            .join("")}
        </div>
      </div>
      <div class="sec-row">
        <div><div class="sec-row-title">全局快捷键与托盘菜单</div><div class="sec-row-desc">随时呼出/收起灵动岛；右键右下角系统托盘图标可快速切换常用开关</div></div>
        ${shortcutHtml(g.toggle_island_shortcut)}
      </div>
    </div>
  `;
  p3.querySelector("#wiz-autostart")?.addEventListener("click", async () => {
    if (!snapshot) return;
    const errEl = p3.querySelector("#wiz-autostart-err") as HTMLElement | null;
    if (errEl) {
      errEl.style.display = "none";
      errEl.textContent = "";
    }
    try {
      await invoke("set_autostart", { enabled: !snapshot.config.general.autostart });
    } catch (err) {
      console.error("[hanbao-onboarding] set_autostart failed:", err);
      if (errEl) {
        errEl.textContent = `开机自启设置失败：${err instanceof Error ? err.message : String(err)}`;
        errEl.style.display = "block";
      }
    }
  });
  p3.querySelector("#wiz-coexist")?.addEventListener("click", () => {
    if (!snapshot) return;
    void invoke("set_coexistence_mode", { enabled: !snapshot.config.general.coexistence_mode });
  });
  p3.querySelector("#wiz-minimal")?.addEventListener("click", () => {
    updateGeneralPatch({ minimal_capsule: !wizMinimal });
    renderWizardView();
  });
  p3.querySelector("#wiz-hover-open")?.addEventListener("click", () => {
    updateGeneralPatch({ hover_open_module: !wizHoverOpen });
    renderWizardView();
  });
  p3.querySelector("#wiz-auto-avoid")?.addEventListener("click", () => {
    updateGeneralPatch({ auto_avoid: !wizAutoAvoid });
    renderWizardView();
  });
  p3.querySelectorAll<HTMLButtonElement>("[data-wiz-layout]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const next = btn.dataset.wizLayout as IslandLayoutMode;
      if (!next || !snapshot) return;
      snapshot.config.general.island_layout = next;
      void invoke("set_island_layout", { layout: next });
      renderWizardView();
    });
  });
}

/* ================================================================
   SETTINGS MODE RENDERING (Daozai Left Sidebar + Right Cards)
   ================================================================ */

function renderSidebar() {
  if (!snapshot) return;
  const modMap = new Map(snapshot.modules.map((m) => [m.manifest.id, m]));
  const orderedIds = getOrderedFeatureIds();
  const enabledFeatureItems = orderedIds
    .filter((id) => Boolean(modMap.get(id)?.enabled))
    .map((id) => FEATURE_META[id])
    .filter((x): x is SidebarItem => Boolean(x));
  const disabledFeatureItems = orderedIds
    .filter((id) => !modMap.get(id)?.enabled)
    .map((id) => FEATURE_META[id])
    .filter((x): x is SidebarItem => Boolean(x));

  const renderGroup = (title: string, items: SidebarItem[], sortable = false) => {
    if (items.length === 0) return "";
    const rows = items
      .map((item) => {
        const active = activeSection === item.id;
        const mod = item.moduleId ? modMap.get(item.moduleId) : undefined;
        const led = mod
          ? `<span class="np-led${mod.enabled ? " is-live" : ""}" title="${mod.enabled ? "已开启" : "已关闭"}"></span>`
          : "";
        const rightContent = sortable
          ? `<span class="nav-row-right"><span class="sidebar-grip" aria-hidden="true">${icon("grip", 11)}</span>${led}</span>`
          : led;
        return `
          <button class="nav-row${active ? " is-active" : ""}${sortable ? " is-sortable" : ""}" data-nav-sec="${item.id}"${sortable ? ` data-sidebar-sort-id="${item.id}" title="点击配置 · 按住拖动可调整顺序"` : ""}>
            <span class="nav-row-left">
              ${icon(item.iconName, 14)}
              <span class="nav-row-label">${escapeHtml(item.label)}</span>
            </span>
            ${rightContent}
          </button>
        `;
      })
      .join("");
    return `<div class="sidebar-group-label">${title}</div>${rows}`;
  };

  const q = sidebarSearchQuery.trim().toLowerCase();
  if (q) {
    const matches = SETTINGS_SEARCH_INDEX.filter((item) =>
      `${item.label} ${item.sectionLabel} ${item.keywords}`.toLowerCase().includes(q)
    );
    sidebarScroll.innerHTML =
      matches.length === 0
        ? `<div class="muted" style="padding:12px 10px;font-size:11.5px">未找到匹配设置项</div>`
        : `<div class="sidebar-group-label">搜索结果 (${matches.length})</div>` +
          matches
            .map(
              (m, idx) => `
              <button class="nav-row" data-search-hit="${idx}">
                <span class="nav-row-left" style="flex-direction:column;align-items:flex-start;gap:0">
                  <span class="nav-row-label">${escapeHtml(m.label)}</span>
                  <span class="search-result-meta">${escapeHtml(m.sectionLabel)}</span>
                </span>
              </button>`
            )
            .join("");
    sidebarScroll.querySelectorAll<HTMLButtonElement>("[data-search-hit]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const hit = matches[Number(btn.dataset.searchHit)];
        if (!hit) return;
        sidebarSearchQuery = "";
        if (sidebarSearchInp) sidebarSearchInp.value = "";
        activeSection = hit.section;
        pendingSearchHighlightSel = hit.selector;
        renderSidebar();
        renderSettingsMain();
        if (pendingSearchHighlightSel) {
          const sel = pendingSearchHighlightSel;
          pendingSearchHighlightSel = null;
          requestAnimationFrame(() => {
            const target = settingsMain.querySelector<HTMLElement>(sel);
            const container = target?.closest<HTMLElement>(".sec-row, .sec-card, .perf-style-card") ?? target;
            if (container) {
              container.scrollIntoView({ behavior: "smooth", block: "center" });
              container.classList.remove("is-search-hit");
              void container.offsetWidth;
              container.classList.add("is-search-hit");
              window.setTimeout(() => container.classList.remove("is-search-hit"), 1600);
            }
          });
        }
      });
    });
    return;
  }

  sidebarScroll.innerHTML =
    renderGroup("汉堡与岛", SYSTEM_NAV) +
    renderGroup("启用的功能模块", enabledFeatureItems, true) +
    renderGroup("未启用的功能模块", disabledFeatureItems);

  const hasUpdate = snapshot?.update?.status === "available";
  sidebarFooter.innerHTML = `
    <button class="nav-row${activeSection === "about" ? " is-active" : ""}" data-nav-sec="about">
      <span class="nav-row-left">${icon("info", 14)}<span class="nav-row-label">关于</span></span>
      ${hasUpdate ? `<span class="nav-update-dot" title="发现新版本"></span>` : ""}
    </button>
  `;

  document.querySelectorAll<HTMLButtonElement>("[data-nav-sec]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (Date.now() < suppressSidebarClickUntil) return;
      const next = btn.dataset.navSec as SettingsSectionId;
      if (next && next !== activeSection) {
        activeSection = next;
        renderSettingsView();
      }
    });
  });

  const sortableRows = Array.from(
    sidebarScroll.querySelectorAll<HTMLElement>(".nav-row[data-sidebar-sort-id]")
  );
  if (sortableRows.length >= 2) {
    let sideDrag: {
      srcId: string;
      srcEl: HTMLElement;
      startY: number;
      active: boolean;
      dropTargetId: string | null;
      dropAfter: boolean;
    } | null = null;

    const clearSideIndicators = () => {
      for (const r of sortableRows) {
        r.classList.remove("is-dragging", "drop-before", "drop-after");
      }
    };

    const onSideMove = (e: PointerEvent) => {
      if (!sideDrag) return;
      if (!sideDrag.active) {
        if (Math.abs(e.clientY - sideDrag.startY) < 4) return;
        sideDrag.active = true;
        sideDrag.srcEl.classList.add("is-dragging");
      }
      for (const r of sortableRows) r.classList.remove("drop-before", "drop-after");
      sideDrag.dropTargetId = null;

      const firstRect = sortableRows[0].getBoundingClientRect();
      const lastRect = sortableRows[sortableRows.length - 1].getBoundingClientRect();
      if (e.clientY < firstRect.top) {
        const id = sortableRows[0].dataset.sidebarSortId!;
        if (id !== sideDrag.srcId) {
          sideDrag.dropTargetId = id;
          sideDrag.dropAfter = false;
          sortableRows[0].classList.add("drop-before");
        }
        return;
      }
      if (e.clientY > lastRect.bottom) {
        const lastEl = sortableRows[sortableRows.length - 1];
        const id = lastEl.dataset.sidebarSortId!;
        if (id !== sideDrag.srcId) {
          sideDrag.dropTargetId = id;
          sideDrag.dropAfter = true;
          lastEl.classList.add("drop-after");
        }
        return;
      }

      for (const r of sortableRows) {
        const rect = r.getBoundingClientRect();
        if (e.clientY >= rect.top && e.clientY <= rect.bottom) {
          const id = r.dataset.sidebarSortId!;
          if (id !== sideDrag.srcId) {
            const after = e.clientY > rect.top + rect.height * 0.5;
            sideDrag.dropTargetId = id;
            sideDrag.dropAfter = after;
            r.classList.add(after ? "drop-after" : "drop-before");
          }
          break;
        }
      }
    };

    const onSideUp = () => {
      window.removeEventListener("pointermove", onSideMove);
      window.removeEventListener("pointerup", onSideUp);
      window.removeEventListener("pointercancel", onSideUp);
      if (!sideDrag) return;
      const { active, srcId, dropTargetId, dropAfter } = sideDrag;
      sideDrag = null;
      clearSideIndicators();
      if (active) {
        suppressSidebarClickUntil = Date.now() + 200;
        if (dropTargetId && dropTargetId !== srcId) {
          const next = orderedIds.filter((x) => x !== srcId);
          let insertIdx = next.indexOf(dropTargetId);
          if (insertIdx >= 0) {
            if (dropAfter) insertIdx += 1;
            next.splice(insertIdx, 0, srcId);
            updateGeneralPatch({ page_order: next });
            renderSettingsView();
          }
        }
      }
    };

    for (const row of sortableRows) {
      row.addEventListener("pointerdown", (e) => {
        if (e.button !== 0) return;
        const srcId = row.dataset.sidebarSortId;
        if (!srcId) return;
        e.preventDefault();
        sideDrag = {
          srcId,
          srcEl: row,
          startY: e.clientY,
          active: false,
          dropTargetId: null,
          dropAfter: false,
        };
        window.addEventListener("pointermove", onSideMove);
        window.addEventListener("pointerup", onSideUp);
        window.addEventListener("pointercancel", onSideUp);
      });
    }
  }
}

function renderModuleDisabledHint(modName: string): string {
  return `<div class="sec-card"><div class="sec-disabled-hint">${icon("info", 14)}<span>开启「${escapeHtml(modName)}」后可配置以下参数；关闭时后台零 CPU / 内存占用。</span></div></div>`;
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
  destroyPreviewBot();
  const g = snapshot.config.general;
  const modMap = new Map(snapshot.modules.map((m) => [m.manifest.id, m]));
  const theme = getUiTheme();

  if (activeSection === "general") {
    const hideCapture = Boolean(g.hide_from_capture);

    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">通用与系统</h2>
        <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
      </div>

      <div class="sec-label">启动与形态</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">开机自启动</div>
            <div class="sec-row-desc">登录 Windows 后自动启动汉堡桌宠</div>
          </div>
          ${switchHtml("set-autostart", g.autostart, g.autostart ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">汉堡与灵动岛同时出现</div>
            <div class="sec-row-desc">开启：桌面汉堡与边缘灵动岛共存；关闭：拖到屏幕边缘变形为胶囊，向外拖出变回汉堡</div>
          </div>
          ${switchHtml("set-coexist", g.coexistence_mode, g.coexistence_mode ? "同时出现" : "仅出现一个")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">全局展开 / 收起快捷键</div>
            <div class="sec-row-desc">在任意应用前快速呼出或收起灵动岛</div>
          </div>
          ${shortcutHtml(g.toggle_island_shortcut)}
        </div>
      </div>

      <div class="sec-label">界面与隐私</div>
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
        <div class="sec-row">
          <div>
            <div class="sec-row-title">在截图和录屏中隐藏</div>
            <div class="sec-row-desc">通过 Windows 窗口显示亲和性将桌面汉堡与灵动岛从截图、录屏和屏幕共享中排除</div>
          </div>
          ${switchHtml("set-hide-capture", hideCapture, hideCapture ? "已开启" : "已关闭")}
        </div>
      </div>

      <div class="sec-label">时间与日期格式</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">时间制式</div>
            <div class="sec-row-desc">选择灵动岛与汉堡隧道时钟使用 24 小时制或 12 小时制</div>
          </div>
          <div class="theme-seg">
            <button id="sec-clk-24" class="theme-seg-btn${!g.clock_12h ? " is-active" : ""}">24 小时</button>
            <button id="sec-clk-12" class="theme-seg-btn${g.clock_12h ? " is-active" : ""}">12 小时</button>
          </div>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">边缘胶囊显示秒数</div>
            <div class="sec-row-desc">边缘灵动岛胶囊时钟精确到秒（如 14:32:08；环状顶部隧道自动省略秒数）</div>
          </div>
          ${switchHtml("sec-clk-sec", Boolean(g.clock_seconds), g.clock_seconds ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">边缘胶囊日期常驻</div>
            <div class="sec-row-desc">在收起态横向胶囊时钟前显示月/日（如 12/3）</div>
          </div>
          ${switchHtml("sec-cap-date", Boolean(g.show_date_in_capsule), g.show_date_in_capsule ? "已开启" : "已关闭")}
        </div>
      </div>
    `;

    settingsMain.querySelector("#set-autostart")?.addEventListener("click", async () => {
      try {
        await invoke("set_autostart", { enabled: !g.autostart });
      } catch (err) {
        console.error("[hanbao-settings] set_autostart failed:", err);
        showToast("开机自启设置失败，请检查权限或重试");
      }
    });
    settingsMain.querySelector("#set-coexist")?.addEventListener("click", () => {
      void invoke("set_coexistence_mode", { enabled: !g.coexistence_mode });
    });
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
    return;
  }

  if (activeSection === "pet") {
    const sz = snapshot.config.pet.size_px || 220;
    const fps = snapshot.config.pet.idle_fps || 30;
    const petIslandMode: PetIslandMode =
      snapshot.config.pet.pet_island_mode ??
      (snapshot.config.pet.hover_island_enabled === false ? "off" : "orbit");
    const orbitAutoRotate = snapshot.config.pet.orbit_auto_rotate !== false;
    const ambientBubble = snapshot.config.pet.ambient_bubble_enabled !== false;
    const nightSleep = snapshot.config.pet.night_sleep_enabled !== false;

    const TUNNEL_META: {
      id: string;
      label: string;
      color: string;
      iconName: IconName | null;
      sample: string;
    }[] = [
      { id: "clock", label: "时钟", color: "#5CA0F0", iconName: null, sample: "" },
      { id: "pomodoro-focus", label: "番茄专注", color: "#FB7185", iconName: "timer", sample: "24:10" },
      { id: "sysinfo", label: "性能", color: "#38BDF8", iconName: "cpu", sample: "34%" },
      { id: "weather", label: "天气", color: "#FBBF24", iconName: "sun", sample: "24°" },
      { id: "wireless-battery", label: "电量", color: "#34D399", iconName: "battery", sample: "88%" },
      { id: "health-water", label: "喝水提醒", color: "#2DD4BF", iconName: "droplet", sample: "600ml" },
      { id: "health-sedentary", label: "久坐提醒", color: "#F59E0B", iconName: "chair", sample: "25m" },
      { id: "clipboard-shelf", label: "剪贴板", color: "#A78BFA", iconName: "clipboard", sample: "4" },
      { id: "ai-quota", label: "AI 额度", color: "#10A37F", iconName: "spark", sample: "85%" },
      { id: "media-smtc", label: "媒体歌词", color: "#1DB954", iconName: "lyrics", sample: "▶" },
    ];
    const tunnelMetaMap = new Map(TUNNEL_META.map((m) => [m.id, m]));
    const defaultTunnelOrder = TUNNEL_META.map((m) => m.id);
    const savedTunnelOrder = snapshot.config.pet.orbit_tunnel_order ?? [];
    const tunnelOrder = [
      ...savedTunnelOrder.filter((id) => tunnelMetaMap.has(id)),
      ...defaultTunnelOrder.filter((id) => !savedTunnelOrder.includes(id)),
    ];
    const savedSelected = snapshot.config.pet.orbit_tunnel_modules ?? [
      "clock",
      "pomodoro-focus",
    ];
    const selectedSet = new Set(savedSelected.filter((id) => tunnelMetaMap.has(id)).slice(0, 3));
    const orderedSelected = tunnelOrder.filter((id) => selectedSet.has(id)).slice(0, 3);
    const isDefaultTunnelOrder = tunnelOrder.every((id, idx) => id === defaultTunnelOrder[idx]);

    const nowClock = new Date();
    const rawH = nowClock.getHours();
    const clockH = g.clock_12h ? rawH % 12 || 12 : rawH;
    const previewClockText = `${String(clockH).padStart(2, "0")}:${String(nowClock.getMinutes()).padStart(2, "0")}`;
    const tunnelPreviewIds = orderedSelected.length > 0 ? orderedSelected : ["clock"];
    const tunnelPreviewHtml = tunnelPreviewIds
      .map((id) => {
        const meta = tunnelMetaMap.get(id)!;
        const txt = id === "clock" ? previewClockText : meta.sample;
        const ic = meta.iconName ? `<span style="display:inline-flex;align-items:center">${icon(meta.iconName, 10)}</span>` : "";
        return `<span style="display:inline-flex;align-items:center;gap:3px">${ic}<span>${escapeHtml(txt)}</span></span>`;
      })
      .join(`<span class="tunnel-preview-sep">·</span>`);

    const tunnelChipGridHtml = renderChipGridHtml(
      tunnelOrder.map((id) => {
        const meta = tunnelMetaMap.get(id)!;
        return {
          id: meta.id,
          label: meta.label,
          color: meta.color,
          selected: selectedSet.has(meta.id),
        };
      })
    );

    const RING_META = TUNNEL_META.filter((m) => m.id !== "clock");
    const ringMetaMap = new Map(RING_META.map((m) => [m.id, m]));
    const defaultRingOrder = RING_META.map((m) => m.id);
    const savedRingOrder = snapshot.config.pet.orbit_ring_order ?? [];
    const ringOrder = [
      ...savedRingOrder.filter((id) => ringMetaMap.has(id)),
      ...defaultRingOrder.filter((id) => !savedRingOrder.includes(id)),
    ];
    const savedRingSelected = snapshot.config.pet.orbit_ring_modules ?? defaultRingOrder;
    const ringSelectedSet = new Set(savedRingSelected.filter((id) => ringMetaMap.has(id)));
    const ringSelected = ringOrder.filter((id) => ringSelectedSet.has(id));
    const isDefaultRingOrder = ringOrder.every((id, idx) => id === defaultRingOrder[idx]);

    const ringChipGridHtml = renderChipGridHtml(
      ringOrder.map((id) => {
        const meta = ringMetaMap.get(id)!;
        return {
          id: meta.id,
          label: selectedSet.has(meta.id) ? `${meta.label} · 顶部` : meta.label,
          color: meta.color,
          selected: ringSelectedSet.has(meta.id),
        };
      })
    );

    const orbitSettingsHtml =
      petIslandMode === "orbit"
        ? `
        <div class="sec-row">
          <div>
            <div class="sec-row-title">环轨自动旋转</div>
            <div class="sec-row-desc">开启后下方圆形组件沿轨道持续匀速轮转；关闭后静止排布在汉堡下方弧段（仍支持滚轮轻拨）</div>
          </div>
          ${switchHtml("set-orbit-auto-rotate", orbitAutoRotate, orbitAutoRotate ? "已开启" : "已关闭")}
        </div>
        <div class="np-drawer${orbitDrawerOpen ? " is-open" : ""}">
          <button id="btn-toggle-orbit-drawer" class="np-drawer-head" type="button">
            <div class="np-drawer-head-left">
              <span class="np-drawer-title">自定义隧道与环轨模块</span>
              <span class="np-drawer-sub">顶部 ${orderedSelected.length}/3 · 环轨 ${ringSelected.length}/${RING_META.length}（点击展开拖拽搭配与排序）</span>
            </div>
            <div class="np-drawer-head-right">
              <div class="tunnel-preview-bar" title="顶部隧道实时排版预览">${tunnelPreviewHtml}</div>
              <span class="np-drawer-chevron">${icon("chevronRight", 14)}</span>
            </div>
          </button>
          ${
            orbitDrawerOpen
              ? `<div class="np-drawer-body">
                  <div class="np-drawer-section" style="display:flex;flex-direction:column;gap:8px">
                    <div class="tunnel-header-row">
                      <div>
                        <div class="sec-row-title">顶部 1/3 隧道模块分配</div>
                        <div class="sec-row-desc">自由搭配顶部固定文字舱（最多 3 项）；未选中的模块将以圆形组件排入下方轨道</div>
                      </div>
                      <span class="tunnel-count-badge">已选 ${orderedSelected.length} / 3</span>
                    </div>
                    <div id="orbit-tunnel-grid" style="width:100%">${tunnelChipGridHtml}</div>
                    <div class="np-chip-footer">
                      <span class="np-chip-hint">点击勾选（最多 3 个），拖动调整左右顺序；时钟在顶部隧道自动省略秒数。</span>
                      <button id="btn-tunnel-reset-order" class="np-btn mini" type="button" ${isDefaultTunnelOrder ? "disabled" : ""}>恢复默认顺序</button>
                    </div>
                  </div>
                  <div class="np-drawer-section" style="display:flex;flex-direction:column;gap:8px">
                    <div class="tunnel-header-row">
                      <div>
                        <div class="sec-row-title">下方 2/3 环轨圆形模块分配</div>
                        <div class="sec-row-desc">自由搭配下方旋转轨道上的圆形组件（已在顶部隧道显示的模块会自动去重）</div>
                      </div>
                      <span class="tunnel-count-badge">已选 ${ringSelected.length} / ${RING_META.length}</span>
                    </div>
                    <div id="orbit-ring-grid" style="width:100%">${ringChipGridHtml}</div>
                    <div class="np-chip-footer">
                      <span class="np-chip-hint">点击勾选显示，拖动调整环轨排列顺序；模块需在左侧启用后才会实时显示。</span>
                      <button id="btn-ring-reset-order" class="np-btn mini" type="button" ${isDefaultRingOrder ? "disabled" : ""}>恢复默认顺序</button>
                    </div>
                  </div>
                </div>`
              : ""
          }
        </div>`
        : "";

    const bubbleRowHtml =
      petIslandMode === "orbit"
        ? `
        <div class="sec-row">
          <div>
            <div class="sec-row-title">悬浮提醒气泡</div>
            <div class="sec-row-desc">环状常驻模式下已由环轨直接展示提醒</div>
          </div>
          <span class="np-tag">环轨接管</span>
        </div>`
        : `
        <div class="sec-row">
          <div>
            <div class="sec-row-title">悬浮提醒气泡</div>
            <div class="sec-row-desc">喝水、久坐、番茄专注或低电量时在汉堡头顶弹出可点击小气泡</div>
          </div>
          ${switchHtml("set-pet-ambient-bubble", ambientBubble, ambientBubble ? "已开启" : "已关闭")}
        </div>`;

    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">汉堡吉祥物</h2>
        <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
      </div>

      <div class="sec-label">配色与形态校准</div>
      <div class="adopt-layout">
        <div>
          <div class="preview-shell">
            <div class="preview-box np-ticks">
              <div class="preview-reticle" aria-hidden="true"></div>
              <span class="preview-tag-tl">LIVE SVG</span>
              <span class="preview-tag-br" id="preview-scale-tag">SCALE: ${sz} PX</span>
              <svg id="settings-preview-bot" role="img" aria-label="汉堡预览"></svg>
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

      <div class="sec-label">汉堡灵动岛形态</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">悬浮汉堡灵动岛形态</div>
            <div class="sec-row-desc">${
              petIslandMode === "orbit"
                ? "单环摩天轮环绕汉堡，顶部 1/3 隧道展示长文本与跑马灯，其余 2/3 承载圆形模块；拖拽或靠边时自动隐入"
                : petIslandMode === "hover"
                  ? "鼠标悬停汉堡时贴身弹出便携胶囊与面板；移开后自动收起"
                  : "仅保留纯桌面汉堡互动，点击或悬停不弹出悬浮灵动岛"
            }</div>
          </div>
          <div class="theme-seg">
            <button class="theme-seg-btn${petIslandMode === "off" ? " is-active" : ""}" data-pet-island-mode="off">关闭</button>
            <button class="theme-seg-btn${petIslandMode === "hover" ? " is-active" : ""}" data-pet-island-mode="hover">悬停弹出</button>
            <button class="theme-seg-btn${petIslandMode === "orbit" ? " is-active" : ""}" data-pet-island-mode="orbit">环状常驻</button>
          </div>
        </div>
        ${orbitSettingsHtml}
      </div>

      <div class="sec-label">互动与陪伴</div>
      <div class="sec-card">
        ${bubbleRowHtml}
        <div class="sec-row">
          <div>
            <div class="sec-row-title">夜间自动入睡</div>
            <div class="sec-row-desc">深夜时段无交互自动进入柔和睡眠呼吸状态，点击或互动随时唤醒</div>
          </div>
          ${switchHtml("set-pet-night-sleep", nightSleep, nightSleep ? "已开启" : "已关闭")}
        </div>
      </div>
    `;

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-pet-island-mode]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const mode = btn.dataset.petIslandMode as PetIslandMode;
        if (!mode || !snapshot) return;
        snapshot.config.pet.pet_island_mode = mode;
        snapshot.config.pet.hover_island_enabled = mode !== "off";
        void invoke("update_pet_settings", { patch: { pet_island_mode: mode } });
        renderSettingsMain();
      });
    });
    settingsMain.querySelector("#set-orbit-auto-rotate")?.addEventListener("click", () => {
      if (!snapshot) return;
      const next = !orbitAutoRotate;
      snapshot.config.pet.orbit_auto_rotate = next;
      void invoke("update_pet_settings", { patch: { orbit_auto_rotate: next } });
      renderSettingsMain();
    });
    settingsMain.querySelector("#btn-toggle-orbit-drawer")?.addEventListener("click", () => {
      orbitDrawerOpen = !orbitDrawerOpen;
      renderSettingsMain();
    });
    const tunnelGridHost = settingsMain.querySelector<HTMLElement>("#orbit-tunnel-grid .np-chip-grid");
    if (tunnelGridHost) {
      bindDraggableChipGrid(tunnelGridHost, {
        getOrder: () => tunnelOrder,
        onToggle: (id) => {
          if (!snapshot) return;
          const nextSelected = new Set(selectedSet);
          if (nextSelected.has(id)) {
            nextSelected.delete(id);
          } else {
            if (nextSelected.size >= 3) {
              showToast("顶部隧道最多固定 3 个模块，请先取消一个");
              return;
            }
            nextSelected.add(id);
          }
          const nextModules = tunnelOrder.filter((x) => nextSelected.has(x)).slice(0, 3);
          snapshot.config.pet.orbit_tunnel_modules = nextModules;
          snapshot.config.pet.orbit_tunnel_order = tunnelOrder;
          void invoke("update_pet_settings", {
            patch: { orbit_tunnel_modules: nextModules, orbit_tunnel_order: tunnelOrder },
          });
          renderSettingsMain();
        },
        onReorder: (nextOrder) => {
          if (!snapshot) return;
          const nextModules = nextOrder.filter((x) => selectedSet.has(x)).slice(0, 3);
          snapshot.config.pet.orbit_tunnel_order = nextOrder;
          snapshot.config.pet.orbit_tunnel_modules = nextModules;
          void invoke("update_pet_settings", {
            patch: { orbit_tunnel_order: nextOrder, orbit_tunnel_modules: nextModules },
          });
          renderSettingsMain();
        },
      });
    }
    settingsMain.querySelector("#btn-tunnel-reset-order")?.addEventListener("click", () => {
      if (!snapshot) return;
      const nextModules = defaultTunnelOrder.filter((x) => selectedSet.has(x)).slice(0, 3);
      snapshot.config.pet.orbit_tunnel_order = defaultTunnelOrder;
      snapshot.config.pet.orbit_tunnel_modules = nextModules;
      void invoke("update_pet_settings", {
        patch: { orbit_tunnel_order: defaultTunnelOrder, orbit_tunnel_modules: nextModules },
      });
      renderSettingsMain();
    });
    const ringGridHost = settingsMain.querySelector<HTMLElement>("#orbit-ring-grid .np-chip-grid");
    if (ringGridHost) {
      bindDraggableChipGrid(ringGridHost, {
        getOrder: () => ringOrder,
        onToggle: (id) => {
          if (!snapshot) return;
          const nextSelected = new Set(ringSelectedSet);
          if (nextSelected.has(id)) nextSelected.delete(id);
          else nextSelected.add(id);
          const nextModules = ringOrder.filter((x) => nextSelected.has(x));
          snapshot.config.pet.orbit_ring_modules = nextModules;
          snapshot.config.pet.orbit_ring_order = ringOrder;
          void invoke("update_pet_settings", {
            patch: { orbit_ring_modules: nextModules, orbit_ring_order: ringOrder },
          });
          renderSettingsMain();
        },
        onReorder: (nextOrder) => {
          if (!snapshot) return;
          const nextModules = nextOrder.filter((x) => ringSelectedSet.has(x));
          snapshot.config.pet.orbit_ring_order = nextOrder;
          snapshot.config.pet.orbit_ring_modules = nextModules;
          void invoke("update_pet_settings", {
            patch: { orbit_ring_order: nextOrder, orbit_ring_modules: nextModules },
          });
          renderSettingsMain();
        },
      });
    }
    settingsMain.querySelector("#btn-ring-reset-order")?.addEventListener("click", () => {
      if (!snapshot) return;
      const nextModules = defaultRingOrder.filter((x) => ringSelectedSet.has(x));
      snapshot.config.pet.orbit_ring_order = defaultRingOrder;
      snapshot.config.pet.orbit_ring_modules = nextModules;
      void invoke("update_pet_settings", {
        patch: { orbit_ring_order: defaultRingOrder, orbit_ring_modules: nextModules },
      });
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-pet-ambient-bubble")?.addEventListener("click", () => {
      if (!snapshot) return;
      const next = !ambientBubble;
      snapshot.config.pet.ambient_bubble_enabled = next;
      void invoke("update_pet_settings", { patch: { ambient_bubble_enabled: next } });
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-pet-night-sleep")?.addEventListener("click", () => {
      if (!snapshot) return;
      const next = !nightSleep;
      snapshot.config.pet.night_sleep_enabled = next;
      void invoke("update_pet_settings", { patch: { night_sleep_enabled: next } });
      renderSettingsMain();
    });
    bindAppearanceHandlers(settingsMain);
    void mountPreviewBot(settingsMain.querySelector<SVGSVGElement>("#settings-preview-bot"));
    return;
  }

  if (activeSection === "island") {
    const edge: DockEdge = snapshot.dock_edge || "top";
    const ratioPct = Math.round((snapshot.dock_ratio ?? 0.5) * 100);
    const isSide = edge === "left" || edge === "right";
    const posLabel =
      ratioPct === 50
        ? "居中 (50%)"
        : ratioPct < 50
          ? `${isSide ? "偏上" : "偏左"} ${ratioPct}%`
          : `${isSide ? "偏下" : "偏右"} ${ratioPct}%`;

    const minimalOn = Boolean(g.minimal_capsule);
    const hoverOpenModule = Boolean(g.hover_open_module);
    const hoverPageNav = Boolean(g.hover_page_nav);
    const mascotOn = g.show_mascot_in_capsule !== false;
    const mascotPos: MascotCapsulePosition = g.mascot_capsule_position ?? "left";
    const layout: IslandLayoutMode = g.island_layout || "single";
    const panelStyle: IslandPanelStyle = g.island_panel_style || "instrument";
    const showShortcuts = g.show_page_shortcuts !== false;
    const hideArrows = Boolean(g.hide_page_arrows);
    const inputStatusMod = modMap.get("input-status");
    const inputStatusEnabled = Boolean(inputStatusMod?.enabled);
    const inpSaved = (snapshot.config.modules["input-status"]?.settings ?? {}) as Partial<InputStatusPayload>;
    const inpLive = snapshot.module_data["input-status"] as InputStatusPayload | undefined;
    const inpShowLang = inpSaved.show_lang_indicator ?? inpLive?.show_lang_indicator ?? true;
    const inpShowCaps = inpSaved.show_caps_indicator ?? inpLive?.show_caps_indicator ?? true;
    const inpShowNum = inpSaved.show_num_indicator ?? inpLive?.show_num_indicator ?? false;
    const inpShowScroll = inpSaved.show_scroll_indicator ?? inpLive?.show_scroll_indicator ?? false;
    const inpCapsHud = inpSaved.caps_lock_hud ?? inpLive?.caps_lock_hud ?? true;
    const inpLangHud = inpSaved.input_language_hud ?? inpLive?.input_language_hud ?? true;

    const avoidApps = g.avoid_apps ?? [];
    const avoidOn = Boolean(g.auto_avoid);
    const avoidFullscreen = g.avoid_fullscreen !== false;
    const avoidBrowsers = g.avoid_browsers !== false;
    const gameGuardOn = g.fullscreen_game_guard !== false;
    const passthroughOn = Boolean(g.mouse_passthrough_enabled);
    const passthroughKey = g.mouse_passthrough_key || "Alt";
    const passthroughKeyOptions = [
      "Alt", "Ctrl", "Shift",
      "F1", "F2", "F3", "F4", "F5", "F6",
      "F7", "F8", "F9", "F10", "F11", "F12",
    ];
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

    const avoidSubrowsHtml = avoidOn
      ? `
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
        ${avoidPickerHtml}`
      : "";

    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">边缘灵动岛</h2>
        <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
      </div>

      <div class="sec-label">停靠与位置</div>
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

      <div class="sec-label">胶囊外观</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">极简刘海模式</div>
            <div class="sec-row-desc">收起时隐藏内容仅显示一条精致窄条，鼠标悬停或点击立刻展开完整面板</div>
          </div>
          ${switchHtml("set-minimal", minimalOn, minimalOn ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">${g.click_to_expand ? "点击打开对应模组" : "滑入打开对应模组"}</div>
            <div class="sec-row-desc">${
              g.click_to_expand
                ? "点击灵动岛胶囊的某个小组件区域时直接展开对应模组；点击汉堡头像或空白处则打开上次页面"
                : "鼠标滑入灵动岛胶囊的某个小组件区域时直接展开对应模组；滑入汉堡头像或空白处则打开上次页面"
            }</div>
          </div>
          ${switchHtml("set-hover-open-mod", hoverOpenModule, hoverOpenModule ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">悬停切换页面</div>
            <div class="sec-row-desc">指针停在面板侧栏或标签快捷入口约 200ms 自动切页（默认关闭，手动点击始终有效）</div>
          </div>
          ${switchHtml("set-hover-page-nav", hoverPageNav, hoverPageNav ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">展开方式</div>
            <div class="sec-row-desc">选择鼠标悬停自动展开，或仅点击胶囊/细线时展开（防误触）</div>
          </div>
          <div class="theme-seg">
            <button class="theme-seg-btn${!g.click_to_expand ? " is-active" : ""}" data-expand-mode="hover">悬停展开</button>
            <button class="theme-seg-btn${g.click_to_expand ? " is-active" : ""}" data-expand-mode="click">点击展开</button>
          </div>
        </div>
        ${
          minimalOn
            ? `<div class="sec-row">
                <div>
                  <div class="sec-row-title">极简细线宽感应区</div>
                  <div class="sec-row-desc">扩大极简细线的鼠标唤醒范围，减少悬停边缘时的触发延迟</div>
                </div>
                ${switchHtml("set-minimal-wide", Boolean(g.minimal_hover_wide), g.minimal_hover_wide ? "宽范围" : "标准")}
              </div>`
            : ""
        }
        <div class="sec-row">
          <div>
            <div class="sec-row-title">多屏跟随鼠标</div>
            <div class="sec-row-desc">灵动岛收起时，鼠标停留在其他显示器超过 0.35 秒后自动切换停靠屏</div>
          </div>
          ${switchHtml("set-follow-mouse", Boolean(g.follow_mouse_display), g.follow_mouse_display ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">时钟时区</div>
            <div class="sec-row-desc">仅影响灵动岛胶囊时钟显示；健康与番茄钟提醒仍按系统本地时间触发</div>
          </div>
          <select id="sel-clock-tz" class="np-input" style="width:170px;padding:4px 6px;font-size:11.5px">
            ${[
              ["", "系统本地时间"],
              ["Asia/Shanghai", "北京 / 上海 (UTC+8)"],
              ["Asia/Tokyo", "东京 (UTC+9)"],
              ["Asia/Seoul", "首尔 (UTC+9)"],
              ["Asia/Singapore", "新加坡 (UTC+8)"],
              ["Europe/London", "伦敦 (GMT/BST)"],
              ["Europe/Berlin", "柏林 (CET/CEST)"],
              ["America/New_York", "纽约 (ET)"],
              ["America/Los_Angeles", "洛杉矶 (PT)"],
              ["UTC", "协调世界时 (UTC)"],
            ]
              .map(
                ([val, label]) =>
                  `<option value="${val}"${(g.clock_timezone ?? "") === val ? " selected" : ""}>${label}</option>`
              )
              .join("")}
          </select>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">消息边缘亮光</div>
            <div class="sec-row-desc">收到新健康提醒或 AI 待确认消息时，灵动岛轮廓闪烁一次提示色</div>
          </div>
          ${switchHtml("set-edge-glow", g.edge_glow_enabled !== false, g.edge_glow_enabled !== false ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">通知停留时长</div>
            <div class="sec-row-desc">调整桌面端/灵动岛短提醒与提示动画的自动收起时长</div>
          </div>
          <div class="theme-seg">
            ${[4, 8, 12]
              .map(
                (sec) =>
                  `<button class="theme-seg-btn${(g.notification_duration_secs ?? 8) === sec ? " is-active" : ""}" data-notif-dur="${sec}">${sec}s</button>`
              )
              .join("")}
          </div>
        </div>
        ${
          minimalOn
            ? ""
            : `<div class="sec-row">
                <div>
                  <div class="sec-row-title">灵动岛吉祥物表情脸</div>
                  <div class="sec-row-desc">在收起态胶囊内展示汉堡双眸，跟随桌面鼠标视线移动，听歌/专注/提醒时同步表情</div>
                </div>
                ${switchHtml("set-cap-mascot", mascotOn, mascotOn ? "已开启" : "已关闭")}
              </div>
              ${
                mascotOn
                  ? `<div class="sec-row">
                      <div>
                        <div class="sec-row-title">吉祥物表情位置</div>
                        <div class="sec-row-desc">选择汉堡双眸在收起态灵动岛胶囊中的显示位置</div>
                      </div>
                      <div class="theme-seg">
                        ${(["left", "center", "right"] as MascotCapsulePosition[])
                          .map((p) => {
                            const lbl = p === "left" ? "左侧" : p === "center" ? "居中" : "右侧";
                            return `<button class="theme-seg-btn${mascotPos === p ? " is-active" : ""}" data-mascot-pos="${p}">${lbl}</button>`;
                          })
                          .join("")}
                      </div>
                    </div>`
                  : ""
              }`
        }
        <div class="sec-row">
          <div>
            <div class="sec-row-title">OLED 像素偏移</div>
            <div class="sec-row-desc">收起静止时沿停靠边每 45 秒缓慢微移 1 像素（±3px），减轻 OLED 屏幕静态显示残影，不改动保存的位置</div>
          </div>
          ${switchHtml("set-oled-shift", Boolean(g.oled_pixel_shift), g.oled_pixel_shift ? "已开启" : "已关闭")}
        </div>
      </div>

      <div class="sec-label">键盘与输入状态灯</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">启用输入状态灯</div>
            <div class="sec-row-desc">在灵动岛最右侧常驻中/英、Caps / Num / Scroll 锁定灯及切换短提示；关闭时后台零钩子</div>
          </div>
          ${switchHtml("isl-inp-enabled", inputStatusEnabled, inputStatusEnabled ? "已开启" : "已关闭")}
        </div>
        ${
          inputStatusEnabled
            ? `
              <div class="sec-row">
                <div>
                  <div class="sec-row-title">中 / 英输入模式徽章</div>
                  <div class="sec-row-desc">在灵动岛最右侧常驻显示当前输入模式（中文显示「中」，英文显示「英」）</div>
                </div>
                ${switchHtml("isl-inp-show-lang", inpShowLang, inpShowLang ? "已开启" : "已关闭")}
              </div>
              <div class="sec-row">
                <div>
                  <div class="sec-row-title">大写锁定（Caps Lock）绿色指示灯</div>
                  <div class="sec-row-desc">大写开启时，在灵动岛最右侧常驻显示绿色 ↑ 箭头图标</div>
                </div>
                ${switchHtml("isl-inp-show-caps", inpShowCaps, inpShowCaps ? "已开启" : "已关闭")}
              </div>
              <div class="sec-row">
                <div>
                  <div class="sec-row-title">数字小键盘（Num Lock）指示灯</div>
                  <div class="sec-row-desc">在灵动岛最右侧显示 NUM 状态小灯</div>
                </div>
                ${switchHtml("isl-inp-show-num", inpShowNum, inpShowNum ? "已开启" : "已关闭")}
              </div>
              <div class="sec-row">
                <div>
                  <div class="sec-row-title">滚动锁定（Scroll Lock）指示灯</div>
                  <div class="sec-row-desc">在灵动岛最右侧显示 SCR 状态小灯</div>
                </div>
                ${switchHtml("isl-inp-show-scroll", inpShowScroll, inpShowScroll ? "已开启" : "已关闭")}
              </div>
              <div class="sec-row">
                <div>
                  <div class="sec-row-title">大写锁定切换提示动画</div>
                  <div class="sec-row-desc">按下 Caps Lock 时在灵动岛弹出短提示动画（静默模式下自动屏蔽）</div>
                </div>
                ${switchHtml("isl-inp-caps-hud", inpCapsHud, inpCapsHud ? "已开启" : "已关闭")}
              </div>
              <div class="sec-row">
                <div>
                  <div class="sec-row-title">中英文输入法切换提示动画</div>
                  <div class="sec-row-desc">切换输入语言时在灵动岛弹出短提示动画（静默模式下自动屏蔽）</div>
                </div>
                ${switchHtml("isl-inp-lang-hud", inpLangHud, inpLangHud ? "已开启" : "已关闭")}
              </div>
            `
            : ""
        }
      </div>

      <div class="sec-label">展开面板排列与样式</div>
      <div class="sec-card">
        <div class="sec-row" style="flex-direction:column;align-items:stretch;gap:4px">
          <div>
            <div class="sec-row-title">面板排列布局（6 种）</div>
            <div class="sec-row-desc">选择灵动岛展开后各功能模块的组织方式，也可直接点击岛顶栏的布局按钮循环切换</div>
          </div>
          <div class="visual-grid-3">
            ${(
              [
                {
                  id: "single",
                  name: "单页切换",
                  desc: "单模块占满面板，细节完整",
                  wf: `<div class="wf-block" style="height:100%"></div>`,
                  cols: "1fr",
                },
                {
                  id: "bento",
                  name: "便当看板",
                  desc: "1 主卡横跨 + 多卫星卡",
                  wf: `<div class="wf-block" style="grid-column:1/-1;height:14px"></div><div class="wf-block"></div><div class="wf-block"></div>`,
                  cols: "1fr 1fr",
                },
                {
                  id: "sidebar",
                  name: "左侧导航",
                  desc: "左侧模块栏 + 右侧详情",
                  wf: `<div class="wf-block" style="width:14px"></div><div class="wf-block"></div>`,
                  cols: "14px 1fr",
                },
                {
                  id: "tabs",
                  name: "顶部标签",
                  desc: "顶部胶囊切换 + 详情区",
                  wf: `<div class="wf-block" style="height:6px"></div><div class="wf-block" style="height:18px"></div>`,
                  cols: "1fr",
                },
                {
                  id: "grid",
                  name: "双列网格",
                  desc: "两列精简总览卡片",
                  wf: `<div class="wf-block"></div><div class="wf-block"></div><div class="wf-block"></div><div class="wf-block"></div>`,
                  cols: "1fr 1fr",
                },
                {
                  id: "stack",
                  name: "纵向信息流",
                  desc: "单列紧凑瀑布流列表",
                  wf: `<div class="wf-block" style="height:8px"></div><div class="wf-block" style="height:8px"></div><div class="wf-block" style="height:8px"></div>`,
                  cols: "1fr",
                },
              ] as { id: IslandLayoutMode; name: string; desc: string; wf: string; cols: string }[]
            )
              .map(
                (opt) => `<button type="button" class="visual-opt${layout === opt.id ? " is-active" : ""}" data-island-layout="${opt.id}">
                  <div class="visual-wireframe" style="grid-template-columns:${opt.cols}">${opt.wf}</div>
                  <div class="visual-opt-title">${opt.name}</div>
                  <div class="visual-opt-desc">${opt.desc}</div>
                </button>`
              )
              .join("")}
          </div>
        </div>

        <div class="sec-row" style="flex-direction:column;align-items:stretch;gap:4px">
          <div>
            <div class="sec-row-title">面板视觉样式（5 种）</div>
            <div class="sec-row-desc">切换展开面板的质感、圆角、边框与背景纹理风格</div>
          </div>
          <div class="visual-grid-5">
            ${(
              [
                { id: "instrument", name: "宇航仪表", desc: "默认工业图纸" },
                { id: "glass", name: "液态通透", desc: "大圆角磨砂玻璃" },
                { id: "minimal", name: "极简无界", desc: "去边框分割线" },
                { id: "hud", name: "战术终端", desc: "直角瞄准框线" },
                { id: "card", name: "柔和卡片", desc: "高圆角立体阴影" },
              ] as { id: IslandPanelStyle; name: string; desc: string }[]
            )
              .map(
                (st) => `<button type="button" class="visual-opt${panelStyle === st.id ? " is-active" : ""}" data-panel-style="${st.id}">
                  <div class="visual-opt-title">${st.name}</div>
                  <div class="visual-opt-desc">${st.desc}</div>
                </button>`
              )
              .join("")}
          </div>
        </div>
        ${
          layout === "single"
            ? `<div class="sec-row">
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
              </div>`
            : ""
        }
      </div>

      <div class="sec-label">交互与防误触</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">按键鼠标穿透</div>
            <div class="sec-row-desc">开启后按住指定按键即可穿透点击灵动岛下方窗口，正常悬停与点击不受影响</div>
          </div>
          ${switchHtml("set-passthrough-enabled", passthroughOn, passthroughOn ? "已开启" : "已关闭")}
        </div>
        ${
          passthroughOn
            ? `<div class="sec-row" style="border-top:1px solid var(--np-rule)">
                <div>
                  <div class="sec-row-title">穿透快捷键</div>
                  <div class="sec-row-desc">按住该键时，鼠标点击与滚轮会直接落到灵动岛下方的窗口</div>
                </div>
                <select id="sel-passthrough-key" class="np-input" style="width:96px;padding:4px 8px;font-size:12px">
                  ${passthroughKeyOptions
                    .map(
                      (k) =>
                        `<option value="${k}"${passthroughKey.toUpperCase() === k.toUpperCase() ? " selected" : ""}>${k}</option>`
                    )
                    .join("")}
                </select>
              </div>`
            : ""
        }
        <div class="sec-row">
          <div>
            <div class="sec-row-title">同屏游戏全屏自动隐藏</div>
            <div class="sec-row-desc">同屏运行全屏游戏时自动隐藏灵动岛与悬浮汉堡，避免遮挡画面或误触</div>
          </div>
          ${switchHtml("set-game-guard", gameGuardOn, gameGuardOn ? "已开启" : "已关闭")}
        </div>
      </div>

      <div class="sec-label">自动避让</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">自动避让</div>
            <div class="sec-row-desc">以下应用或全屏窗口遮挡时，灵动岛自动收成主题色细线，悬浮汉堡自动隐藏</div>
          </div>
          ${switchHtml("set-auto-avoid", avoidOn, avoidOn ? "已开启" : "已关闭")}
        </div>
        ${avoidSubrowsHtml}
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

    settingsMain.querySelector("#set-minimal")?.addEventListener("click", () => {
      updateGeneralPatch({ minimal_capsule: !minimalOn });
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-hover-open-mod")?.addEventListener("click", () => {
      updateGeneralPatch({ hover_open_module: !hoverOpenModule });
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-hover-page-nav")?.addEventListener("click", () => {
      updateGeneralPatch({ hover_page_nav: !hoverPageNav });
      renderSettingsMain();
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-expand-mode]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const isClick = btn.dataset.expandMode === "click";
        updateGeneralPatch({ click_to_expand: isClick });
        renderSettingsMain();
      });
    });
    settingsMain.querySelector("#set-minimal-wide")?.addEventListener("click", () => {
      updateGeneralPatch({ minimal_hover_wide: !g.minimal_hover_wide });
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-follow-mouse")?.addEventListener("click", () => {
      updateGeneralPatch({ follow_mouse_display: !g.follow_mouse_display });
      renderSettingsMain();
    });
    settingsMain.querySelector<HTMLSelectElement>("#sel-clock-tz")?.addEventListener("change", (e) => {
      const tz = (e.target as HTMLSelectElement).value;
      updateGeneralPatch({ clock_timezone: tz });
      showToast(tz ? `已切换时钟时区：${tz}` : "已恢复系统本地时间");
    });
    settingsMain.querySelector("#set-edge-glow")?.addEventListener("click", () => {
      updateGeneralPatch({ edge_glow_enabled: g.edge_glow_enabled === false });
      renderSettingsMain();
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-notif-dur]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const secs = Number(btn.dataset.notifDur);
        if (!Number.isFinite(secs)) return;
        updateGeneralPatch({ notification_duration_secs: secs });
        renderSettingsMain();
      });
    });
    settingsMain.querySelector("#set-cap-mascot")?.addEventListener("click", () => {
      updateGeneralPatch({ show_mascot_in_capsule: !mascotOn });
      renderSettingsMain();
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-mascot-pos]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const pos = btn.dataset.mascotPos as MascotCapsulePosition;
        if (!pos) return;
        updateGeneralPatch({ mascot_capsule_position: pos });
        renderSettingsMain();
      });
    });
    settingsMain.querySelector("#set-oled-shift")?.addEventListener("click", () => {
      updateGeneralPatch({ oled_pixel_shift: !g.oled_pixel_shift });
      renderSettingsMain();
    });
    const commitInputStatus = (patch: Record<string, boolean>) => {
      if (!snapshot) return;
      const curMod = snapshot.config.modules["input-status"] ?? { enabled: inputStatusEnabled, settings: {} };
      Object.assign(curMod.settings, patch);
      snapshot.config.modules["input-status"] = curMod;
      void invoke("input_status_action", { patch });
      renderSettingsMain();
    };
    settingsMain.querySelector("#isl-inp-enabled")?.addEventListener("click", () => {
      if (!snapshot) return;
      const nextEnabled = !inputStatusEnabled;
      if (inputStatusMod) inputStatusMod.enabled = nextEnabled;
      void invoke("set_module_enabled", { moduleId: "input-status", enabled: nextEnabled });
      renderSettingsMain();
    });
    settingsMain.querySelector("#isl-inp-show-lang")?.addEventListener("click", () => commitInputStatus({ show_lang_indicator: !inpShowLang }));
    settingsMain.querySelector("#isl-inp-show-caps")?.addEventListener("click", () => commitInputStatus({ show_caps_indicator: !inpShowCaps }));
    settingsMain.querySelector("#isl-inp-show-num")?.addEventListener("click", () => commitInputStatus({ show_num_indicator: !inpShowNum }));
    settingsMain.querySelector("#isl-inp-show-scroll")?.addEventListener("click", () => commitInputStatus({ show_scroll_indicator: !inpShowScroll }));
    settingsMain.querySelector("#isl-inp-caps-hud")?.addEventListener("click", () => commitInputStatus({ caps_lock_hud: !inpCapsHud }));
    settingsMain.querySelector("#isl-inp-lang-hud")?.addEventListener("click", () => commitInputStatus({ input_language_hud: !inpLangHud }));

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-island-layout]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const nextLayout = btn.dataset.islandLayout as IslandLayoutMode;
        if (!nextLayout) return;
        snapshot!.config.general.island_layout = nextLayout;
        void invoke("set_island_layout", { layout: nextLayout });
        renderSettingsMain();
      });
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-panel-style]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const nextStyle = btn.dataset.panelStyle as IslandPanelStyle;
        if (!nextStyle) return;
        updateGeneralPatch({ island_panel_style: nextStyle });
        renderSettingsMain();
      });
    });
    settingsMain.querySelector("#set-show-shortcuts")?.addEventListener("click", () => {
      updateGeneralPatch({ show_page_shortcuts: !showShortcuts });
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-hide-arrows")?.addEventListener("click", () => {
      updateGeneralPatch({ hide_page_arrows: !hideArrows });
      renderSettingsMain();
    });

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
    settingsMain.querySelector("#set-passthrough-enabled")?.addEventListener("click", () => {
      updateGeneralPatch({ mouse_passthrough_enabled: !passthroughOn });
      renderSettingsMain();
    });
    settingsMain.querySelector<HTMLSelectElement>("#sel-passthrough-key")?.addEventListener("change", (e) => {
      const val = (e.target as HTMLSelectElement).value;
      updateGeneralPatch({ mouse_passthrough_key: val });
      renderSettingsMain();
    });
    settingsMain.querySelector("#set-game-guard")?.addEventListener("click", () => {
      updateGeneralPatch({ fullscreen_game_guard: !gameGuardOn });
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
    return;
  }

  if (activeSection === "modules") {
    const hiddenSet = new Set(g.capsule_hidden_modules ?? []);
    const orderedIds = getOrderedFeatureIds();

    const capsuleToggleRows = orderedIds
      .filter((id) => modMap.get(id)?.enabled)
      .map((id) => {
        const mod = modMap.get(id)!;
        const shown = !hiddenSet.has(id);
        return `
          <div class="sec-row">
            <div>
              <div class="sec-row-title">${escapeHtml(mod.manifest.name)}</div>
              <div class="sec-row-desc">在边缘灵动岛收起态胶囊中显示状态摘要</div>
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
              ${switchHtml("", mod.enabled, mod.enabled ? "已开启" : "已关闭", `data-mod-toggle="${escapeHtml(id)}"`)}
            </div>
          </div>
        `;
      })
      .join("");

    settingsMain.innerHTML = `
      <h2 class="sec-page-title">模块与常驻</h2>

      <div class="sec-label">边缘胶囊常驻芯片</div>
      <div class="sec-card">
        ${capsuleToggleRows || `<div class="sec-row"><div class="sec-row-desc">当前暂无已开启的功能模块</div></div>`}
      </div>

      <div class="sec-label">功能模块排序与开关（拖动左侧把手排序 · 灵动岛页面与胶囊芯片同步按此顺序显示）</div>
      <div class="sec-card" id="page-sort-list">${pageOrderRows}</div>
    `;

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
    if (!mod.enabled) {
      settingsMain.innerHTML = `
        <div style="display:flex;align-items:center;justify-content:space-between">
          <h2 class="sec-page-title">系统性能</h2>
          <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
        </div>
        ${renderFeatureHeaderCard(mod, "cpu")}
        ${renderModuleDisabledHint(mod.manifest.name)}
      `;
      bindFeatureHeaderToggle("sysinfo");
      return;
    }

    const sysData = (snapshot.module_data["sysinfo"] ?? mod.last_data) as SysinfoPayload | undefined;
    const intervalMs = Number(snapshot.config.modules["sysinfo"]?.settings?.interval_ms ?? 2000);
    const hiddenCaps = new Set(g.capsule_hidden_modules ?? []);
    const showInIsland = !hiddenCaps.has("sysinfo");
    const perfStyle: PerfBarStyle = g.perf_bar_style ?? "gauges";
    const customMetrics = (g.perf_custom_metrics ?? DEFAULT_PERF_CUSTOM_METRICS) as PerfMetricId[];
    const metricOrder = normalizePerfMetricOrder(g.perf_metric_order);
    const isDefaultOrder = metricOrder.every((id, idx) => id === DEFAULT_PERF_METRIC_ORDER[idx]);
    const customSet = new Set<string>(customMetrics);
    const metricMetaMap = new Map(PERF_METRICS.map((m) => [m.id, m]));

    const styleCardsHtml = PERF_BAR_STYLES.map((st) => {
      const selected = perfStyle === st.id;
      const previewHtml = renderPerfBarHtml(st.id, sysData, {
        customMetrics,
        metricOrder,
        isSide: false,
        preview: true,
      });
      const customPanelHtml =
        selected && st.id === "custom"
          ? `<div class="perf-style-custom-panel">
              <div id="perf-custom-chip-grid">${renderChipGridHtml(
                metricOrder.map((id) => {
                  const m = metricMetaMap.get(id)!;
                  return {
                    id: m.id,
                    label: m.label,
                    color: m.color,
                    selected: customSet.has(m.id),
                  };
                })
              )}</div>
              <div class="np-chip-footer">
                <span class="np-chip-hint">${
                  customMetrics.length === 0
                    ? "勾选指标后显示在岛上。"
                    : "拖动调整顺序，预览显示已勾选的指标。"
                }</span>
                <button id="btn-perf-reset-order" class="np-btn mini" type="button" ${isDefaultOrder ? "disabled" : ""}>恢复默认顺序</button>
              </div>
              <div class="perf-ring-row">
                <span class="np-chip-hint" style="margin-right:2px">圆环显示：</span>
                ${(["cpu", "gpu", "ram", "vram"] as PerfMetricId[])
                  .map((rid) => {
                    const rm = metricMetaMap.get(rid)!;
                    const active = (g.perf_ring_metrics ?? []).includes(rid);
                    return `<button type="button" class="perf-ring-toggle${active ? " is-active" : ""}" data-perf-ring-id="${rid}">${active ? "◉" : "○"} ${escapeHtml(rm.label)}</button>`;
                  })
                  .join("")}
              </div>
            </div>`
          : "";
      return `<button class="perf-style-card${selected ? " is-selected" : ""}" type="button" data-perf-style="${st.id}">
          <div class="perf-style-meta">
            <span class="perf-style-name">${escapeHtml(st.label)}</span>
            <span class="perf-style-sum">${escapeHtml(st.summary)}</span>
          </div>
          <div class="perf-style-preview-slot">
            <div class="perf-style-preview-pill">${previewHtml}</div>
          </div>
        </button>${customPanelHtml}`;
    }).join("");

    const selectedStyleMeta = PERF_BAR_STYLES.find((s) => s.id === perfStyle);
    const styleHintHtml =
      selectedStyleMeta && selectedStyleMeta.hint
        ? `<div class="perf-style-hint">${escapeHtml(selectedStyleMeta.hint)}</div>`
        : "";

    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">系统性能</h2>
        <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
      </div>
      ${renderFeatureHeaderCard(mod, "cpu")}
      <div class="sec-label">采样设置</div>
      <div class="sec-card">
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
      </div>

      <div class="sec-label">常驻显示</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">显示在岛上</div>
            <div class="sec-row-desc">点击指标可展开系统性能</div>
          </div>
          ${switchHtml("set-perf-show-island", showInIsland, showInIsland ? "已开启" : "已关闭")}
        </div>
        ${
          showInIsland
            ? `<div class="perf-style-list">
                ${styleCardsHtml}
                ${styleHintHtml}
              </div>`
            : ""
        }
      </div>
    `;

    // Scale down wide style preview pills so they always fit inside the right preview slot
    settingsMain.querySelectorAll<HTMLElement>(".perf-style-preview-slot").forEach((slot) => {
      const pill = slot.querySelector<HTMLElement>(".perf-style-preview-pill");
      if (!pill) return;
      const avail = slot.clientWidth;
      const w = pill.scrollWidth;
      if (avail > 20 && w > avail) {
        pill.style.transform = `scale(${(avail / w).toFixed(3)})`;
      } else {
        pill.style.transform = "";
      }
    });

    bindFeatureHeaderToggle("sysinfo");
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-sys-ms]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const ms = Number(btn.dataset.sysMs);
        void invoke("set_module_settings", { moduleId: "sysinfo", settings: { interval_ms: ms } });
        showToast(`采样间隔已设为 ${ms / 1000} 秒`);
      });
    });
    settingsMain.querySelector("#set-perf-show-island")?.addEventListener("click", () => {
      const nextHidden = new Set(g.capsule_hidden_modules ?? []);
      if (nextHidden.has("sysinfo")) nextHidden.delete("sysinfo");
      else nextHidden.add("sysinfo");
      updateGeneralPatch({ capsule_hidden_modules: Array.from(nextHidden) });
      renderSettingsMain();
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-perf-style]").forEach((btn) => {
      btn.addEventListener("click", () => {
        if (!showInIsland) return;
        const nextStyle = btn.dataset.perfStyle as PerfBarStyle;
        if (!nextStyle || nextStyle === perfStyle) return;
        updateGeneralPatch({ perf_bar_style: nextStyle });
        renderSettingsMain();
      });
    });

    const perfGridHost = settingsMain.querySelector<HTMLElement>(
      "#perf-custom-chip-grid .np-chip-grid"
    );
    if (perfGridHost) {
      bindDraggableChipGrid(perfGridHost, {
        disabled: !showInIsland,
        getOrder: () => metricOrder,
        onToggle: (id) => {
          const next = new Set(customMetrics);
          if (next.has(id as PerfMetricId)) next.delete(id as PerfMetricId);
          else next.add(id as PerfMetricId);
          const orderedNext = metricOrder.filter((m) => next.has(m));
          updateGeneralPatch({ perf_custom_metrics: orderedNext });
          renderSettingsMain();
        },
        onReorder: (nextOrder) => {
          const orderedNext = nextOrder.filter((m) => customSet.has(m)) as PerfMetricId[];
          updateGeneralPatch({
            perf_metric_order: nextOrder as PerfMetricId[],
            perf_custom_metrics: orderedNext,
          });
          renderSettingsMain();
        },
      });
    }
    settingsMain.querySelector("#btn-perf-reset-order")?.addEventListener("click", () => {
      const orderedNext = DEFAULT_PERF_METRIC_ORDER.filter((m) => customSet.has(m));
      updateGeneralPatch({
        perf_metric_order: DEFAULT_PERF_METRIC_ORDER,
        perf_custom_metrics: orderedNext,
      });
      renderSettingsMain();
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-perf-ring-id]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const rid = btn.dataset.perfRingId as PerfMetricId;
        if (!rid) return;
        const cur = new Set(g.perf_ring_metrics ?? []);
        if (cur.has(rid)) cur.delete(rid);
        else cur.add(rid);
        updateGeneralPatch({ perf_ring_metrics: Array.from(cur) });
        renderSettingsMain();
      });
    });
    return;
  }

  if (activeSection === "wireless-battery") {
    const mod = modMap.get("wireless-battery")!;
    if (!mod.enabled) {
      settingsMain.innerHTML = `
        <h2 class="sec-page-title">无线设备</h2>
        ${renderFeatureHeaderCard(mod, "battery")}
        ${renderModuleDisabledHint(mod.manifest.name)}
      `;
      bindFeatureHeaderToggle("wireless-battery");
      return;
    }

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
    const fallbackColor = paletteFallbackColor(
      resolveEffectivePalette(snapshot.config.pet.palette, equippedGamePalette)
    );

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
        ${
          bw.location !== "island" && bw.style === "ring"
            ? `<div class="sec-row">
                <div>
                  <div class="sec-row-title">任务栏环形样式显示百分比</div>
                  <div class="sec-row-desc">关闭后任务栏仅保留紧凑环形图标（悬停仍可查看完整电量与续航）</div>
                </div>
                ${switchHtml("set-bat-tb-pct", bw.taskbar_show_percent, bw.taskbar_show_percent ? "显示数字" : "仅图标")}
              </div>`
            : ""
        }
      </div>

      <div class="sec-label">低电提醒阈值</div>
      <div class="sec-card">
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

  if (activeSection === "weather") {
    const mod = modMap.get("weather")!;
    if (!mod.enabled) {
      settingsMain.innerHTML = `
        <div style="display:flex;align-items:center;justify-content:space-between">
          <h2 class="sec-page-title">天气</h2>
          <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
        </div>
        ${renderFeatureHeaderCard(mod, "sun")}
        ${renderModuleDisabledHint(mod.manifest.name)}
      `;
      bindFeatureHeaderToggle("weather");
      return;
    }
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
      <div class="sec-card">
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
    if (!mod.enabled) {
      settingsMain.innerHTML = `
        <div style="display:flex;align-items:center;justify-content:space-between">
          <h2 class="sec-page-title">番茄专注</h2>
          <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
        </div>
        ${renderFeatureHeaderCard(mod, "timer")}
        ${renderModuleDisabledHint(mod.manifest.name)}
      `;
      bindFeatureHeaderToggle("pomodoro-focus");
      return;
    }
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
      <div class="sec-card">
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
    if (!mod.enabled) {
      settingsMain.innerHTML = `
        <div style="display:flex;align-items:center;justify-content:space-between">
          <h2 class="sec-page-title">健康提醒</h2>
          <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
        </div>
        ${renderFeatureHeaderCard(mod, "droplet")}
        ${renderModuleDisabledHint(mod.manifest.name)}
      `;
      bindFeatureHeaderToggle("health-reminder");
      return;
    }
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
    let remindSound = data?.remind_sound_enabled ?? Boolean(s.remind_sound_enabled);
    const lStartMin = data?.lunch_start_min ?? Number(s.lunch_start_min ?? 12 * 60);
    const lEndMin = data?.lunch_end_min ?? Number(s.lunch_end_min ?? 14 * 60);
    const fmtHhmm = (m: number) =>
      `${String(Math.floor(m / 60) % 24).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
    const parseHhmm = (val: string, fallback: number) => {
      const parts = val.split(":");
      if (parts.length !== 2) return fallback;
      const hRaw = parts[0].trim();
      const mRaw = parts[1].trim();
      if (!hRaw || !mRaw) return fallback;
      const h = Number(hRaw);
      const mm = Number(mRaw);
      return Number.isFinite(h) && Number.isFinite(mm)
        ? Math.max(0, Math.min(1439, Math.round(h) * 60 + Math.round(mm)))
        : fallback;
    };
    const anyReminder = wRem || sRem;

    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">健康提醒</h2>
        <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
      </div>
      ${renderFeatureHeaderCard(mod, "droplet")}

      <div class="sec-label">喝水与久坐提醒</div>
      <div class="sec-card">
        <div class="sec-row">
          <div><div class="sec-row-title">喝水提醒</div><div class="sec-row-desc">点击气泡或喝水后记录一次并重新计时；达标后停止提醒</div></div>
          ${switchHtml("tog-water-rem", wRem, wRem ? "开启" : "关闭")}
        </div>
        ${
          wRem
            ? `<div class="form-grid-2" style="grid-template-columns:repeat(3,minmax(0,1fr))">
                <label class="num-field"><span>提醒间隔 (分钟)</span><input id="inp-water-min" class="num-input" type="number" min="1" max="180" value="${wMin}" /></label>
                <label class="num-field"><span>每次记录 (ml)</span><input id="inp-water-serv" class="num-input" type="number" min="50" max="1000" step="25" value="${wServ}" /></label>
                <label class="num-field"><span>每日目标 (ml)</span><input id="inp-water-goal" class="num-input" type="number" min="500" max="6000" step="50" value="${wGoal}" /></label>
              </div>`
            : ""
        }

        <div class="sec-row">
          <div><div class="sec-row-title">久坐提醒</div><div class="sec-row-desc">点击气泡或「起身活动」后记录一次并重新计时</div></div>
          ${switchHtml("tog-sit-rem", sRem, sRem ? "开启" : "关闭")}
        </div>
        ${
          sRem
            ? `<div class="form-grid-2">
                <label class="num-field"><span>久坐时长 (分钟)</span><input id="inp-sit-min" class="num-input" type="number" min="1" max="180" value="${sMin}" /></label>
              </div>`
            : ""
        }
      </div>

      ${
        anyReminder
          ? `<div class="sec-label">提醒时段与午休</div>
             <div class="sec-card">
               <div class="form-grid-2">
                 <label class="num-field"><span>开始时段 (0-23 时)</span><input id="inp-rem-start" class="num-input" type="number" min="0" max="23" value="${rStart}" /></label>
                 <label class="num-field"><span>结束时段 (0-24 时)</span><input id="inp-rem-end" class="num-input" type="number" min="0" max="24" value="${rEnd}" /></label>
               </div>
               <div class="sec-row">
                 <div><div class="sec-row-title">午休不提醒</div><div class="sec-row-desc">午休时间内喝水和久坐都不弹提醒</div></div>
                 ${switchHtml("tog-lunch-rest", lunchRest, lunchRest ? "开启" : "关闭")}
               </div>
               ${
                 lunchRest
                   ? `<div class="form-grid-2">
                       <label class="num-field"><span>午休开始</span><input id="inp-lunch-start" class="num-input" type="time" value="${fmtHhmm(lStartMin)}" /></label>
                       <label class="num-field"><span>午休结束</span><input id="inp-lunch-end" class="num-input" type="time" value="${fmtHhmm(lEndMin)}" /></label>
                     </div>`
                   : ""
               }
               <div class="sec-row">
                 <div><div class="sec-row-title">提醒提示音</div><div class="sec-row-desc">喝水或久坐到期时播放一段轻柔双音提示（灵动岛与桌宠共存时仅播放一次）</div></div>
                 ${switchHtml("tog-health-sound", remindSound, remindSound ? "开启" : "关闭")}
               </div>
               <div class="sec-row">
                 <div class="sec-row-desc">提醒时段和午休对喝水、久坐都生效；专注计时进行中不打扰，结束后再提醒。今日饮水 ${data?.water_ml_today ?? 0} / ${wGoal} ml · 今日起身 ${data?.stand_up_count_today ?? 0} 次</div>
                 <button id="btn-save-health" class="np-btn is-primary">保存并应用</button>
               </div>
             </div>`
          : ""
      }
    `;
    bindFeatureHeaderToggle("health-reminder");

    const numVal = (sel: string, fallback: number) => {
      const el = settingsMain.querySelector<HTMLInputElement>(sel);
      if (!el) return fallback;
      const raw = el.value.trim();
      if (!raw) return fallback;
      const v = Number(raw);
      return Number.isFinite(v) ? Math.max(0, Math.round(v)) : fallback;
    };

    const saveAllHealth = (rerenderAfter = false) => {
      const waterMins = numVal("#inp-water-min", wMin);
      const sedentaryMins = numVal("#inp-sit-min", sMin);
      const waterServingMl = numVal("#inp-water-serv", wServ);
      const waterGoalMl = numVal("#inp-water-goal", wGoal);
      const remindStartHour = numVal("#inp-rem-start", rStart);
      const remindEndHour = numVal("#inp-rem-end", rEnd);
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
        remindSoundEnabled: remindSound,
      })
        .then(() => {
          showToast("健康提醒参数已保存");
          if (rerenderAfter) renderSettingsMain();
        })
        .catch((err) => {
          showToast(`保存失败: ${String(err)}`);
        });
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
    settingsMain.querySelector("#tog-health-sound")?.addEventListener("click", () => {
      remindSound = !remindSound;
      saveAllHealth(true);
    });
    [
      "#inp-water-min",
      "#inp-water-serv",
      "#inp-water-goal",
      "#inp-sit-min",
      "#inp-rem-start",
      "#inp-rem-end",
      "#inp-lunch-start",
      "#inp-lunch-end",
    ].forEach((sel) => {
      settingsMain.querySelector(sel)?.addEventListener("change", () => saveAllHealth(false));
    });
    settingsMain.querySelector("#btn-save-health")?.addEventListener("click", () => saveAllHealth(false));
    return;
  }

  if (activeSection === "clipboard-shelf") {
    const mod = modMap.get("clipboard-shelf")!;
    if (!mod.enabled) {
      settingsMain.innerHTML = `
        <div style="display:flex;align-items:center;justify-content:space-between">
          <h2 class="sec-page-title">剪贴板与暂存架</h2>
          <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
        </div>
        ${renderFeatureHeaderCard(mod, "clipboard")}
        ${renderModuleDisabledHint(mod.manifest.name)}
      `;
      bindFeatureHeaderToggle("clipboard-shelf");
      return;
    }
    const data = (snapshot.module_data["clipboard-shelf"] ?? mod.last_data) as ClipboardShelfPayload | null;
    const clipLayout: ClipboardShelfLayout =
      snapshot.config.general.clipboard_shelf_layout ?? "vertical";
    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">剪贴板与暂存架</h2>
        <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
      </div>
      ${renderFeatureHeaderCard(mod, "clipboard")}
      <div class="sec-label">面板排版</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">暂存架与剪贴板排列方式</div>
            <div class="sec-row-desc">在灵动岛单页内同屏展示文件暂存架与剪贴板历史，可切换上下或左右分栏</div>
          </div>
          <div class="theme-seg">
            <button class="theme-seg-btn${clipLayout === "vertical" ? " is-active" : ""}" data-clip-layout="vertical">上下（暂存架在上）</button>
            <button class="theme-seg-btn${clipLayout === "horizontal" ? " is-active" : ""}" data-clip-layout="horizontal">左右（左暂存右剪贴）</button>
          </div>
        </div>
      </div>
      <div class="sec-label">数据管理</div>
      <div class="sec-card">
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
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-clip-layout]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const next = btn.dataset.clipLayout as ClipboardShelfLayout;
        if (!next || next === clipLayout) return;
        updateGeneralPatch({ clipboard_shelf_layout: next });
        showToast(next === "vertical" ? "已切换为上下排版" : "已切换为左右排版");
        renderSettingsMain();
      });
    });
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

  if (activeSection === "ai-quota") {
    const mod = modMap.get("ai-quota")!;
    const payload = (snapshot.module_data["ai-quota"] ?? mod.last_data) as AiQuotaPayload | null;
    const accounts: AiQuotaAccountDto[] = payload?.accounts ?? [];
    const selectedId = payload?.selected_id ?? "";

    const providerGroups = [
      { label: "本机 / CLI 零配置", ids: ["codex", "claude", "kimi", "kiro", "antigravity"] },
      { label: "官方 API Key / 订阅计划", ids: ["deepseek", "opencode_go", "minimax", "glm"] },
      { label: "中转站 / 兼容接口", ids: ["relay_auto", "new_api", "one_api", "sub2api", "relay_general", "relay_custom"] },
      { label: "浏览器 OAuth / Cookie", ids: ["workbuddy", "grok_bot", "gemini", "doubao"] },
    ];

    const renderAddForm = (): string => {
      if (!aiAddOpen) return "";
      const p = aiSelectedProvider;
      const meta = getAiProviderMeta(p);
      const isLocal = ["codex", "claude", "kimi", "kiro", "antigravity"].includes(p);
      const isRegionPlan = p === "minimax" || p === "glm";
      const isApi = p === "deepseek" || p === "opencode_go" || isRegionPlan;
      const isRelay = ["relay_auto", "new_api", "one_api", "sub2api", "relay_general", "relay_custom"].includes(p);
      const isOauth = p === "workbuddy" || p === "grok_bot";

      let fieldsHtml = "";
      if (isLocal) {
        fieldsHtml = `
          <div class="sec-row-desc">${escapeHtml(meta.hint)}</div>
          <div class="ai-form-row">
            <span class="ai-form-label">路径覆盖（可选，留空自动识别本机默认位置）</span>
            <input id="ai-add-source" class="np-input" placeholder="留空自动识别" />
          </div>
          ${
            p === "claude"
              ? `<div style="display:flex;gap:8px;align-items:center">
                  <button type="button" id="btn-ai-claude-hook" class="np-btn mini">安装 Claude Code 状态栏采集脚本</button>
                  <span class="sec-hint">不联网，仅写入 ~/.claude/settings.json 的 statusLine</span>
                </div>`
              : ""
          }
        `;
      } else if (isApi) {
        fieldsHtml = `
          ${
            isRegionPlan
              ? `<div class="ai-form-row">
                  <span class="ai-form-label">区域站点</span>
                  <select id="ai-add-region" class="np-input">
                    <option value="cn">国内版 (CN)</option>
                    <option value="global">国际版 (Global)</option>
                  </select>
                </div>`
              : ""
          }
          <div class="ai-form-row">
            <span class="ai-form-label">API Key（使用 Windows DPAPI 加密存放在本地）</span>
            <input id="ai-add-key" type="password" class="np-input" placeholder="sk-..." />
          </div>
        `;
      } else if (isRelay) {
        fieldsHtml = `
          <div class="ai-form-row">
            <span class="ai-form-label">中转站 Base URL</span>
            <input id="ai-add-baseurl" class="np-input" placeholder="https://api.example.com" />
          </div>
          <div class="ai-form-row">
            <span class="ai-form-label">${p === "new_api" ? "API Key（或留空改用下方 Access Token + User ID）" : "API Key"}</span>
            <input id="ai-add-key" type="password" class="np-input" placeholder="sk-..." />
          </div>
          ${
            p === "new_api"
              ? `<div class="form-grid-2" style="padding:2px 0">
                  <div class="ai-form-row">
                    <span class="ai-form-label">Access Token（可选）</span>
                    <input id="ai-add-acctok" type="password" class="np-input" placeholder="用户 Token" />
                  </div>
                  <div class="ai-form-row">
                    <span class="ai-form-label">User ID（New-Api-User）</span>
                    <input id="ai-add-uid" class="np-input" placeholder="例如 1" />
                  </div>
                </div>`
              : ""
          }
          ${
            p === "relay_custom"
              ? `<div class="form-grid-2" style="padding:2px 0">
                  <div class="ai-form-row">
                    <span class="ai-form-label">完整请求 URL（支持 {{baseUrl}} {{apiKey}}）</span>
                    <input id="ai-add-url" class="np-input" placeholder="{{baseUrl}}/v1/quota" />
                  </div>
                  <div class="ai-form-row">
                    <span class="ai-form-label">请求方式 / 单位</span>
                    <div style="display:flex;gap:6px">
                      <select id="ai-add-method" class="np-input" style="width:90px"><option value="GET">GET</option><option value="POST">POST</option></select>
                      <input id="ai-add-unit" class="np-input" value="USD" placeholder="USD / CNY" />
                    </div>
                  </div>
                  <div class="ai-form-row">
                    <span class="ai-form-label">剩余额度 JSON 点路径</span>
                    <input id="ai-add-rempath" class="np-input" placeholder="data.remaining" />
                  </div>
                  <div class="ai-form-row">
                    <span class="ai-form-label">总额度 JSON 点路径（可选）</span>
                    <input id="ai-add-totpath" class="np-input" placeholder="data.total" />
                  </div>
                </div>`
              : ""
          }
        `;
      } else if (isOauth) {
        fieldsHtml = `
          <div class="sec-row-desc">${escapeHtml(meta.hint)}</div>
          <div style="display:flex;gap:8px;flex-wrap:wrap">
            <button type="button" id="btn-ai-oauth-start" class="np-btn is-primary" ${aiOauthBusy ? "disabled" : ""}>
              ${aiOauthBusy ? "等待浏览器完成授权…" : "打开浏览器 OAuth 登录"}
            </button>
            <button type="button" id="btn-ai-local-import" class="np-btn" ${aiBusy ? "disabled" : ""}>尝试导入本机客户端凭证</button>
          </div>
        `;
      } else if (p === "gemini") {
        fieldsHtml = `
          <div class="ai-form-row">
            <span class="ai-form-label">Google 邮箱</span>
            <input id="ai-add-email" class="np-input" placeholder="you@gmail.com" />
          </div>
          <div class="ai-form-row">
            <span class="ai-form-label">Cookie（从 gemini.google.com/usage 请求头复制，含 SID / __Secure-1PSID）</span>
            <textarea id="ai-add-cookie" class="ai-textarea" placeholder="SID=...; __Secure-1PSID=..."></textarea>
          </div>
        `;
      } else if (p === "doubao") {
        fieldsHtml = `
          <div style="display:flex;gap:8px;align-items:center">
            <button type="button" id="btn-ai-doubao-local" class="np-btn is-primary" ${aiBusy ? "disabled" : ""}>一键从本地豆包客户端导入</button>
            <span class="sec-hint">自动读取本地豆包客户端登录 Cookie（DPAPI 解密）</span>
          </div>
          <div class="ai-form-row">
            <span class="ai-form-label">或手动粘贴豆包 Cookie（含 sessionid=...）</span>
            <textarea id="ai-add-cookie" class="ai-textarea" placeholder="sessionid=..."></textarea>
          </div>
        `;
      }

      return `
        <div class="sec-card" style="padding:12px 14px;gap:10px;border-color:var(--np-accent-border)">
          <div class="row-between">
            <strong style="font-size:13px">添加 AI 额度账号</strong>
            <button type="button" id="btn-ai-add-cancel" class="np-btn mini">收起</button>
          </div>
          <div class="form-grid-2" style="padding:0">
            <div class="ai-form-row">
              <span class="ai-form-label">服务商 / 协议</span>
              <select id="ai-add-provider" class="np-input">
                ${providerGroups
                  .map(
                    (grp) => `<optgroup label="${grp.label}">${grp.ids
                      .map((id) => {
                        const label = id === "relay_auto" ? "中转站自动识别协议" : getAiProviderMeta(id).name;
                        return `<option value="${id}"${p === id ? " selected" : ""}>${label}</option>`;
                      })
                      .join("")}</optgroup>`
                  )
                  .join("")}
              </select>
            </div>
            <div class="ai-form-row">
              <span class="ai-form-label">自定义备注名（可选）</span>
              <input id="ai-add-alias" class="np-input" placeholder="默认使用服务商/站点名" />
            </div>
          </div>
          ${fieldsHtml}
          ${
            !isOauth
              ? `<div style="display:flex;justify-content:flex-end;gap:8px">
                  <button type="button" id="btn-ai-add-submit" class="np-btn is-primary" ${aiBusy ? "disabled" : ""}>${aiBusy ? "连接中…" : "确认添加并刷新"}</button>
                </div>`
              : ""
          }
        </div>
      `;
    };

    const discoveredHtml =
      aiDiscovered.length > 0
        ? `<div class="sec-label">本机已识别账号 (${aiDiscovered.length})</div>
           <div class="sec-card">
             ${aiDiscovered
               .map((d, idx) => {
                 const meta = getAiProviderMeta(d.provider);
                 return `
                   <div class="ai-disc-item">
                     <div style="display:flex;align-items:center;gap:8px;min-width:0">
                       <span style="color:${meta.brandColor};display:inline-flex">${aiProviderIcon(d.provider, "layers", 16)}</span>
                       <div style="min-width:0">
                         <div class="sec-row-title">${escapeHtml(meta.name)} · ${escapeHtml(d.alias)}</div>
                         <div class="sec-row-desc">${escapeHtml(d.detail)}</div>
                       </div>
                     </div>
                     <button type="button" class="np-btn mini${d.already_added ? "" : " is-primary"}" data-disc-add="${idx}" ${d.already_added ? "disabled" : ""}>${d.already_added ? "已添加" : "＋ 添加"}</button>
                   </div>
                 `;
               })
               .join("")}
           </div>`
        : "";

    const accountsHtml =
      accounts.length === 0
        ? `<div class="sec-card"><div class="sec-row"><div class="sec-row-desc">暂无监控账号，点击上方「＋ 添加账号」或「一键识别本机账号」开始使用</div></div></div>`
        : accounts
            .map((acc) => {
              const meta = getAiProviderMeta(acc.provider);
              const col = aiAccentColor(acc.provider, acc.accent);
              const expanded = aiExpandedIds.has(acc.id);
              const snap = acc.snapshot;
              const isRelay = ["new_api", "one_api", "sub2api", "relay_general", "relay_custom"].includes(acc.provider);
              let summaryBadge = "等待刷新";
              if (!acc.enabled) summaryBadge = "已暂停";
              else if (acc.refreshing) summaryBadge = "更新中…";
              else if (acc.status === "needs_auth") summaryBadge = "需要重新授权";
              else if (acc.error) summaryBadge = acc.error;
              else if (snap?.wallet?.balances?.length) summaryBadge = `${snap.wallet.balances[0].total.toFixed(2)} ${snap.wallet.balances[0].currency}`;
              else if (snap?.credits) summaryBadge = `${snap.credits.remaining.toFixed(0)} Credits`;
              else if (snap?.relay?.amounts?.length) {
                const a = snap.relay.amounts[0];
                summaryBadge = a.unlimited ? "无限配额" : `${(a.remaining ?? 0).toFixed(2)} ${a.unit}`;
              } else if (snap?.windows?.length) {
                summaryBadge = snap.windows
                  .slice(0, 2)
                  .map((w) => `${w.label} ${Math.round(w.remaining)}%`)
                  .join(" · ");
              }

              const detailBars = snap
                ? [
                    ...snap.windows.map((w) => {
                      const pct = Math.max(0, Math.min(100, w.remaining));
                      const valStr = w.amount ? `${Math.round(w.amount.remaining)} / ${Math.round(w.amount.limit)}` : `${Math.round(pct)}%`;
                      return `<div style="display:flex;flex-direction:column;gap:3px">
                        <div class="row-between" style="font-size:11px"><span>${escapeHtml(w.label)}</span><strong class="np-mono">${valStr}</strong></div>
                        <div class="ai-bar-track"><div class="ai-bar-fill" style="width:${pct}%;background:${col}"></div></div>
                      </div>`;
                    }),
                    ...snap.extra.map((w) => {
                      const pct = Math.max(0, Math.min(100, w.remaining));
                      return `<div style="display:flex;flex-direction:column;gap:3px">
                        <div class="row-between" style="font-size:11px"><span class="muted">${escapeHtml(w.label)}</span><strong class="np-mono">${Math.round(pct)}%</strong></div>
                        <div class="ai-bar-track"><div class="ai-bar-fill" style="width:${pct}%;background:${col}99"></div></div>
                      </div>`;
                    }),
                  ].join("")
                : "";

              const bodyHtml = expanded
                ? `<div class="ai-acc-body">
                    <div class="form-grid-2" style="padding:0">
                      <div class="ai-form-row">
                        <span class="ai-form-label">显示别名</span>
                        <div style="display:flex;gap:6px">
                          <input class="np-input" data-ai-alias-input="${escapeHtml(acc.id)}" value="${escapeHtml(acc.alias)}" />
                          <button type="button" class="np-btn mini" data-ai-alias-save="${escapeHtml(acc.id)}">保存</button>
                        </div>
                      </div>
                      <div style="display:flex;align-items:flex-end;gap:10px;justify-content:flex-end">
                        <label style="display:inline-flex;align-items:center;gap:5px;font-size:12px">
                          <span>监控</span>
                          ${switchHtml("", acc.enabled, acc.enabled ? "开启" : "暂停", `data-ai-enable="${escapeHtml(acc.id)}"`)}
                        </label>
                        <label style="display:inline-flex;align-items:center;gap:5px;font-size:12px">
                          <span>常驻胶囊</span>
                          ${switchHtml("", acc.pinned, acc.pinned ? "常驻" : "隐藏", `data-ai-pin="${escapeHtml(acc.id)}"`)}
                        </label>
                      </div>
                    </div>
                    ${detailBars}
                    <div class="row-between">
                      <span class="ai-form-label">配色</span>
                      <div class="ai-swatch-row">
                        ${AI_ACCENTS.map((sw) => {
                          const c = sw.color || meta.brandColor;
                          return `<button type="button" class="ai-swatch-dot${acc.accent === sw.id ? " is-active" : ""}" style="background:${c}" title="${sw.name}" data-ai-accent="${escapeHtml(acc.id)}" data-accent-val="${sw.id}"></button>`;
                        }).join("")}
                      </div>
                    </div>
                    ${
                      isRelay
                        ? `<div class="row-between">
                            <span class="ai-form-label">中转图标</span>
                            <div class="ai-swatch-row">
                              ${AI_RELAY_ICONS.map(
                                (ri) => `<button type="button" class="np-btn mini${acc.relay_icon === ri.id ? " is-primary" : ""}" title="${ri.name}" data-ai-ricon="${escapeHtml(acc.id)}" data-ricon-val="${ri.id}">${aiProviderIcon(acc.provider, ri.id, 12)}</button>`
                              ).join("")}
                            </div>
                          </div>`
                        : ""
                    }
                    <div class="row-between">
                      <div style="display:flex;gap:6px">
                        <button type="button" class="np-btn mini" data-ai-select="${escapeHtml(acc.id)}" ${selectedId === acc.id ? "disabled" : ""}>${selectedId === acc.id ? "当前选中" : "设为当前"}</button>
                        <button type="button" class="np-btn mini" data-ai-refresh-one="${escapeHtml(acc.id)}">刷新此账号</button>
                      </div>
                      <button type="button" class="np-btn mini" style="color:var(--np-warn)" data-ai-remove="${escapeHtml(acc.id)}">移除账号</button>
                    </div>
                  </div>`
                : "";

              return `
                <div class="ai-acc-card" data-ai-sort-id="${escapeHtml(acc.id)}">
                  <div class="ai-acc-head" data-ai-expand="${escapeHtml(acc.id)}">
                    <div style="display:flex;align-items:center;gap:8px;min-width:0">
                      <span class="drag-handle" title="拖动排序">${icon("grip", 13)}</span>
                      <span style="color:${col};display:inline-flex">${aiProviderIcon(acc.provider, acc.relay_icon, 16)}</span>
                      <div style="min-width:0">
                        <div class="sec-row-title">${escapeHtml(acc.alias)} <span class="np-mono muted" style="font-size:10px">${escapeHtml(meta.name)}</span></div>
                        <div class="sec-row-desc" style="white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:340px">${escapeHtml(summaryBadge)}</div>
                      </div>
                    </div>
                    <div style="display:flex;align-items:center;gap:6px;flex-shrink:0">
                      ${acc.pinned ? `<span class="np-tag is-live">常驻</span>` : ""}
                      <span class="np-btn mini">${expanded ? "收起" : "详情"}</span>
                    </div>
                  </div>
                  ${bodyHtml}
                </div>
              `;
            })
            .join("");

    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">AI 额度监控</h2>
        <span id="sec-toast" class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(settingsToast)}</span>
      </div>
      ${renderFeatureHeaderCard(mod, "spark")}
      <div class="ai-toolbar">
        <div style="display:flex;gap:8px;flex-wrap:wrap">
          <button type="button" id="btn-ai-toggle-add" class="np-btn is-primary">＋ 添加账号</button>
          <button type="button" id="btn-ai-discover" class="np-btn" ${aiBusy ? "disabled" : ""}>${aiBusy ? "识别中…" : "一键识别本机账号"}</button>
          <button type="button" id="btn-ai-claude-quick" class="np-btn">安装 Claude Code 状态栏</button>
        </div>
        <div style="display:flex;gap:8px;align-items:center">
          <select id="sel-ai-decimals" class="np-input" style="width:110px;padding:4px 6px;font-size:11.5px" title="常驻区与详情余额的小数位数">
            ${[
              ["", "精度：自动"],
              ["0", "0 位小数"],
              ["1", "1 位小数"],
              ["2", "2 位小数"],
              ["3", "3 位小数"],
              ["4", "4 位小数"],
            ]
              .map(([v, lbl]) => {
                const cur = payload?.balance_decimals == null ? "" : String(payload.balance_decimals);
                return `<option value="${v}"${cur === v ? " selected" : ""}>${lbl}</option>`;
              })
              .join("")}
          </select>
          <button type="button" id="btn-ai-refresh-all" class="np-btn">${icon("refresh", 12)} 刷新全部额度</button>
        </div>
      </div>
      ${renderAddForm()}
      ${discoveredHtml}
      <div class="sec-label">已接入账号 (${accounts.length})</div>
      <div style="display:flex;flex-direction:column;gap:8px">${accountsHtml}</div>
    `;

    bindFeatureHeaderToggle("ai-quota");

    settingsMain.querySelector("#btn-ai-toggle-add")?.addEventListener("click", () => {
      aiAddOpen = !aiAddOpen;
      renderSettingsMain();
    });
    settingsMain.querySelector("#btn-ai-add-cancel")?.addEventListener("click", () => {
      aiAddOpen = false;
      renderSettingsMain();
    });
    settingsMain.querySelector("#btn-ai-refresh-all")?.addEventListener("click", () => {
      void invoke("ai_quota_refresh", { accountId: null });
      showToast("正在刷新全部 AI 额度…");
    });
    settingsMain.querySelector("#btn-ai-discover")?.addEventListener("click", async () => {
      aiBusy = true;
      renderSettingsMain();
      try {
        aiDiscovered = await invoke<AiQuotaDiscoveredDto[]>("ai_quota_discover");
        showToast(aiDiscovered.length > 0 ? `已识别 ${aiDiscovered.length} 个本机账号` : "未检测到本机可用 AI 凭证");
      } catch (e) {
        showToast(`识别失败: ${String(e)}`);
      } finally {
        aiBusy = false;
        renderSettingsMain();
      }
    });
    settingsMain.querySelector("#btn-ai-claude-quick")?.addEventListener("click", async () => {
      try {
        const msg = await invoke<string>("ai_quota_install_claude_hook", { configDir: null });
        showToast(msg);
      } catch (e) {
        showToast(`安装失败: ${String(e)}`);
      }
    });
    settingsMain.querySelector<HTMLSelectElement>("#sel-ai-decimals")?.addEventListener("change", (e) => {
      const raw = (e.target as HTMLSelectElement).value;
      const decimals = raw === "" ? null : Number(raw);
      void invoke("ai_quota_set_balance_decimals", { decimals })
        .then(() => showToast(decimals === null ? "已恢复自动精度" : `余额精度已设为 ${decimals} 位小数`))
        .catch((err) => showToast(`保存失败: ${String(err)}`));
    });
    settingsMain.querySelector("#btn-ai-claude-hook")?.addEventListener("click", async () => {
      try {
        const msg = await invoke<string>("ai_quota_install_claude_hook", { configDir: null });
        showToast(msg);
      } catch (e) {
        showToast(`安装失败: ${String(e)}`);
      }
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-disc-add]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const idx = Number(btn.dataset.discAdd);
        const item = aiDiscovered[idx];
        if (!item) return;
        aiBusy = true;
        renderSettingsMain();
        try {
          await invoke("ai_quota_add_account", {
            input: {
              provider: item.provider,
              alias: item.alias,
              source: item.source,
              slot: item.slot,
            },
          });
          item.already_added = true;
          showToast(`已添加 ${item.alias}`);
        } catch (e) {
          showToast(`添加失败: ${String(e)}`);
        } finally {
          aiBusy = false;
          renderSettingsMain();
        }
      });
    });

    settingsMain.querySelector<HTMLSelectElement>("#ai-add-provider")?.addEventListener("change", (e) => {
      aiSelectedProvider = (e.target as HTMLSelectElement).value;
      renderSettingsMain();
    });

    settingsMain.querySelector("#btn-ai-oauth-start")?.addEventListener("click", async () => {
      const alias = settingsMain.querySelector<HTMLInputElement>("#ai-add-alias")?.value.trim();
      aiOauthBusy = true;
      renderSettingsMain();
      try {
        await invoke("ai_quota_start_oauth", {
          provider: aiSelectedProvider,
          alias: alias || null,
        });
        aiAddOpen = false;
        showToast("OAuth 登录成功，正在拉取额度");
      } catch (e) {
        showToast(`OAuth 失败: ${String(e)}`);
      } finally {
        aiOauthBusy = false;
        renderSettingsMain();
      }
    });

    settingsMain.querySelector("#btn-ai-local-import")?.addEventListener("click", async () => {
      const alias = settingsMain.querySelector<HTMLInputElement>("#ai-add-alias")?.value.trim();
      aiBusy = true;
      renderSettingsMain();
      try {
        await invoke("ai_quota_add_account", {
          input: { provider: aiSelectedProvider, alias: alias || undefined },
        });
        aiAddOpen = false;
        showToast("已从本机客户端导入");
      } catch (e) {
        showToast(`导入失败: ${String(e)}`);
      } finally {
        aiBusy = false;
        renderSettingsMain();
      }
    });

    settingsMain.querySelector("#btn-ai-doubao-local")?.addEventListener("click", async () => {
      const alias = settingsMain.querySelector<HTMLInputElement>("#ai-add-alias")?.value.trim();
      aiBusy = true;
      renderSettingsMain();
      try {
        await invoke("ai_quota_add_account", {
          input: { provider: "doubao", import_local: true, alias: alias || undefined },
        });
        aiAddOpen = false;
        showToast("已导入本地豆包登录态");
      } catch (e) {
        showToast(`导入失败: ${String(e)}`);
      } finally {
        aiBusy = false;
        renderSettingsMain();
      }
    });

    settingsMain.querySelector("#btn-ai-add-submit")?.addEventListener("click", async () => {
      const alias = settingsMain.querySelector<HTMLInputElement>("#ai-add-alias")?.value.trim();
      const input: Record<string, unknown> = {
        provider: aiSelectedProvider,
        alias: alias || undefined,
        source: settingsMain.querySelector<HTMLInputElement>("#ai-add-source")?.value.trim() || undefined,
        region: settingsMain.querySelector<HTMLSelectElement>("#ai-add-region")?.value || undefined,
        api_key: settingsMain.querySelector<HTMLInputElement>("#ai-add-key")?.value.trim() || undefined,
        base_url: settingsMain.querySelector<HTMLInputElement>("#ai-add-baseurl")?.value.trim() || undefined,
        access_token: settingsMain.querySelector<HTMLInputElement>("#ai-add-acctok")?.value.trim() || undefined,
        user_id: settingsMain.querySelector<HTMLInputElement>("#ai-add-uid")?.value.trim() || undefined,
        url: settingsMain.querySelector<HTMLInputElement>("#ai-add-url")?.value.trim() || undefined,
        method: settingsMain.querySelector<HTMLSelectElement>("#ai-add-method")?.value || undefined,
        unit: settingsMain.querySelector<HTMLInputElement>("#ai-add-unit")?.value.trim() || undefined,
        remaining_path: settingsMain.querySelector<HTMLInputElement>("#ai-add-rempath")?.value.trim() || undefined,
        total_path: settingsMain.querySelector<HTMLInputElement>("#ai-add-totpath")?.value.trim() || undefined,
        email: settingsMain.querySelector<HTMLInputElement>("#ai-add-email")?.value.trim() || undefined,
        cookie: settingsMain.querySelector<HTMLTextAreaElement>("#ai-add-cookie")?.value.trim() || undefined,
      };
      aiBusy = true;
      renderSettingsMain();
      try {
        await invoke("ai_quota_add_account", { input });
        aiAddOpen = false;
        showToast("已添加账号并开始同步");
      } catch (e) {
        showToast(`添加失败: ${String(e)}`);
      } finally {
        aiBusy = false;
        renderSettingsMain();
      }
    });

    settingsMain.querySelectorAll<HTMLElement>("[data-ai-expand]").forEach((el) => {
      el.addEventListener("click", (e) => {
        if ((e.target as HTMLElement).closest(".drag-handle")) return;
        const id = el.dataset.aiExpand!;
        if (aiExpandedIds.has(id)) aiExpandedIds.delete(id);
        else aiExpandedIds.add(id);
        renderSettingsMain();
      });
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-ai-alias-save]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.dataset.aiAliasSave!;
        const val = settingsMain.querySelector<HTMLInputElement>(`[data-ai-alias-input="${id}"]`)?.value.trim();
        if (val) {
          void invoke("ai_quota_update_account", { id, patch: { alias: val } });
          showToast("已更新备注名");
        }
      });
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-ai-enable]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.dataset.aiEnable!;
        const acc = accounts.find((a) => a.id === id);
        if (acc) {
          void invoke("ai_quota_update_account", { id, patch: { enabled: !acc.enabled } });
        }
      });
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-ai-pin]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.dataset.aiPin!;
        const acc = accounts.find((a) => a.id === id);
        if (acc) {
          void invoke("ai_quota_update_account", { id, patch: { pinned: !acc.pinned } });
        }
      });
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-ai-accent]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.dataset.aiAccent!;
        const accent = btn.dataset.accentVal!;
        void invoke("ai_quota_update_account", { id, patch: { accent } });
      });
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-ai-ricon]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.dataset.aiRicon!;
        const relay_icon = btn.dataset.riconVal!;
        void invoke("ai_quota_update_account", { id, patch: { relay_icon } });
      });
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-ai-select]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.dataset.aiSelect!;
        void invoke("ai_quota_select_account", { id });
      });
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-ai-refresh-one]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.dataset.aiRefreshOne!;
        void invoke("ai_quota_refresh", { accountId: id });
      });
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-ai-remove]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.dataset.aiRemove!;
        void invoke("ai_quota_remove_account", { id });
        showToast("已移除账号及本地加密凭证");
      });
    });

    const aiSortRows = Array.from(settingsMain.querySelectorAll<HTMLElement>(".ai-acc-card[data-ai-sort-id]"));
    let aiDragState: {
      srcId: string;
      srcEl: HTMLElement;
      startY: number;
      active: boolean;
      dropTargetId: string | null;
      dropAfter: boolean;
    } | null = null;

    const onAiMove = (e: PointerEvent) => {
      if (!aiDragState) return;
      if (!aiDragState.active) {
        if (Math.abs(e.clientY - aiDragState.startY) < 4) return;
        aiDragState.active = true;
        aiDragState.srcEl.classList.add("is-dragging");
      }
      for (const r of aiSortRows) r.classList.remove("drop-before", "drop-after");
      aiDragState.dropTargetId = null;
      for (const r of aiSortRows) {
        const rect = r.getBoundingClientRect();
        if (e.clientY >= rect.top && e.clientY <= rect.bottom) {
          const tid = r.dataset.aiSortId!;
          if (tid !== aiDragState.srcId) {
            const after = e.clientY > rect.top + rect.height * 0.5;
            aiDragState.dropTargetId = tid;
            aiDragState.dropAfter = after;
            r.classList.add(after ? "drop-after" : "drop-before");
          }
          break;
        }
      }
    };

    const onAiUp = () => {
      window.removeEventListener("pointermove", onAiMove);
      window.removeEventListener("pointerup", onAiUp);
      window.removeEventListener("pointercancel", onAiUp);
      if (!aiDragState) return;
      const { active, srcId, dropTargetId, dropAfter } = aiDragState;
      aiDragState = null;
      for (const r of aiSortRows) r.classList.remove("is-dragging", "drop-before", "drop-after");
      if (active && dropTargetId && dropTargetId !== srcId) {
        const ids = accounts.map((a) => a.id).filter((x) => x !== srcId);
        let idx = ids.indexOf(dropTargetId);
        if (idx >= 0) {
          if (dropAfter) idx += 1;
          ids.splice(idx, 0, srcId);
          void invoke("ai_quota_reorder_accounts", { ids });
        }
      }
    };

    for (const card of aiSortRows) {
      const handle = card.querySelector<HTMLElement>(".drag-handle");
      handle?.addEventListener("pointerdown", (e) => {
        if (e.button !== 0) return;
        const srcId = card.dataset.aiSortId;
        if (!srcId) return;
        e.preventDefault();
        e.stopPropagation();
        aiDragState = {
          srcId,
          srcEl: card,
          startY: e.clientY,
          active: false,
          dropTargetId: null,
          dropAfter: false,
        };
        window.addEventListener("pointermove", onAiMove);
        window.addEventListener("pointerup", onAiUp);
        window.addEventListener("pointercancel", onAiUp);
      });
    }
    return;
  }

  if (activeSection === "ai-agent-hud") {
    const mod = modMap.get("ai-agent-hud");
    if (!mod) return;
    const saved = (snapshot.config.modules["ai-agent-hud"]?.settings ?? {}) as Partial<{
      auto_open_bubble: boolean;
    }>;
    const hud = (snapshot.module_data["ai-agent-hud"] ?? mod.last_data) as AiAgentHudPayload | undefined;
    const integrations = hud?.integrations ?? [];
    const verifiedAgents = new Set(["claude_code", "opencode", "agy"]);
    const autoBubble = saved.auto_open_bubble ?? hud?.auto_open_bubble ?? true;
    const portInfo = hud?.server_running
      ? `正在监听 127.0.0.1:${hud.server_port}`
      : mod.enabled
        ? "正在启动本地桥接服务…"
        : "模块未开启（零后台占用）";

    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">AI Agent 联动</h2>
        <span class="np-mono" style="font-size:11px;color:var(--np-accent)">${escapeHtml(portInfo)}</span>
      </div>
      ${renderFeatureHeaderCard(mod, "terminal")}
      ${mod.enabled ? "" : renderModuleDisabledHint("AI Agent 联动")}

      <div class="sec-label">联动方式与气泡行为</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">收到待确认/待选择请求时自动弹出提醒</div>
            <div class="sec-row-desc">关闭后仍可在灵动岛卡片中查看并一键切回对应窗口</div>
          </div>
          ${switchHtml("agent-hud-auto-bubble", autoBubble, autoBubble ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">测试与联调（验证宠物表情与审批气泡）</div>
            <div class="sec-row-desc">模拟思考、文件写入、待审批弹窗与任务完成反馈，不修改本地配置</div>
          </div>
          <div style="display:flex;gap:6px;flex-wrap:wrap">
            <button type="button" class="np-btn mini" data-agent-sim="thinking">测试思考</button>
            <button type="button" class="np-btn mini" data-agent-sim="tool">测试工具</button>
            <button type="button" class="np-btn mini is-primary" data-agent-sim="approval">测试审批气泡</button>
            <button type="button" class="np-btn mini" data-agent-sim="complete">测试完成</button>
          </div>
        </div>
      </div>

      <div class="sec-label" style="display:flex;align-items:center;justify-content:space-between">
        <span>本地 CLI / IDE 钩子接入（共 ${integrations.length} 项）</span>
        <div style="display:flex;gap:6px">
          <button type="button" id="btn-agent-install-detected" class="np-btn mini is-primary">一键接入已检测</button>
          <button type="button" id="btn-agent-refresh-int" class="np-btn mini">${icon("refresh", 12)} 重新检测</button>
        </div>
      </div>
      <div class="sec-card">
        ${integrations
          .map(
            (item) => {
              const verified = verifiedAgents.has(item.agent);
              return `
              <div class="sec-row">
                <div style="min-width:0;flex:1">
                  <div class="sec-row-title" style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
                    <span>${escapeHtml(item.label)}</span>
                    <span class="np-mono" style="font-size:10px;padding:1px 6px;border-radius:999px;background:${verified ? "var(--np-ok-soft, rgba(16,185,129,0.14))" : "var(--np-warn-soft, rgba(245,158,11,0.14))"};color:${verified ? "var(--np-ok, #10b981)" : "var(--np-warn, #d97706)"}">${verified ? "已实测" : "实验性"}</span>
                    <span class="np-mono" style="font-size:10px;padding:1px 6px;border-radius:999px;background:${item.hook_installed ? "var(--np-accent-soft)" : "var(--np-surface-alt)"};color:${item.hook_installed ? "var(--np-accent)" : "var(--np-ink-subtle)"}">${item.hook_installed ? "已安装钩子" : item.detected ? "已检测到环境" : "未检测到目录"}</span>
                  </div>
                  <div class="sec-row-desc np-mono" style="font-size:10.5px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${escapeHtml(item.mode)} · ${escapeHtml(item.config_path)}</div>
                </div>
                <div style="display:flex;gap:6px;flex-shrink:0">
                  <button type="button" class="np-btn mini${item.hook_installed ? "" : " is-primary"}" data-agent-hook-act="${item.hook_installed ? "uninstall_hook" : "install_hook"}" data-agent-id="${escapeHtml(item.agent)}">${item.hook_installed ? "卸载钩子" : "安装钩子"}</button>
                </div>
              </div>`;
            }
          )
          .join("")}
      </div>
      <div class="sec-hint" style="margin-top:8px">已实测验证：Claude Code / OpenCode / agy；其余工具当前为实验性接入。智谱 Coding Plan（GLM）若运行在 Claude Code / OpenCode / Cursor / Qwen Code 中，接入对应工具即可自动联动；豆包办公桌面端暂未开放本地 Hook 接口，字节系 IDE 已内置 Trae 支持。</div>

      <div class="sec-label" style="margin-top:16px">本地 MCP 服务接入（实验性）</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">启用本机 stdio MCP 桥接服务</div>
            <div class="sec-row-desc">为 Claude Code / Cursor / Codex / Qoder 提供受控工具：番茄计时（focus_timer）、喝水久坐打卡（health_reminder）、桌宠状态与心情（pet_status）、近期剪贴板预览（clipboard_recent）</div>
          </div>
          ${switchHtml("agent-mcp-toggle", Boolean(snapshot.config.general.mcp_enabled), snapshot.config.general.mcp_enabled ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">客户端配置片段（--mcp stdio 入口）</div>
            <div class="sec-row-desc">开启服务后，将对应配置粘贴到客户端的 MCP 配置文件即可</div>
          </div>
          <div style="display:flex;gap:6px;flex-wrap:wrap">
            <button type="button" id="btn-mcp-copy-json" class="np-btn mini">复制 JSON 配置</button>
            <button type="button" id="btn-mcp-copy-toml" class="np-btn mini">复制 Codex TOML</button>
          </div>
        </div>
      </div>
    `;

    bindFeatureHeaderToggle("ai-agent-hud");
    settingsMain.querySelector<HTMLButtonElement>("#agent-hud-auto-bubble")?.addEventListener("click", () => {
      const next = !autoBubble;
      const curMod = snapshot!.config.modules["ai-agent-hud"] ?? { enabled: mod.enabled, settings: {} };
      const nextSettings = { ...curMod.settings, auto_open_bubble: next };
      curMod.settings = nextSettings;
      snapshot!.config.modules["ai-agent-hud"] = curMod;
      void invoke("set_module_settings", { moduleId: "ai-agent-hud", settings: nextSettings });
      renderSettingsMain();
    });
    settingsMain.querySelector("#btn-agent-install-detected")?.addEventListener("click", async () => {
      try {
        const res = (await invoke("ai_agent_hud_action", {
          action: "install_detected_hooks",
          payload: {},
        })) as { message?: string };
        showToast(res?.message || "操作完成");
      } catch (err) {
        showToast(`操作失败: ${String(err)}`);
      }
    });
    settingsMain.querySelector("#btn-agent-refresh-int")?.addEventListener("click", async () => {
      await invoke("ai_agent_hud_action", { action: "refresh_integrations", payload: {} });
      showToast("已刷新本地 Agent 集成状态");
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-agent-hook-act]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const act = btn.dataset.agentHookAct;
        const agent = btn.dataset.agentId;
        if (!act || !agent) return;
        try {
          const res = (await invoke("ai_agent_hud_action", {
            action: act,
            payload: { agent },
          })) as { message?: string };
          showToast(res?.message || "操作完成");
        } catch (err) {
          showToast(`操作失败: ${String(err)}`);
        }
      });
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-agent-sim]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const kind = btn.dataset.agentSim || "thinking";
        if (!mod.enabled) {
          showToast("请先开启上方「AI Agent 联动」开关");
          return;
        }
        await invoke("ai_agent_hud_action", {
          action: "simulate",
          payload: { kind, agent: "claude_code" },
        });
      });
    });
    settingsMain.querySelector("#agent-mcp-toggle")?.addEventListener("click", () => {
      const next = !Boolean(snapshot?.config.general.mcp_enabled);
      updateGeneralPatch({ mcp_enabled: next });
      renderSettingsMain();
      showToast(next ? "已开启本地 MCP 服务" : "已关闭本地 MCP 服务");
    });
    settingsMain.querySelector("#btn-mcp-copy-json")?.addEventListener("click", async () => {
      try {
        const snippet = await invoke<string>("mcp_get_client_config", { format: "json" });
        await navigator.clipboard.writeText(snippet);
        showToast("已复制 MCP JSON 配置");
      } catch (err) {
        showToast(`复制失败: ${String(err)}`);
      }
    });
    settingsMain.querySelector("#btn-mcp-copy-toml")?.addEventListener("click", async () => {
      try {
        const snippet = await invoke<string>("mcp_get_client_config", { format: "toml" });
        await navigator.clipboard.writeText(snippet);
        showToast("已复制 Codex TOML 配置");
      } catch (err) {
        showToast(`复制失败: ${String(err)}`);
      }
    });
    return;
  }

  if (activeSection === "live-pay") {
    const mod = modMap.get("live-pay");
    if (!mod) return;
    const saved = (snapshot.config.modules["live-pay"]?.settings ?? {}) as Partial<{
      monthly_salary: number;
      work_start: string;
      work_end: string;
      breaks: LivePayBreakDto[];
      work_days: number[];
      pinned_show: "amount" | "countdown" | "rotate";
    }>;
    const lp = snapshot.module_data["live-pay"] as LivePayPayload | undefined;
    const salary = Number(saved.monthly_salary ?? lp?.monthly_salary ?? 0);
    const workStart = saved.work_start ?? lp?.work_start ?? "09:00";
    const workEnd = saved.work_end ?? lp?.work_end ?? "18:00";
    const breaks: LivePayBreakDto[] = Array.isArray(saved.breaks)
      ? saved.breaks
      : lp?.breaks ?? [{ from: "12:00", to: "13:30", paid: false }];
    const workDays: number[] = Array.isArray(saved.work_days)
      ? saved.work_days
      : lp?.work_days ?? [1, 2, 3, 4, 5];
    const pinnedShow = saved.pinned_show ?? lp?.pinned_show ?? "amount";

    const commitLivePay = (patch: Record<string, unknown>, rerender = false) => {
      void invoke("live_pay_action", { patch });
      if (rerender) {
        const curMod = snapshot!.config.modules["live-pay"] ?? { enabled: mod.enabled, settings: {} };
        Object.assign(curMod.settings, patch);
        snapshot!.config.modules["live-pay"] = curMod;
        renderSettingsMain();
      }
    };

    const weekNames = ["一", "二", "三", "四", "五", "六", "日"];
    const breaksHtml = breaks
      .map(
        (b, idx) => `
        <div class="sec-row" style="gap:8px">
          <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap">
            <span class="np-mono muted" style="font-size:11px">#${idx + 1}</span>
            <input type="time" class="np-input" style="width:104px;padding:3px 6px" data-lp-brk-from="${idx}" value="${escapeHtml(b.from)}" />
            <span>-</span>
            <input type="time" class="np-input" style="width:104px;padding:3px 6px" data-lp-brk-to="${idx}" value="${escapeHtml(b.to)}" />
          </div>
          <div style="display:flex;align-items:center;gap:8px">
            ${switchHtml("", b.paid, b.paid ? "计薪" : "不计薪", `data-lp-brk-paid="${idx}"`)}
            <button type="button" class="np-btn mini" data-lp-brk-del="${idx}">删除</button>
          </div>
        </div>
      `
      )
      .join("");

    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">实时工资</h2>
        <span id="lp-live-status" class="np-mono" style="font-size:11px;color:var(--np-accent)">${lp && lp.monthly_salary > 0 ? `今日已赚 ¥${lp.earned_today.toFixed(2)}` : "自动保存 · 修改即生效"}</span>
      </div>
      ${renderFeatureHeaderCard(mod, "wallet")}
      ${mod.enabled ? "" : renderModuleDisabledHint("实时工资")}

      <div id="lp-validation-msg">${lp?.validation_error ? `<div class="modules-banner" style="margin-bottom:10px;border-color:var(--np-warn-border);color:var(--np-warn)">${escapeHtml(lp.validation_error)}</div>` : ""}</div>

      <div class="sec-label">薪资与班次（即时自动保存）</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">税前/税后月薪（元/月）</div>
            <div class="sec-row-desc">按当月实际工作日数折算日薪与每秒增量</div>
          </div>
          <input id="lp-salary-inp" class="np-input" style="width:130px;text-align:right" type="number" min="0" step="100" placeholder="例如 15000" value="${salary > 0 ? salary : ""}" />
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">上下班时间</div>
            <div class="sec-row-desc">支持跨午夜夜班（如下班时间早于上班时间，如 22:00 - 06:00）</div>
          </div>
          <div style="display:flex;align-items:center;gap:6px">
            <input id="lp-start-inp" type="time" class="np-input" style="width:108px;padding:3px 6px" value="${escapeHtml(workStart)}" />
            <span>-</span>
            <input id="lp-end-inp" type="time" class="np-input" style="width:108px;padding:3px 6px" value="${escapeHtml(workEnd)}" />
          </div>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">每周工作日</div>
            <div class="sec-row-desc">非工作日显示「今天不打怪」与距离下个工作日上班倒计时</div>
          </div>
          <div class="theme-seg">
            ${weekNames
              .map((name, i) => {
                const wd = i + 1;
                const on = workDays.includes(wd);
                return `<button type="button" class="theme-seg-btn${on ? " is-active" : ""}" data-lp-wd="${wd}">${name}</button>`;
              })
              .join("")}
          </div>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">胶囊常驻显示</div>
            <div class="sec-row-desc">选择灵动岛收起态胶囊芯片展示的内容</div>
          </div>
          <div class="theme-seg">
            ${(
              [
                ["amount", "今日金额"],
                ["countdown", "下班倒计时"],
                ["rotate", "8s 轮换"],
              ] as const
            )
              .map(
                ([id, lbl]) =>
                  `<button type="button" class="theme-seg-btn${pinnedShow === id ? " is-active" : ""}" data-lp-pinned="${id}">${lbl}</button>`
              )
              .join("")}
          </div>
        </div>
      </div>

      <div class="sec-label" style="display:flex;align-items:center;justify-content:space-between">
        <span>休息段（最多 4 段 · 不计薪段计价器暂停）</span>
        ${breaks.length < 4 ? `<button id="lp-brk-add" class="np-btn mini">＋ 添加休息段</button>` : ""}
      </div>
      <div class="sec-card">
        ${breaks.length > 0 ? breaksHtml : `<div class="sec-row"><span class="sec-row-desc">暂无休息段（全程连续计薪）</span></div>`}
      </div>
    `;

    bindFeatureHeaderToggle("live-pay");

    let salaryDebounce: number | null = null;
    const salaryInp = settingsMain.querySelector<HTMLInputElement>("#lp-salary-inp");
    salaryInp?.addEventListener("input", () => {
      if (salaryDebounce !== null) window.clearTimeout(salaryDebounce);
      salaryDebounce = window.setTimeout(() => {
        const val = Math.max(0, Number(salaryInp.value) || 0);
        commitLivePay({ monthly_salary: val });
      }, 280);
    });
    salaryInp?.addEventListener("change", () => {
      const val = Math.max(0, Number(salaryInp.value) || 0);
      commitLivePay({ monthly_salary: val });
    });

    settingsMain.querySelector<HTMLInputElement>("#lp-start-inp")?.addEventListener("change", (e) => {
      commitLivePay({ work_start: (e.target as HTMLInputElement).value });
    });
    settingsMain.querySelector<HTMLInputElement>("#lp-end-inp")?.addEventListener("change", (e) => {
      commitLivePay({ work_end: (e.target as HTMLInputElement).value });
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-lp-wd]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const wd = Number(btn.dataset.lpWd);
        const next = workDays.includes(wd)
          ? workDays.filter((x) => x !== wd)
          : [...workDays, wd].sort((a, b) => a - b);
        commitLivePay({ work_days: next }, true);
      });
    });

    settingsMain.querySelectorAll<HTMLButtonElement>("[data-lp-pinned]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const p = btn.dataset.lpPinned;
        if (p) commitLivePay({ pinned_show: p }, true);
      });
    });

    settingsMain.querySelector("#lp-brk-add")?.addEventListener("click", () => {
      if (breaks.length >= 4) return;
      const next = [...breaks, { from: "12:00", to: "13:00", paid: false }];
      commitLivePay({ breaks: next }, true);
    });

    settingsMain.querySelectorAll<HTMLInputElement>("[data-lp-brk-from]").forEach((inp) => {
      inp.addEventListener("change", () => {
        const idx = Number(inp.dataset.lpBrkFrom);
        const next = breaks.map((b, i) => (i === idx ? { ...b, from: inp.value } : b));
        commitLivePay({ breaks: next }, true);
      });
    });
    settingsMain.querySelectorAll<HTMLInputElement>("[data-lp-brk-to]").forEach((inp) => {
      inp.addEventListener("change", () => {
        const idx = Number(inp.dataset.lpBrkTo);
        const next = breaks.map((b, i) => (i === idx ? { ...b, to: inp.value } : b));
        commitLivePay({ breaks: next }, true);
      });
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-lp-brk-paid]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const idx = Number(btn.dataset.lpBrkPaid);
        const next = breaks.map((b, i) => (i === idx ? { ...b, paid: !b.paid } : b));
        commitLivePay({ breaks: next }, true);
      });
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-lp-brk-del]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const idx = Number(btn.dataset.lpBrkDel);
        const next = breaks.filter((_, i) => i !== idx);
        commitLivePay({ breaks: next }, true);
      });
    });
    return;
  }

  if (activeSection === "word-cards") {
    const mod = modMap.get("word-cards");
    if (!mod) return;
    const saved = (snapshot.config.modules["word-cards"]?.settings ?? {}) as Record<string, unknown>;
    const wc = snapshot.module_data["word-cards"] as WordCardsPayload | undefined;
    const lang = (String(saved.lang ?? wc?.lang ?? "en") === "ja" ? "ja" : "en") as "en" | "ja";
    const enBook = String(saved.en_book ?? (wc?.lang === "en" ? wc.book : "cet") ?? "cet");
    const jaBook = String(saved.ja_book ?? (wc?.lang === "ja" ? wc.book : "n5") ?? "n5");
    const activeBook = lang === "ja" ? jaBook : enBook;
    const mode = String(saved.mode ?? wc?.mode ?? "flashcard");
    const voiceAccent = String(saved.voice_accent ?? wc?.voice_accent ?? "us");
    const hideFurigana = Boolean(saved.hide_furigana ?? wc?.hide_furigana ?? false);
    const dailyGoal = Number(saved.daily_goal ?? wc?.daily_goal ?? 20);
    const studyQueue = String(saved.study_queue ?? wc?.study_queue ?? "mixed");
    const showInCap = saved.show_in_capsule !== undefined ? Boolean(saved.show_in_capsule) : (wc?.show_in_capsule ?? true);
    const rotateSecs = Number(saved.capsule_rotate_secs ?? wc?.capsule_rotate_secs ?? 30);
    const customWords = wc?.custom_words ?? [];

    const enBookOpts = [
      ["cet", "四六级 (CET4/6 全量)"],
      ["ielts", "雅思 / 考研 (全量)"],
      ["tech", "科研 / 程序员高频"],
      ["custom", "自建生词本"],
      ["mistakes", "错词攻坚本"],
    ];
    const jaBookOpts = [
      ["kana", "五十音 (含清/浊/拗音+易混对比)"],
      ["n5", "JLPT N5 (全量)"],
      ["n4", "JLPT N4 (全量)"],
      ["n3", "JLPT N3 (全量)"],
      ["n2", "JLPT N2 (全量)"],
      ["n1", "JLPT N1 (全量)"],
      ["custom", "自建生词本"],
      ["mistakes", "错词攻坚本"],
    ];
    const bookOpts = lang === "ja" ? jaBookOpts : enBookOpts;

    const commitWcSettings = (patch: Record<string, unknown>, rerender = true) => {
      const curMod = snapshot!.config.modules["word-cards"] ?? { enabled: mod.enabled, settings: {} };
      Object.assign(curMod.settings, patch);
      snapshot!.config.modules["word-cards"] = curMod;
      void invoke("word_cards_action", { action: "set_settings", payload: patch });
      if (rerender) renderSettingsMain();
    };

    settingsMain.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between">
        <h2 class="sec-page-title">随手背词</h2>
        <span class="np-mono" style="font-size:11px;color:var(--np-accent)">原生词库 · FSRS-5 记忆曲线</span>
      </div>
      ${renderFeatureHeaderCard(mod, "book")}
      ${mod.enabled ? "" : renderModuleDisabledHint("随手背词")}

      <div class="sec-label">词书与学习偏好</div>
      <div class="sec-card">
        <div class="sec-row">
          <div>
            <div class="sec-row-title">当前学习语种</div>
            <div class="sec-row-desc">英语（四六级/雅思考研/科研）与日语（五十音/N5–N1）按需加载，关闭零内存占用</div>
          </div>
          <div class="theme-seg">
            <button type="button" class="theme-seg-btn${lang === "en" ? " is-active" : ""}" data-wc-set-lang="en">英文词库</button>
            <button type="button" class="theme-seg-btn${lang === "ja" ? " is-active" : ""}" data-wc-set-lang="ja">日文词库</button>
          </div>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">默认词书（${lang === "ja" ? "日文" : "英文"}）</div>
            <div class="sec-row-desc">切换当前语种默认学习的词书；错词本在标记「不认识」或答错时自动收录</div>
          </div>
          <select id="wc-book-sel" class="ctrl-select">
            ${bookOpts
              .map(
                ([id, label]) =>
                  `<option value="${id}" ${activeBook === id ? "selected" : ""}>${label}</option>`
              )
              .join("")}
          </select>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">默认练习模式</div>
            <div class="sec-row-desc">闪卡三档自评、四选一测验（支持错选重试）或拼写听写（日语支持罗马音直转假名）</div>
          </div>
          <div class="theme-seg">
            <button type="button" class="theme-seg-btn${mode === "flashcard" ? " is-active" : ""}" data-wc-set-mode="flashcard">闪卡</button>
            <button type="button" class="theme-seg-btn${mode === "quiz" ? " is-active" : ""}" data-wc-set-mode="quiz">四选一</button>
            <button type="button" class="theme-seg-btn${mode === "spell" ? " is-active" : ""}" data-wc-set-mode="spell">拼写</button>
          </div>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">英语朗读口音</div>
            <div class="sec-row-desc">优先调用高清语音并支持本地 Web Speech 自动离线回退</div>
          </div>
          <div class="theme-seg">
            <button type="button" class="theme-seg-btn${voiceAccent === "us" ? " is-active" : ""}" data-wc-accent="us">美音 US</button>
            <button type="button" class="theme-seg-btn${voiceAccent === "uk" ? " is-active" : ""}" data-wc-accent="uk">英音 UK</button>
          </div>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">日语默认隐藏假名（盲测读音）</div>
            <div class="sec-row-desc">开启后卡片正面仅展示汉字，点击翻面后显示假名与罗马音</div>
          </div>
          ${switchHtml("wc-hide-kana", hideFurigana, hideFurigana ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">每日新词目标</div>
            <div class="sec-row-desc">每日计划新学词条数（5 - 200）；往日旧词复习单独统计，不占用今日新词名额</div>
          </div>
          <input id="wc-goal-inp" type="number" min="5" max="200" class="np-input" style="width:90px;text-align:right" value="${dailyGoal}" />
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">学习队列策略</div>
            <div class="sec-row-desc">控制出词优先级：混合（先清到期复习再学新词）、仅复习、随机抽查或仅学新词</div>
          </div>
          <select id="wc-queue-sel" class="ctrl-select">
            <option value="mixed" ${studyQueue === "mixed" ? "selected" : ""}>混合（复习优先）</option>
            <option value="review" ${studyQueue === "review" ? "selected" : ""}>仅复习到期词</option>
            <option value="random" ${studyQueue === "random" ? "selected" : ""}>随机抽查（优先已学词）</option>
            <option value="new" ${studyQueue === "new" ? "selected" : ""}>仅学未学新词</option>
          </select>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">灵动岛胶囊常驻显示</div>
            <div class="sec-row-desc">在收起态胶囊中展示当前词条，抬头即可扫一眼加深印象</div>
          </div>
          ${switchHtml("wc-cap-show", showInCap, showInCap ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-title">胶囊自动轮换间隔</div>
            <div class="sec-row-desc">仅轮播收起态胶囊预览词，不会打断或跳过展开学习中的当前单词</div>
          </div>
          <select id="wc-rot-sel" class="ctrl-select">
            <option value="0" ${rotateSecs === 0 ? "selected" : ""}>手动切换</option>
            <option value="15" ${rotateSecs === 15 ? "selected" : ""}>15 秒</option>
            <option value="30" ${rotateSecs === 30 ? "selected" : ""}>30 秒</option>
            <option value="60" ${rotateSecs === 60 ? "selected" : ""}>60 秒</option>
            <option value="120" ${rotateSecs === 120 ? "selected" : ""}>2 分钟</option>
          </select>
        </div>
      </div>

      <div class="sec-label" style="display:flex;align-items:center;justify-content:space-between">
        <span>自建生词本（当前语种：${lang === "ja" ? "日文" : "英文"}）</span>
        <button id="wc-reset-prog" class="np-btn mini">重置当前语种 SRS 进度</button>
      </div>
      <div class="sec-card">
        <div class="sec-row" style="flex-direction:column;align-items:stretch;gap:8px">
          ${
            lang === "ja"
              ? `<div style="display:grid;grid-template-columns:1fr 1fr 1fr;gap:6px">
                   <input id="wc-add-word" class="np-input" placeholder="日文原形/汉字（如 桜）" />
                   <input id="wc-add-kana" class="np-input" placeholder="假名读音（如 さくら）" />
                   <input id="wc-add-romaji" class="np-input" placeholder="罗马音（可选，如 sakura）" />
                 </div>`
              : `<div style="display:grid;grid-template-columns:1fr 1fr;gap:6px">
                   <input id="wc-add-word" class="np-input" placeholder="英文单词（如 serendipity）" />
                   <input id="wc-add-phonetic" class="np-input" placeholder="音标（可选，如 /ˌserənˈdɪpəti/）" />
                 </div>`
          }
          <div style="display:grid;grid-template-columns:1fr 1fr auto;gap:6px">
            <input id="wc-add-mean" class="np-input" placeholder="中文释义（必填）" />
            <input id="wc-add-ex" class="np-input" placeholder="例句（可选）" />
            <button id="wc-add-btn" class="np-btn is-primary">添加</button>
          </div>
        </div>
        ${
          customWords.length > 0
            ? customWords
                .map(
                  (w) => `
                  <div class="sec-row">
                    <div>
                      <div class="sec-row-title">${escapeHtml(w.word)} <span class="np-mono muted" style="font-size:11px">${escapeHtml(w.lang === "ja" ? [w.kana, w.romaji].filter(Boolean).join(" · ") : w.phonetic)}</span></div>
                      <div class="sec-row-desc">${escapeHtml(w.meaning)}</div>
                    </div>
                    <button class="np-btn mini" data-wc-del="${escapeHtml(w.id)}">删除</button>
                  </div>
                `
                )
                .join("")
            : `<div class="sec-row"><span class="sec-row-desc">暂无自定义生词，上方可直接添加</span></div>`
        }
      </div>
    `;

    bindFeatureHeaderToggle("word-cards");
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-wc-set-lang]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const l = btn.dataset.wcSetLang;
        if (l) commitWcSettings({ lang: l });
      });
    });
    settingsMain.querySelector<HTMLSelectElement>("#wc-book-sel")?.addEventListener("change", (e) => {
      const b = (e.target as HTMLSelectElement).value;
      if (b) {
        commitWcSettings(lang === "ja" ? { ja_book: b, book: b } : { en_book: b, book: b });
      }
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-wc-set-mode]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const m = btn.dataset.wcSetMode;
        if (m) commitWcSettings({ mode: m });
      });
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-wc-accent]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const a = btn.dataset.wcAccent;
        if (a) commitWcSettings({ voice_accent: a });
      });
    });
    settingsMain.querySelector("#wc-hide-kana")?.addEventListener("click", () => {
      commitWcSettings({ hide_furigana: !hideFurigana });
    });
    settingsMain.querySelector<HTMLInputElement>("#wc-goal-inp")?.addEventListener("change", (e) => {
      const val = Math.max(5, Math.min(200, Number((e.target as HTMLInputElement).value) || 20));
      commitWcSettings({ daily_goal: val });
    });
    settingsMain.querySelector<HTMLSelectElement>("#wc-queue-sel")?.addEventListener("change", (e) => {
      const q = (e.target as HTMLSelectElement).value;
      if (q) commitWcSettings({ study_queue: q });
    });
    settingsMain.querySelector("#wc-cap-show")?.addEventListener("click", () => {
      commitWcSettings({ show_in_capsule: !showInCap });
    });
    settingsMain.querySelector<HTMLSelectElement>("#wc-rot-sel")?.addEventListener("change", (e) => {
      commitWcSettings({ capsule_rotate_secs: Number((e.target as HTMLSelectElement).value) || 0 });
    });
    settingsMain.querySelector("#wc-reset-prog")?.addEventListener("click", () => {
      void invoke("word_cards_action", { action: "reset_progress" });
      showToast("已重置当前语种 SRS 进度");
    });
    settingsMain.querySelector("#wc-add-btn")?.addEventListener("click", () => {
      const word = (settingsMain.querySelector<HTMLInputElement>("#wc-add-word")?.value ?? "").trim();
      const phonetic = (settingsMain.querySelector<HTMLInputElement>("#wc-add-phonetic")?.value ?? "").trim();
      const kana = (settingsMain.querySelector<HTMLInputElement>("#wc-add-kana")?.value ?? "").trim();
      const romaji = (settingsMain.querySelector<HTMLInputElement>("#wc-add-romaji")?.value ?? "").trim();
      const meaning = (settingsMain.querySelector<HTMLInputElement>("#wc-add-mean")?.value ?? "").trim();
      const example = (settingsMain.querySelector<HTMLInputElement>("#wc-add-ex")?.value ?? "").trim();
      if (!word || !meaning) {
        showToast("请填写单词和释义");
        return;
      }
      void invoke("word_cards_action", {
        action: "add_custom",
        payload: { lang, word, phonetic, kana, romaji, meaning, example },
      });
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-wc-del]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.dataset.wcDel;
        if (id) void invoke("word_cards_action", { action: "delete_custom", payload: { id } });
      });
    });
    return;
  }

  if (activeSection === "media-smtc") {
    const mod = modMap.get("media-smtc");
    if (!mod) return;
    const saved = (snapshot.config.modules["media-smtc"]?.settings ?? {}) as Record<string, unknown>;
    const policy = typeof saved.session_policy === "string" ? saved.session_policy : "music_first";
    const capMode =
      saved.capsule_lyrics_mode === "wide" || saved.capsule_lyrics_mode === "stacked"
        ? "wide"
        : "compact";
    const showTrans = saved.show_trans !== false;
    const showRoma = saved.show_roma !== false;
    const autoTranslate = saved.auto_translate === true;
    const engine = typeof saved.translate_engine === "string" ? saved.translate_engine : "free";
    const endpoint = typeof saved.translate_endpoint === "string" ? saved.translate_endpoint : "";
    const apiKey = typeof saved.translate_api_key === "string" ? saved.translate_api_key : "";
    const model = typeof saved.translate_model === "string" ? saved.translate_model : "gpt-4o-mini";
    const ovEnabled = saved.overlay_enabled === true;
    const ovLocked = saved.overlay_locked === true;
    const ovFontSize = typeof saved.overlay_font_size === "number" ? saved.overlay_font_size : 24;
    const ovOpacity = typeof saved.overlay_opacity === "number" ? saved.overlay_opacity : 0.92;
    const ovMaxLines = typeof saved.overlay_max_lines === "number" ? saved.overlay_max_lines : 2;
    const ovBgStyle =
      saved.overlay_bg_style === "glass" || saved.overlay_bg_style === "solid"
        ? saved.overlay_bg_style
        : "none";
    const ovBgColor = typeof saved.overlay_bg_color === "string" && /^#[0-9a-fA-F]{3,6}$/.test(saved.overlay_bg_color) ? saved.overlay_bg_color : "#14181e";
    const ovBgOpacity = typeof saved.overlay_bg_opacity === "number" ? Math.max(0.1, Math.min(0.95, saved.overlay_bg_opacity)) : 0.62;
    const ovFontFamily = typeof saved.overlay_font_family === "string" ? saved.overlay_font_family : "system";
    const ovTextColor = typeof saved.overlay_text_color === "string" && /^#[0-9a-fA-F]{3,6}$/.test(saved.overlay_text_color) ? saved.overlay_text_color : "#ffffff";
    const ovSubColor = typeof saved.overlay_sub_color === "string" && /^#[0-9a-fA-F]{3,6}$/.test(saved.overlay_sub_color) ? saved.overlay_sub_color : "";
    const ovStrokeWidth = typeof saved.overlay_stroke_width === "number" ? Math.max(0, Math.min(4, saved.overlay_stroke_width)) : 1.5;
    const ovStrokeColor = typeof saved.overlay_stroke_color === "string" && /^#[0-9a-fA-F]{3,6}$/.test(saved.overlay_stroke_color) ? saved.overlay_stroke_color : "#000000";
    const capModeDisabled = ovMaxLines >= 2;
    const capLyricsEnabled = saved.capsule_lyrics_enabled !== false;
    const hideWhenPaused = saved.hide_lyrics_when_paused === true;
    const fontPreviewMap: Record<string, string> = {
      system: '"Segoe UI", "Microsoft YaHei UI", sans-serif',
      yahei: '"Microsoft YaHei UI", "Microsoft YaHei", sans-serif',
      simhei: '"SimHei", "Microsoft YaHei UI", sans-serif',
      kaiti: '"KaiTi", "STKaiti", serif',
      songti: '"SimSun", "NSimSun", serif',
      fangsong: '"FangSong", "STFangsong", serif',
      rounded: '"YouYuan", "PingFang SC", "Microsoft YaHei UI", sans-serif',
      mono: '"Cascadia Mono", Consolas, monospace',
    };
    const previewBgHex = ovBgColor.replace(/^#/, "");
    const rawR = parseInt(previewBgHex.length === 3 ? previewBgHex[0] + previewBgHex[0] : previewBgHex.slice(0, 2), 16);
    const rawG = parseInt(previewBgHex.length === 3 ? previewBgHex[1] + previewBgHex[1] : previewBgHex.slice(2, 4), 16);
    const rawB = parseInt(previewBgHex.length === 3 ? previewBgHex[2] + previewBgHex[2] : previewBgHex.slice(4, 6), 16);
    const pR = Number.isNaN(rawR) ? 20 : rawR;
    const pG = Number.isNaN(rawG) ? 24 : rawG;
    const pB = Number.isNaN(rawB) ? 30 : rawB;
    const previewBoxBg =
      ovBgStyle === "none"
        ? "transparent"
        : `rgba(${pR}, ${pG}, ${pB}, ${ovBgOpacity.toFixed(2)})`;
    const previewBoxBorder = ovBgStyle === "none" ? "none" : "1px solid rgba(255,255,255,0.16)";
    const previewBoxBlur = ovBgStyle === "glass" ? "backdrop-filter:blur(10px);" : "";

    const commitMediaSettings = (patch: Record<string, unknown>) => {
      const next = { ...saved, ...patch };
      if (!snapshot) return;
      if (!snapshot.config.modules["media-smtc"]) {
        snapshot.config.modules["media-smtc"] = { enabled: mod.enabled, settings: next };
      } else {
        snapshot.config.modules["media-smtc"].settings = next;
      }
      void invoke("set_module_settings", { moduleId: "media-smtc", settings: next });
      renderSettingsMain();
    };

    settingsMain.innerHTML = `
      ${renderFeatureHeaderCard(mod, "lyrics")}

      <div class="sec-card">
        <div class="sec-card-title">播放源与胶囊歌词样式</div>
        <div class="sec-row">
          <div>
            <div class="sec-row-label">媒体会话策略</div>
            <div class="sec-row-desc">避免刷网页视频抢占音乐歌词显示</div>
          </div>
          <select id="ms-policy-sel" class="np-input" style="width:168px">
            <option value="music_first"${policy === "music_first" ? " selected" : ""}>音乐应用优先（推荐）</option>
            <option value="spotify_only"${policy === "spotify_only" ? " selected" : ""}>仅追踪 Spotify</option>
            <option value="auto"${policy === "auto" ? " selected" : ""}>自动跟随系统当前会话</option>
          </select>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-label">灵动岛显示歌词</div>
            <div class="sec-row-desc">关闭后灵动岛收起态不再显示歌词，展开面板仍可使用播放控制与滚动歌词</div>
          </div>
          ${switchHtml("ms-cap-enable", capLyricsEnabled, capLyricsEnabled ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-label">暂停时自动隐藏歌词</div>
            <div class="sec-row-desc">音乐暂停时自动隐藏灵动岛胶囊歌词与桌面歌词浮窗，恢复播放后自动重新显示</div>
          </div>
          ${switchHtml("ms-hide-paused", hideWhenPaused, hideWhenPaused ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-label">歌词显示行数</div>
            <div class="sec-row-desc">控制上下灵动岛与桌面歌词最多显示的行数（按「原文 → 翻译 → 罗马音 → 下一句」从已开启轨道填充；展开卡始终显示完整已开启轨道）</div>
          </div>
          <div class="np-seg">
            <button type="button" class="np-btn mini${ovMaxLines === 1 ? " is-active" : ""}" data-ms-ov-lines="1">1 行</button>
            <button type="button" class="np-btn mini${ovMaxLines === 2 ? " is-active" : ""}" data-ms-ov-lines="2">2 行</button>
            <button type="button" class="np-btn mini${ovMaxLines === 3 ? " is-active" : ""}" data-ms-ov-lines="3">3 行</button>
          </div>
        </div>
        <div class="sec-row"${capModeDisabled ? ' style="opacity:0.48"' : ""}>
          <div>
            <div class="sec-row-label">灵动岛胶囊歌词格式</div>
            <div class="sec-row-desc">${
              capModeDisabled
                ? `当前为 ${ovMaxLines} 行模式，灵动岛已在靠屏幕里侧自动展开多行歌词（此项仅 1 行模式生效）`
                : "仅 1 行模式生效：紧凑为短芯片，加宽为完整单行歌词"
            }</div>
          </div>
          <div class="np-seg">
            <button type="button" class="np-btn mini${capMode === "compact" ? " is-active" : ""}" data-ms-cap-mode="compact"${capModeDisabled ? " disabled" : ""}>紧凑</button>
            <button type="button" class="np-btn mini${capMode === "wide" ? " is-active" : ""}" data-ms-cap-mode="wide"${capModeDisabled ? " disabled" : ""}>加宽</button>
          </div>
        </div>
      </div>

      <div class="sec-card">
        <div class="sec-card-title">翻译与日文罗马音</div>
        <div class="sec-row">
          <div>
            <div class="sec-row-label">显示中文翻译</div>
            <div class="sec-row-desc">独立开关，同步作用于胶囊、展开卡和桌面歌词浮窗</div>
          </div>
          ${switchHtml("ms-show-trans", showTrans, showTrans ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-label">显示日文罗马音</div>
            <div class="sec-row-desc">独立开关，可与中文翻译任意组合显示</div>
          </div>
          ${switchHtml("ms-show-roma", showRoma, showRoma ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-label">自动机翻无翻译曲目</div>
            <div class="sec-row-desc">默认关闭（推荐手动点击「机翻」按需翻译并永久缓存）</div>
          </div>
          ${switchHtml("ms-auto-trans", autoTranslate, autoTranslate ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-label">翻译引擎</div>
            <div class="sec-row-desc">优先使用 QQ / 网易云人工翻译，缺失时使用此引擎补全</div>
          </div>
          <select id="ms-engine-sel" class="np-input" style="width:168px">
            <option value="free"${engine === "free" ? " selected" : ""}>免配免费翻译</option>
            <option value="openai_compat"${engine === "openai_compat" ? " selected" : ""}>OpenAI 兼容接口</option>
            <option value="deepl"${engine === "deepl" ? " selected" : ""}>DeepL API</option>
            <option value="off"${engine === "off" ? " selected" : ""}>关闭机翻</option>
          </select>
        </div>
        ${
          engine === "openai_compat" || engine === "deepl"
            ? `
          <div class="sec-row" style="flex-direction:column;align-items:stretch;gap:6px">
            <input id="ms-endpoint-inp" class="np-input" type="text" placeholder="${engine === "deepl" ? "可选自定义 DeepL URL（留空自动选择）" : "Base URL，如 https://api.openai.com/v1"}" value="${escapeHtml(endpoint)}" />
            <input id="ms-key-inp" class="np-input" type="password" placeholder="API Key" value="${escapeHtml(apiKey)}" />
            ${
              engine === "openai_compat"
                ? `<input id="ms-model-inp" class="np-input" type="text" placeholder="模型名，如 gpt-4o-mini" value="${escapeHtml(model)}" />`
                : ""
            }
          </div>
        `
            : ""
        }
      </div>

      <div class="sec-card">
        <div class="sec-card-title">独立桌面歌词浮窗</div>
        <div class="sec-row">
          <div>
            <div class="sec-row-label">开启桌面歌词浮窗</div>
            <div class="sec-row-desc">按需创建，关闭即销毁 WebView2 释放全部内存</div>
          </div>
          ${switchHtml("ms-ov-enable", ovEnabled, ovEnabled ? "已开启" : "已关闭")}
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-label">锁定鼠标穿透</div>
            <div class="sec-row-desc">开启后点击直接穿过浮窗；可在此处、灵动岛或托盘解锁</div>
          </div>
          ${switchHtml("ms-ov-lock", ovLocked, ovLocked ? "已锁定" : "未锁定")}
        </div>
        <div class="sec-row">
          <div class="sec-row-label">字号（<span id="ms-ov-size-val">${ovFontSize}</span>px）</div>
          <input id="ms-ov-size" type="range" min="16" max="48" step="2" value="${ovFontSize}" style="width:160px" />
        </div>
        <div class="sec-row">
          <div class="sec-row-label">整体不透明度（<span id="ms-ov-opacity-val">${Math.round(ovOpacity * 100)}</span>%）</div>
          <input id="ms-ov-opacity" type="range" min="35" max="100" step="5" value="${Math.round(ovOpacity * 100)}" style="width:160px" />
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-label">歌词背景</div>
            <div class="sec-row-desc">选择透明悬浮、毛玻璃或纯色胶囊底框</div>
          </div>
          <div class="np-seg">
            <button type="button" class="np-btn mini${ovBgStyle === "none" ? " is-active" : ""}" data-ms-ov-bg="none">无背景</button>
            <button type="button" class="np-btn mini${ovBgStyle === "glass" ? " is-active" : ""}" data-ms-ov-bg="glass">毛玻璃</button>
            <button type="button" class="np-btn mini${ovBgStyle === "solid" ? " is-active" : ""}" data-ms-ov-bg="solid">纯色底</button>
          </div>
        </div>
        ${
          ovBgStyle !== "none"
            ? `
        <div class="sec-row">
          <div class="sec-row-label">背景颜色与不透明度（<span id="ms-ov-bg-op-val">${Math.round(ovBgOpacity * 100)}</span>%）</div>
          <div style="display:flex;align-items:center;gap:8px">
            <input id="ms-ov-bg-color" type="color" value="${escapeHtml(ovBgColor)}" style="width:30px;height:26px;padding:0;border:1px solid var(--np-line);border-radius:6px;background:transparent;cursor:pointer" />
            <input id="ms-ov-bg-opacity" type="range" min="10" max="95" step="5" value="${Math.round(ovBgOpacity * 100)}" style="width:124px" />
          </div>
        </div>
        `
            : ""
        }
        <div class="sec-row">
          <div>
            <div class="sec-row-label">歌词字体</div>
            <div class="sec-row-desc">应用于桌面歌词浮窗的原文、翻译与罗马音</div>
          </div>
          <select id="ms-ov-font-sel" class="np-input" style="width:168px">
            <option value="system"${ovFontFamily === "system" ? " selected" : ""}>系统默认</option>
            <option value="yahei"${ovFontFamily === "yahei" ? " selected" : ""}>微软雅黑</option>
            <option value="simhei"${ovFontFamily === "simhei" ? " selected" : ""}>黑体</option>
            <option value="kaiti"${ovFontFamily === "kaiti" ? " selected" : ""}>楷体</option>
            <option value="songti"${ovFontFamily === "songti" ? " selected" : ""}>宋体</option>
            <option value="fangsong"${ovFontFamily === "fangsong" ? " selected" : ""}>仿宋</option>
            <option value="rounded"${ovFontFamily === "rounded" ? " selected" : ""}>幼圆 / 圆体</option>
            <option value="mono"${ovFontFamily === "mono" ? " selected" : ""}>等宽字体</option>
          </select>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-label">主歌词颜色</div>
            <div class="sec-row-desc">可点选常用色或自定义取色</div>
          </div>
          <div style="display:flex;align-items:center;gap:6px">
            ${["#ffffff", "#fef08a", "#7dd3fc", "#f9a8d4", "#86efac"]
              .map(
                (c) =>
                  `<button type="button" data-ms-ov-text-preset="${c}" title="${c}" style="width:18px;height:18px;border-radius:50%;border:2px solid ${ovTextColor.toLowerCase() === c ? "var(--accent, #5eb5a6)" : "rgba(148,163,184,0.45)"};background:${c};cursor:pointer;padding:0"></button>`
              )
              .join("")}
            <input id="ms-ov-text-color" type="color" value="${escapeHtml(ovTextColor)}" style="width:30px;height:26px;padding:0;border:1px solid var(--np-line);border-radius:6px;background:transparent;cursor:pointer" />
          </div>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-label">副歌词颜色</div>
            <div class="sec-row-desc">翻译 / 罗马音 / 下一句颜色（留空则自动跟随主题色）</div>
          </div>
          <div style="display:flex;align-items:center;gap:6px">
            <input id="ms-ov-sub-color" type="color" value="${escapeHtml(ovSubColor || "#5eb5a6")}" style="width:30px;height:26px;padding:0;border:1px solid var(--np-line);border-radius:6px;background:transparent;cursor:pointer" />
            <button type="button" id="ms-ov-sub-auto" class="np-btn mini${!ovSubColor ? " is-active" : ""}">跟随主题</button>
          </div>
        </div>
        <div class="sec-row">
          <div>
            <div class="sec-row-label">文字描边（<span id="ms-ov-stroke-val">${ovStrokeWidth.toFixed(1)}</span>px）</div>
            <div class="sec-row-desc">调整外描边粗细与颜色，提升浅色壁纸下的可读性（0 为无描边）</div>
          </div>
          <div style="display:flex;align-items:center;gap:8px">
            <input id="ms-ov-stroke-color" type="color" value="${escapeHtml(ovStrokeColor)}" style="width:30px;height:26px;padding:0;border:1px solid var(--np-line);border-radius:6px;background:transparent;cursor:pointer" />
            <input id="ms-ov-stroke-width" type="range" min="0" max="4" step="0.5" value="${ovStrokeWidth}" style="width:124px" />
          </div>
        </div>
        <div style="margin-top:8px;padding:12px 14px;border-radius:12px;background:linear-gradient(135deg,#2b3545 0%,#465a72 50%,#28303d 100%);display:flex;justify-content:center;align-items:center">
          <div style="display:inline-flex;flex-direction:column;align-items:center;gap:2px;padding:${ovBgStyle === "none" ? "2px 8px" : "7px 18px 8px"};border-radius:12px;background:${previewBoxBg};border:${previewBoxBorder};${previewBoxBlur}opacity:${ovOpacity};font-family:${fontPreviewMap[ovFontFamily] ?? fontPreviewMap.system};text-align:center">
            <div style="font-size:${Math.max(15, Math.min(26, Math.round(ovFontSize * 0.85)))}px;font-weight:700;line-height:1.25;color:${escapeHtml(ovTextColor)};paint-order:stroke fill;-webkit-text-stroke:${ovStrokeWidth}px ${escapeHtml(ovStrokeColor)};text-shadow:0 2px 6px rgba(0,0,0,0.8)">此刻风吹过夏夜的街角</div>
            <div style="font-size:${Math.max(11, Math.min(16, Math.round(ovFontSize * 0.56)))}px;font-weight:600;line-height:1.22;color:${escapeHtml(ovSubColor || "var(--accent, #5eb5a6)")};paint-order:stroke fill;-webkit-text-stroke:${(ovStrokeWidth * 0.72).toFixed(2)}px ${escapeHtml(ovStrokeColor)};text-shadow:0 1px 3px rgba(0,0,0,0.85)">桌面歌词样式实时预览 · Hanbao Lyrics</div>
          </div>
        </div>
        <div class="sec-row">
          <div class="sec-row-desc">位置记忆支持多显示器与混合 DPI</div>
          <div style="display:flex;gap:8px">
            <button type="button" id="ms-ov-style-reset" class="np-btn mini">恢复默认样式</button>
            <button type="button" id="ms-ov-reset" class="np-btn mini">重置浮窗位置</button>
            <button type="button" id="ms-clear-cache" class="np-btn mini">清理歌词缓存</button>
          </div>
        </div>
      </div>
    `;

    bindFeatureHeaderToggle("media-smtc");
    settingsMain.querySelector<HTMLSelectElement>("#ms-policy-sel")?.addEventListener("change", (e) => {
      commitMediaSettings({ session_policy: (e.target as HTMLSelectElement).value });
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-ms-cap-mode]").forEach((btn) => {
      btn.addEventListener("click", () => {
        if (capModeDisabled) return;
        const m = btn.dataset.msCapMode;
        if (m) commitMediaSettings({ capsule_lyrics_mode: m });
      });
    });
    settingsMain.querySelector("#ms-cap-enable")?.addEventListener("click", () => {
      commitMediaSettings({ capsule_lyrics_enabled: !capLyricsEnabled });
    });
    settingsMain.querySelector("#ms-hide-paused")?.addEventListener("click", () => {
      commitMediaSettings({ hide_lyrics_when_paused: !hideWhenPaused });
    });
    settingsMain.querySelector("#ms-show-trans")?.addEventListener("click", () => {
      commitMediaSettings({ show_trans: !showTrans });
    });
    settingsMain.querySelector("#ms-show-roma")?.addEventListener("click", () => {
      commitMediaSettings({ show_roma: !showRoma });
    });
    settingsMain.querySelector("#ms-auto-trans")?.addEventListener("click", () => {
      commitMediaSettings({ auto_translate: !autoTranslate });
    });
    settingsMain.querySelector<HTMLSelectElement>("#ms-engine-sel")?.addEventListener("change", (e) => {
      commitMediaSettings({ translate_engine: (e.target as HTMLSelectElement).value });
    });
    settingsMain.querySelector<HTMLInputElement>("#ms-endpoint-inp")?.addEventListener("change", (e) => {
      commitMediaSettings({ translate_endpoint: (e.target as HTMLInputElement).value.trim() });
    });
    settingsMain.querySelector<HTMLInputElement>("#ms-key-inp")?.addEventListener("change", (e) => {
      commitMediaSettings({ translate_api_key: (e.target as HTMLInputElement).value.trim() });
    });
    settingsMain.querySelector<HTMLInputElement>("#ms-model-inp")?.addEventListener("change", (e) => {
      commitMediaSettings({ translate_model: (e.target as HTMLInputElement).value.trim() });
    });
    settingsMain.querySelector("#ms-ov-enable")?.addEventListener("click", () => {
      commitMediaSettings({ overlay_enabled: !ovEnabled });
    });
    settingsMain.querySelector("#ms-ov-lock")?.addEventListener("click", () => {
      commitMediaSettings({ overlay_locked: !ovLocked });
    });
    const ovSizeEl = settingsMain.querySelector<HTMLInputElement>("#ms-ov-size");
    const ovSizeValEl = settingsMain.querySelector<HTMLElement>("#ms-ov-size-val");
    ovSizeEl?.addEventListener("input", () => {
      if (ovSizeValEl) ovSizeValEl.textContent = ovSizeEl.value;
    });
    ovSizeEl?.addEventListener("change", () => {
      commitMediaSettings({ overlay_font_size: Number(ovSizeEl.value) || 24 });
    });
    const ovOpacityEl = settingsMain.querySelector<HTMLInputElement>("#ms-ov-opacity");
    const ovOpacityValEl = settingsMain.querySelector<HTMLElement>("#ms-ov-opacity-val");
    ovOpacityEl?.addEventListener("input", () => {
      if (ovOpacityValEl) ovOpacityValEl.textContent = ovOpacityEl.value;
    });
    ovOpacityEl?.addEventListener("change", () => {
      commitMediaSettings({ overlay_opacity: (Number(ovOpacityEl.value) || 92) / 100 });
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-ms-ov-bg]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const v = btn.dataset.msOvBg;
        if (v) commitMediaSettings({ overlay_bg_style: v });
      });
    });
    settingsMain.querySelector<HTMLInputElement>("#ms-ov-bg-color")?.addEventListener("change", (e) => {
      commitMediaSettings({ overlay_bg_color: (e.target as HTMLInputElement).value || "#14181e" });
    });
    const ovBgOpEl = settingsMain.querySelector<HTMLInputElement>("#ms-ov-bg-opacity");
    const ovBgOpValEl = settingsMain.querySelector<HTMLElement>("#ms-ov-bg-op-val");
    ovBgOpEl?.addEventListener("input", () => {
      if (ovBgOpValEl) ovBgOpValEl.textContent = ovBgOpEl.value;
    });
    ovBgOpEl?.addEventListener("change", () => {
      commitMediaSettings({ overlay_bg_opacity: (Number(ovBgOpEl.value) || 62) / 100 });
    });
    settingsMain.querySelector<HTMLSelectElement>("#ms-ov-font-sel")?.addEventListener("change", (e) => {
      commitMediaSettings({ overlay_font_family: (e.target as HTMLSelectElement).value || "system" });
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-ms-ov-text-preset]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const c = btn.dataset.msOvTextPreset;
        if (c) commitMediaSettings({ overlay_text_color: c });
      });
    });
    settingsMain.querySelector<HTMLInputElement>("#ms-ov-text-color")?.addEventListener("change", (e) => {
      commitMediaSettings({ overlay_text_color: (e.target as HTMLInputElement).value || "#ffffff" });
    });
    settingsMain.querySelector<HTMLInputElement>("#ms-ov-sub-color")?.addEventListener("change", (e) => {
      commitMediaSettings({ overlay_sub_color: (e.target as HTMLInputElement).value || "" });
    });
    settingsMain.querySelector("#ms-ov-sub-auto")?.addEventListener("click", () => {
      commitMediaSettings({ overlay_sub_color: "" });
    });
    const ovStrokeWEl = settingsMain.querySelector<HTMLInputElement>("#ms-ov-stroke-width");
    const ovStrokeValEl = settingsMain.querySelector<HTMLElement>("#ms-ov-stroke-val");
    ovStrokeWEl?.addEventListener("input", () => {
      if (ovStrokeValEl) ovStrokeValEl.textContent = Number(ovStrokeWEl.value).toFixed(1);
    });
    ovStrokeWEl?.addEventListener("change", () => {
      commitMediaSettings({ overlay_stroke_width: Number(ovStrokeWEl.value) || 0 });
    });
    settingsMain.querySelector<HTMLInputElement>("#ms-ov-stroke-color")?.addEventListener("change", (e) => {
      commitMediaSettings({ overlay_stroke_color: (e.target as HTMLInputElement).value || "#000000" });
    });
    settingsMain.querySelector("#ms-ov-style-reset")?.addEventListener("click", () => {
      commitMediaSettings({
        overlay_bg_style: "none",
        overlay_bg_color: "#14181e",
        overlay_bg_opacity: 0.62,
        overlay_font_family: "system",
        overlay_text_color: "#ffffff",
        overlay_sub_color: "",
        overlay_stroke_width: 1.5,
        overlay_stroke_color: "#000000",
      });
      showToast("已恢复默认桌面歌词样式");
    });
    settingsMain.querySelectorAll<HTMLButtonElement>("[data-ms-ov-lines]").forEach((btn) => {
      btn.addEventListener("click", () => {
        commitMediaSettings({ overlay_max_lines: Number(btn.dataset.msOvLines) || 2 });
      });
    });
    settingsMain.querySelector("#ms-ov-reset")?.addEventListener("click", () => {
      void invoke("lyrics_overlay_reset_position");
      showToast("已重置桌面歌词位置");
    });
    settingsMain.querySelector("#ms-clear-cache")?.addEventListener("click", () => {
      void invoke("media_clear_lyrics_cache");
      showToast("已清理歌词缓存");
    });
    return;
  }

  // About section
  const formatUpdateBytes = (bytes: number): string => {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  };
  const upd = snapshot.update;
  const curVer = upd?.current_version || "1.1.5";
  const updStatus = upd?.status ?? "idle";

  const changelogSubtitle = isProEdition
    ? "启动时自动检测并强制更新至最新版本"
    : "版本更新记录";
  const releaseNotesRaw = upd?.release_notes?.trim() ?? "";
  let updDesc = changelogSubtitle;
  let updExtra = `<div class="update-notes-box" style="white-space:pre-wrap;word-break:break-word;max-height:180px;overflow-y:auto;">${escapeHtml(releaseNotesRaw || "启动时自动同步最新版本与更新日志，当前已是最新版本。")}</div>`;
  let updActionHtml = "";

  if (updStatus === "available" && upd?.latest_version) {
    const sizeText = upd.asset_size ? ` · ${formatUpdateBytes(upd.asset_size)}` : "";
    updDesc = `发现新版本 v${escapeHtml(upd.latest_version)}${sizeText}`;
    if (upd.error) {
      updExtra = `<div class="sec-row-desc" style="color:var(--np-warn);margin-top:4px">${escapeHtml(upd.error)}</div>` + updExtra;
    }
    updActionHtml = `<button id="btn-download-update" class="np-btn is-primary" style="display:inline-flex;align-items:center;gap:6px"><span class="nav-update-dot" style="box-shadow:none"></span> 立即更新并重启</button>`;
  } else if (updStatus === "downloading") {
    const total = upd?.total_bytes || upd?.asset_size || 0;
    const dl = upd?.downloaded_bytes || 0;
    const pct = total > 0 ? Math.min(100, Math.round((dl / total) * 100)) : 0;
    const bytesLabel = total > 0 ? `${formatUpdateBytes(dl)} / ${formatUpdateBytes(total)}` : formatUpdateBytes(dl);
    updDesc = `正在下载新版本安装包 (${pct}% · ${bytesLabel})`;
    updExtra += `<div class="update-progress-track"><div class="update-progress-fill" style="width:${pct}%"></div></div>`;
    updActionHtml = `<button class="np-btn" disabled>下载中…</button>`;
  } else if (updStatus === "installing") {
    updDesc = "下载完成，正在自动替换更新并清理旧版本，程序即将重启…";
    updExtra += `<div class="update-progress-track"><div class="update-progress-fill" style="width:100%"></div></div>`;
    updActionHtml = `<button class="np-btn" disabled>正在安装…</button>`;
  } else if (updStatus === "error" && upd?.error) {
    updDesc = `更新提示：${escapeHtml(upd.error)}`;
  }

  settingsMain.innerHTML = `
    <h2 class="sec-page-title">关于汉堡桌宠</h2>
    <div class="sec-card">
      <div class="sec-row">
        <div>
          <div class="sec-row-title">Hanbao Desktop (汉堡桌宠)</div>
          <div class="sec-row-desc">Windows 原生「悬浮桌宠 ⇄ 屏幕边缘灵动岛」双形态个人效率助手</div>
        </div>
        <span class="np-tag is-live">v${escapeHtml(curVer)}</span>
      </div>
      <div class="sec-row" style="align-items:flex-start">
        <div style="flex:1;min-width:0;padding-right:${updActionHtml ? "12px" : "0"}">
          <div class="sec-row-title" style="display:flex;align-items:center;gap:6px">
            <span>更新日志</span>
            ${updStatus === "available" ? `<span class="np-tag is-live">NEW</span>` : ""}
          </div>
          <div class="sec-row-desc">${updDesc}</div>
          ${updExtra}
        </div>
        ${updActionHtml ? `<div style="flex-shrink:0">${updActionHtml}</div>` : ""}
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
  settingsMain.querySelector("#btn-download-update")?.addEventListener("click", () => {
    void invoke("download_and_install_update");
  });
  settingsMain.querySelector("#btn-open-data-dir")?.addEventListener("click", () => {
    void invoke("open_data_dir");
  });
}

function renderSettingsView() {
  if (!snapshot) return;
  const p1 = document.getElementById("wiz-pane-1");
  if (p1) p1.innerHTML = "";
  wizardShell.style.display = "none";
  settingsShell.style.display = "grid";
  btnCloseTop.style.display = "inline-flex";
  btnReplayTutorial.style.display = "inline-flex";
  pageTitle.textContent = "汉堡桌宠 · 设置中心";
  pageSubtitle.textContent = "左侧快速切换通用、汉堡吉祥物、边缘灵动岛、模块与各功能设置";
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
    const legacyMap: Record<string, SettingsSectionId> = {
      appearance: "pet",
      position: "island",
      pages: "modules",
      "input-status": "island",
    };
    const mapped = legacyMap[section] ?? section;
    const validIds = new Set<SettingsSectionId>([
      "general",
      "pet",
      "island",
      "modules",
      "sysinfo",
      "wireless-battery",
      "weather",
      "pomodoro-focus",
      "health-reminder",
      "clipboard-shelf",
      "ai-quota",
      "ai-agent-hud",
      "live-pay",
      "word-cards",
      "media-smtc",
      "about",
    ]);
    if (validIds.has(mapped as SettingsSectionId)) {
      activeSection = mapped as SettingsSectionId;
    }
  }
  if (step && step >= 1 && step <= 3) {
    currentStep = step;
    if (!section && !isWizardMode()) {
      activeSection = step === 1 ? "pet" : step === 2 ? "modules" : "general";
    }
  }
}

function handleEvent(ev: AppEvent) {
  if (!snapshot) return;
  switch (ev.type) {
    case "pet_palette_changed":
      snapshot.config.pet.palette = ev.payload.palette;
      syncActiveBurgerTheme();
      previewBot?.setPalette(ev.payload.palette);
      renderRoot();
      break;
    case "dock_state_changed":
      snapshot.docked = ev.payload.docked;
      snapshot.dock_edge = ev.payload.edge;
      snapshot.dock_ratio = ev.payload.ratio;
      if (!isWizardMode() && activeSection === "island") {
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
      if (ev.payload.section === "welcome") {
        tutorialReplay = true;
        currentStep = 1;
        setWizardStep(1);
        break;
      }
      if (ev.payload.section) tutorialReplay = false;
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
      if (
        ev.payload.module_id === "ai-quota" &&
        !isWizardMode() &&
        activeSection === "ai-quota" &&
        !aiAddOpen &&
        !(document.activeElement instanceof HTMLInputElement || document.activeElement instanceof HTMLTextAreaElement)
      ) {
        renderSettingsMain();
      } else if (
        ev.payload.module_id === "ai-agent-hud" &&
        !isWizardMode() &&
        activeSection === "ai-agent-hud"
      ) {
        renderSettingsMain();
      } else if (
        ev.payload.module_id === "word-cards" &&
        !isWizardMode() &&
        activeSection === "word-cards" &&
        !(document.activeElement instanceof HTMLInputElement || document.activeElement instanceof HTMLTextAreaElement)
      ) {
        renderSettingsMain();
      } else if (
        ev.payload.module_id === "live-pay" &&
        !isWizardMode() &&
        activeSection === "live-pay"
      ) {
        const lp = ev.payload.payload as LivePayPayload;
        const statusEl = document.getElementById("lp-live-status");
        if (statusEl) {
          statusEl.textContent =
            lp && lp.monthly_salary > 0
              ? `今日已赚 ¥${lp.earned_today.toFixed(2)}`
              : "自动保存 · 修改即生效";
        }
        const valEl = document.getElementById("lp-validation-msg");
        if (valEl) {
          valEl.innerHTML = lp?.validation_error
            ? `<div class="modules-banner" style="margin-bottom:10px;border-color:var(--np-warn-border);color:var(--np-warn)">${escapeHtml(lp.validation_error)}</div>`
            : "";
        }
      }
      break;
    case "update_status_changed":
      snapshot.update = ev.payload;
      if (!isWizardMode()) {
        renderSidebar();
        if (activeSection === "about") {
          renderSettingsMain();
        }
      }
      break;
    case "config_updated": {
      snapshot.config = ev.payload.config;
      syncActiveBurgerTheme();
      const activeEl = document.activeElement;
      const editingInput =
        !isWizardMode() &&
        (activeEl instanceof HTMLInputElement || activeEl instanceof HTMLTextAreaElement) &&
        settingsMain.contains(activeEl);
      if (!editingInput) {
        renderRoot();
      }
      break;
    }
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
  btnFinish.addEventListener("click", finishWizard);
  btnSkip.addEventListener("click", finishWizard);
  btnReplayTutorial.addEventListener("click", startTutorialReplay);
  btnCloseTop.addEventListener("click", () => {
    void invoke("hide_onboarding");
  });
  sidebarSearchInp?.addEventListener("input", () => {
    sidebarSearchQuery = sidebarSearchInp.value;
    renderSidebar();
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

  const pendingEvents: AppEvent[] = [];
  const channel = new Channel<AppEvent>();
  channel.onmessage = (ev) => {
    if (!snapshot) {
      pendingEvents.push(ev);
      return;
    }
    handleEvent(ev);
  };

  snapshot = await invoke<AppSnapshot>("subscribe_events", { onEvent: channel });
  const caps = await invoke<AppCapabilities>("get_app_capabilities").catch(() => ({
    has_pet_window: true,
    has_pro_pet: false,
    has_pet_game: false,
    has_wardrobe: false,
  }));
  isProEdition = Boolean(caps.has_pro_pet);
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
    latestGameSnap = snap;
    equippedGamePalette = snap?.equipped.palette ?? null;
    void listen<PetGameSnapshot>("pet-game:state-changed", (ev) => {
      latestGameSnap = ev.payload;
      const next = ev.payload.equipped.palette;
      if (next !== equippedGamePalette) {
        equippedGamePalette = next;
        syncActiveBurgerTheme();
        previewBot?.setPalette(
          resolveEffectivePalette(snapshot?.config.pet.palette ?? "teal", equippedGamePalette)
        );
      }
      previewBot?.applyGameVisuals?.(ev.payload);
    });
  }
  syncActiveBurgerTheme();
  applyTargetFromParams(initialStep, initialSection);

  renderRoot();
  if (isWizardMode()) {
    setWizardStep(currentStep);
  }
  if (pendingEvents.length > 0) {
    const queued = pendingEvents.splice(0, pendingEvents.length);
    for (const ev of queued) {
      handleEvent(ev);
    }
  }
}

main().catch((err) => {
  console.error("[hanbao-onboarding] init error:", err);
});

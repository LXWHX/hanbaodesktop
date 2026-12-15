# Hanbao Desktop Open Core 拆分与私有 Overlay 架构实施指南（Agent 执行手册）

> **适用仓库**：公开底座 `LXWHX/hanbaodesktop`（基线 `e38c1a5`）+ 新建私有扩展仓 `hanbao-pro`
> **技术栈**：Rust Workspace + Tauri 2 + Vanilla TypeScript + Vite 6
> **任务性质**：仓库架构拆分与扩展点抽离（保留开源基础免费宠，将高级动画、7 层纸娃娃与养成经济闭源隔离）
> **核心目标**：建立 **Open Core（开源底座）+ Private Overlay（私有覆盖层）** 单向依赖架构，在不维护两套重复代码的前提下，支持 `lite` / `community` / `pro` 三档构建变体，为后续私有仓落地 7 层纸娃娃、Schema v3 数值重构与 Steamworks 商业化扫清结构障碍。

## 1. 执行前必查清单（Pre-flight Inspection）

在修改任何文件之前，先读取并核对以下文件，确认精确的符号名、Feature 门控与引用点：

1. `AGENTS.md`（核对仓库编码规范、提交规范与目录硬边界）
2. 根 `Cargo.toml` 与 `apps/desktop/src-tauri/Cargo.toml`（核对 workspace members 与 `lite` / `full` / `pet-window` / `pet-game` 现有 Feature）
3. `apps/desktop/src-tauri/src/{lib.rs,commands.rs,state.rs,pet_host.rs,pet_commands.rs}`（核对 `AppCapabilities`、`ChannelBus`、`#[cfg(feature = "pet-game")]` 全部出现位置，注意 `state.rs` 中 `evaluate_auto_avoid` 的 `pet_game_hide` 是全屏游戏自动避让逻辑，**不属于** `hanbao-pet-game`，切勿误删）
4. `apps/desktop/vite.config.ts` 与 `apps/desktop/package.json`（核对 `BURGER_MOTION_SRC` 本地路径与多入口脚本）
5. `apps/desktop/src/shared/{burger-loader.ts,theme.ts,types.ts}`（核对 `SPECIALTY_BURGER_PALETTES`、限定色板映射与 `PetGameSnapshot` 类型引用）
6. `apps/desktop/src/pet/{burger-host.ts,orbit-ring.ts}` 与 `apps/desktop/src/pet-menu/pet-menu.ts`（核对 `loadBurgerRuntime`、`GAME_SWATCH_COLORS`、`pet_game_*` invoke 调用点）

## 2. 六条不可违背的架构红线

| 编号 | 架构红线 | 具体约束 |
| :--- | :--- | :--- |
| R1 | **核心单向依赖** | `hanbao-core`、`hanbao-platform`、`hanbao-storage`、`hanbao-modules` 严禁依赖 `hanbao-pet-game`、`hanbao-license` 或 `hanbao-social`。 |
| R2 | **无重型前端框架与零 AGPL** | 前端保持纯 Vanilla TypeScript + Vite 6，不引入 React/Vue；新增 Rust / npm 依赖严禁 AGPL，优先 MIT / Apache-2.0 / BSD / CC0。 |
| R3 | **前端窗口零内部交叉引用** | `src/pet/`、`src/pet-menu/` 与 `src/island/`、`src/taskbar-battery/` 之间严禁互相直接 `import` 内部模块；跨窗口契约统一放在 `src/shared/`。 |
| R4 | **配置与游戏存档隔离** | 开源仓 `config.json` 仅存工具与基础桌宠窗口配置；付费养成存档保持独立 `%APPDATA%\hanbao\pet_state.json`，由私有 `hanbao-pet-game` 独占管理。 |
| R5 | **开源仓零私有路径与资产泄漏** | 开源仓不得残留本地绝对路径（如 `E:/个人网站/.../burger-motion`）、限定皮肤色板参数、商业数值表或 7 层纸娃娃切图资产。 |
| R6 | **授权与数值校验后端唯一可信** | 皮肤解锁、盲盒保底、芝士币结算、Pro 能力开关（`AppCapabilities`）必须由 Rust 后端裁决，前端仅按后端能力位渲染 UI。 |

## 3. 三档构建变体与能力矩阵

在现有 `lite` / `full` 基础上，将变体明确划分为三档，开源仓负责前两档，私有仓负责第三档：

| 构建变体 | 所属仓库 | Cargo Features | 前端 `HANBAO_VARIANT` | 桌宠形态与能力 |
| :--- | :--- | :--- | :--- | :--- |
| **`lite`** | `hanbaodesktop`（公开） | `--no-default-features --features lite` | `lite` | 纯灵动岛效率工具，不含 `pet` / `pet-menu` 窗口与代码 |
| **`community`** | `hanbaodesktop`（公开默认） | `community`（启用 `pet-window`） | `community` | 灵动岛 + **基础免费宠**（Win32 无焦点置顶、拖拽/吸附、视线追踪、环绕灵动岛、轻量纯 SVG `BasicPetRenderer`、3–4 套免费基础配色） |
| **`pro`** | `hanbao-pro`（私有） | `pro`（`pet-window` + 私有 `hanbao-pet-game` + `hanbao-license`） | `pro`（配合 `HANBAO_PRO_DIR`） | `community` 全量能力 + `burger-motion` 物理/表情动画 + 7 层纸娃娃衣柜 + Schema v3 养成与盲盒 + Steamworks / 社交模块 |

## 4. 精确文件归属与剥离清单

| 现有文件 / 目录 | 公开仓 (`hanbaodesktop`) | 私有仓 (`hanbao-pro`) | 处理说明 |
| :--- | :--- | :--- | :--- |
| `crates/hanbao-{core,platform,storage,modules}` | 完整保留 | 通过 Submodule 复用 | `hanbao-platform/src/input_counter.rs` 保留底层纯计数能力，仅由私有扩展按需启动 |
| `crates/hanbao-pet-game/` | **删除** | **迁入** `crates/hanbao-pet-game/` | 从开源根 `Cargo.toml` 移除，后续 Schema v3 重构直接在私有仓进行 |
| `apps/desktop/src-tauri/src/lib.rs` | 改造为 `run_with_extension` | 薄壳 `app-pro/src/main.rs` 注入 `ProExtension` | 开源仓移除所有 `#[cfg(feature = "pet-game")]` 逻辑，改走扩展生命周期钩子 |
| `apps/desktop/src-tauri/src/pet_commands.rs` | 仅保留 `pet-window` 命令 | `pet_game_*` 迁入私有扩展 | 拆出末尾 5 个 `pet_game_*` 命令与 `emit("pet-game:*")` 辅助函数 |
| `apps/desktop/src-tauri/src/pet_host.rs` | 保留窗口/视线/前台钩子 | 私有扩展调用 `start_input_counter_task` | 将 `start_input_counter_task` 参数类型改为 `tokio_util::sync::CancellationToken`，彻底断开 `hanbao_pet_game` 依赖 |
| `apps/desktop/src/pet/burger-host.ts` | 保留宿主逻辑，改调 `PetRenderer` 契约 | `frontend-pro/pet-renderer/` 实现 `ProBurgerRenderer` | 通过 `@hanbao-pro/pet-renderer` 编译期 Alias 切换渲染器 |
| `apps/desktop/src/pet-menu/pet-menu.ts` | 保留控制面板与基础色板 | `frontend-pro/pet-menu-ext/` 实现养成/衣柜扩展 | 剥离 `GAME_SWATCH_COLORS` 与 `game` Tab，改走 `@hanbao-pro/pet-menu-ext` |
| `apps/desktop/src/shared/burger-loader.ts` | **删除**（或拆为仅导出类型） | **迁入** `frontend-pro/pet-renderer/burger-loader.ts` | 彻底移除 `BURGER_SCRIPT_ORDER` 与 `SPECIALTY_BURGER_PALETTES` |
| `apps/desktop/src/shared/theme.ts` | 仅保留基础免费配色 Token | 私有仓通过注册函数扩展限定配色 Token | 保留 `registerExtraPalettes()` 扩展钩子，不硬编码限定皮肤 |
| `apps/desktop/vite.config.ts` | 移除本地绝对路径，支持 `HANBAO_PRO_DIR` | CI 与本地构建注入 `HANBAO_PRO_DIR` | 默认指向开源 `BasicPetRenderer` 与 `NoopMenuExtension` |
| `docs/assets/palettes/*` 与 `docs/hanbao_skin_*.md` | **删除** | **迁入**私有仓 `docs/` 与 `assets/` | 避免公开仓暴露商业皮肤资产与 7 层切图流水线规格 |

## 5. 分步实施规格

### Phase A：公开仓 `hanbaodesktop` 瘦身与扩展点抽离

#### Step A1：重构 Cargo Workspace 与 Feature 门控

1. 修改根 `Cargo.toml`：
   - 从 `[workspace].members` 移除 `"crates/hanbao-pet-game"`。
   - 从 `[workspace.dependencies]` 移除 `hanbao-pet-game = { path = "crates/hanbao-pet-game" }`。
   - 确保 `tokio-util = "0.7"` 在 `[workspace.dependencies]` 中可用（已存在）。
2. 删除公开仓中的 `crates/hanbao-pet-game/`、`docs/assets/palettes/`、`docs/hanbao_skin_asset_pipeline_agent_guide.md` 与 `docs/hanbao_skin_fx_palette_sync.md`（先确保已备份至本地待迁入私有仓的目录）。
3. 修改 `apps/desktop/src-tauri/Cargo.toml`：

```toml
[features]
default = ["community"]
lite = []
community = ["pet-window"]
pet-window = []
```

   - 移除 `hanbao-pet-game` 可选依赖与 `pet-game` / `full` feature；补充 `tokio-util.workspace = true` 供 `pet_host.rs` 使用。

#### Step A2：在 `hanbao-desktop-lib` 中引入 `ProExtension` 扩展契约

1. 新增 `apps/desktop/src-tauri/src/extension.rs`，定义零侵入扩展接口与能力声明：

```rust
use crate::state::AppState;
use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, Builder, Wry};

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ProCapabilities {
    pub has_pro_pet: bool,
    pub has_pet_game: bool,
    pub has_wardrobe: bool,
}

impl Default for ProCapabilities {
    fn default() -> Self {
        Self {
            has_pro_pet: false,
            has_pet_game: false,
            has_wardrobe: false,
        }
    }
}

pub trait ProExtension: Send + Sync + 'static {
    fn capabilities(&self) -> ProCapabilities {
        ProCapabilities::default()
    }

    /// 在 Tauri Builder 构建阶段挂载私有 State 或自定义 Plugin（如 pet-game 命令路由）
    fn configure_builder(&self, builder: Builder<Wry>) -> Builder<Wry> {
        builder
    }

    /// 在 App setup 阶段启动私有后台任务（如订阅 ChannelBus::subscribe_activity、启动 Raw Input 计数）
    fn on_setup(&self, _app: &AppHandle, _state: &Arc<AppState>) {}

    /// 在应用退出时触发原子存盘与资源清理
    fn on_exit(&self) {}
}

pub struct NoopExtension;
impl ProExtension for NoopExtension {}
```

2. **Tauri 2 私有命令注册方式（关键）**：
   - Tauri 2 的 `invoke_handler` 只能注册一次，不能简单叠加。为了让私有仓零拷贝扩展 IPC 命令，采用 **Tauri Plugin 模式**（`tauri::plugin::Builder::new("hanbao-pro").invoke_handler(tauri::generate_handler![...]).build()`）：
   - 私有仓在 `configure_builder` 中挂载 `builder.plugin(hanbao_pro_plugin)`，前端私有扩展通过 `invoke("plugin:hanbao-pro|pet_game_get_state")` 调用私有命令；公开仓主 `invoke_handler` 保持纯粹，零 `pet_game_*` 残留。
3. 修改 `apps/desktop/src-tauri/src/commands.rs`：
   - 在 `AppCapabilities` 中纳入 `ProCapabilities`（或从 `State<'_, ProCapabilities>` 读取）：
     - `has_pet_window: cfg!(feature = "pet-window")`
     - `has_pro_pet: caps.has_pro_pet`
     - `has_pet_game: caps.has_pet_game`
     - `has_wardrobe: caps.has_wardrobe`
4. 修改 `apps/desktop/src-tauri/src/lib.rs`：
   - 导出 `pub use extension::{NoopExtension, ProCapabilities, ProExtension};` 与 `pub use state::{AppState, ChannelBus};`（以及 `#[cfg(feature = "pet-window")] pub use pet_host::start_input_counter_task;`）。
   - 将 `pub fn run()` 拆为 `pub fn run_with_extension<E: ProExtension>(ext: E)`，并保留 `pub fn run() { run_with_extension(NoopExtension); }` 供公开仓 `main.rs` 直接调用。
   - 在 `run_with_extension` 中：
     - `builder = builder.manage(ext.capabilities());`
     - `builder = ext.configure_builder(builder);`
     - 在 `setup` 回调中调用 `ext.on_setup(&handle, &app_state);`。
     - 在 `RunEvent::Exit` 中调用 `ext.on_exit();`。
5. 修改 `apps/desktop/src-tauri/src/pet_commands.rs` 与 `pet_host.rs`：
   - 删除 `pet_commands.rs` 中全部 `#[cfg(feature = "pet-game")]` 代码块（第 357 行起）。
   - 修改 `pet_host.rs` 中的 `start_input_counter_task`，将 `hanbao_pet_game::CancellationToken` 替换为 `tokio_util::sync::CancellationToken`，去掉 `#[cfg(feature = "pet-game")]` 门控（改为 `#[cfg(feature = "pet-window")]` 下的 `pub fn` 供私有扩展调用，公开仓默认不调用它，避免免费版空跑输入统计）。
6. 修改 `apps/desktop/src-tauri/src/state.rs`：
   - 将 `open_pet_menu` 中 `else if cfg!(feature = "pet-game")` 分支改为检查 `app.try_state::<ProCapabilities>().map(|c| c.has_pet_game).unwrap_or(false)`。

#### Step A3：前端抽离 `PetRenderer` 契约与 `BasicPetRenderer` 免费基础宠

1. 新增 `apps/desktop/src/pet/renderer-contract.ts`：

```ts
import type { PetForm } from "../shared/types";

export interface PetRendererInit {
  svg: SVGSVGElement;
  state: string;
  palette: string;
  followPointer: boolean;
  nativeDrag: boolean;
  onFrame?: (ms: number) => void;
}

export interface PetRenderer {
  readonly kind: "basic" | "pro";
  setMood(name: string): boolean;
  play(name: string, opts?: { hold?: number; force?: boolean }): boolean;
  stop?(name: string): boolean;
  setPalette(id: string): void;
  setForm(name: PetForm, opts?: { immediate?: boolean }): void;
  setPaused(paused: boolean): void;
  setFollowPointer(enabled: boolean): void;
  setGazeTarget(target: "pointer" | { x: number; y: number } | null): void;
  setExternalDrag(active: boolean, vx?: number, vy?: number): void;
  setProgress(v: number | null): void;
  hop(power?: number): void;
  spinOnce(dir?: number): void;
  wiggle(): void;
  munch?(): void;
  emote(kind: string, opts?: { hold?: number }): void;
  burst?(n?: number, kind?: "confetti" | "puff"): void;
  /** 仅 Pro 渲染器实现：同步 7 层纸娃娃装扮或限定色板快照 */
  applyGameVisuals?(snapshot: unknown): void;
  destroy(): void;
}

export type CreatePetRendererFn = (init: PetRendererInit) => Promise<PetRenderer>;
```

2. 新增 `apps/desktop/src/pet/basic-renderer.ts`（开源默认实现）：
   - 渲染一个简洁、可爱、零外部依赖的纯 SVG 基础汉堡（顶面包 + 芝士/生菜/肉饼 + 底面包 + 豆豆眼 + 腮红），使用 `requestAnimationFrame` 实现轻量呼吸起伏、定时眨眼、视线偏移（跟随 `setGazeTarget`）、拖拽轻微倾斜（响应 `setExternalDrag`）以及点击 `hop` / `wiggle` 弹性反馈。
   - 仅内置免费基础配色（如 `classic`、`butter`、`matcha` 或与开源 `PALETTES` 保持一致的 3–4 套常规配色），不包含 `burger-motion` 物理弹簧、高级情绪粒子、限定配色丝带或 7 层纸娃娃插槽。
   - 导出 `createPetRenderer: CreatePetRendererFn`（作为 `@hanbao-pro/pet-renderer` 的默认目标）。
3. 改造 `apps/desktop/src/pet/burger-host.ts`：
   - 将 `import { loadBurgerRuntime } from "../shared/burger-loader"` 替换为 `import { createPetRenderer } from "@hanbao-pro/pet-renderer"`。
   - 删除 `apps/desktop/src/shared/burger-loader.ts`（迁入私有仓）。
   - 在 `burger-host.ts` 中，所有 `pet-game:state-changed`、`pet-game:toast` 监听以及 `pet_game_get_state` 初始化仅在 `capabilities.has_pet_game === true` 时启用，且通过私有插件命令名（或透传给 `renderer.applyGameVisuals?.(snap)`）解耦，使开源版 `community` 零报错、零无效 IPC。

#### Step A4：前端抽离 `PetMenuExtension` 契约

1. 新增 `apps/desktop/src/pet-menu/extension-contract.ts`：

```ts
import type { AppSnapshot } from "../shared/types";

export interface PetMenuExtensionHost {
  getAppSnapshot(): AppSnapshot | null;
  requestRender(): void;
  showBanner(text: string, isError?: boolean): void;
  syncTheme(overridePalette?: string | null): void;
}

export interface PetMenuExtension {
  readonly enabled: boolean;
  init(host: PetMenuExtensionHost): Promise<void>;
  /** 是否在右键/径向菜单中显示“养成 / 衣柜”入口 */
  hasGameTab(): boolean;
  /** 渲染养成与 7 层衣柜抽屉 HTML，并绑定事件 */
  renderGamePanel(container: HTMLElement): void;
  /** 返回当前生效的装扮覆盖色板（无则返回 null） */
  getEquippedPaletteOverride(): string | null;
  destroy(): void;
}

export type CreatePetMenuExtensionFn = () => PetMenuExtension;
```

2. 新增 `apps/desktop/src/pet-menu/noop-extension.ts`（开源默认实现，导出 `createPetMenuExtension`，`enabled: false`）。
3. 改造 `apps/desktop/src/pet-menu/pet-menu.ts`：
   - 移除硬编码的 `GAME_SWATCH_COLORS`、`refreshGameSnapshot`、`pet_game_*` 调用与 `game` Tab 渲染细节。
   - 改为 `import { createPetMenuExtension } from "@hanbao-pro/pet-menu-ext"`，按 `ext.hasGameTab()` 动态决定是否显示养成/衣柜 Tab。
4. 改造 `apps/desktop/src/shared/theme.ts`：
   - 仅保留开源基础色板；导出 `registerExtraPalettes(palettes: Record<string, PaletteTokens>)`，供私有仓在启动时注入限定皮肤色板（如 `lava_truffle`、`cyber` 等）。

#### Step A5：改造 `apps/desktop/vite.config.ts` 与 `tsconfig.json`

1. 在 `apps/desktop/vite.config.ts` 中彻底删除 `E:/个人网站/personal_icon/burger-motion/src` 硬编码路径，改为通过环境变量 `HANBAO_PRO_DIR` 动态装配：

```ts
const proDir = process.env.HANBAO_PRO_DIR
  ? path.resolve(process.env.HANBAO_PRO_DIR)
  : null;

const variant =
  process.env.HANBAO_VARIANT === "lite" || mode === "lite"
    ? "lite"
    : proDir
      ? "pro"
      : "community";

const rendererAlias = proDir
  ? path.resolve(proDir, "frontend-pro/pet-renderer/index.ts")
  : path.resolve(__dirname, "src/pet/basic-renderer.ts");

const menuExtAlias = proDir
  ? path.resolve(proDir, "frontend-pro/pet-menu-ext/index.ts")
  : path.resolve(__dirname, "src/pet-menu/noop-extension.ts");
```

2. 当 `proDir` 非空时：
   - `server.fs.allow` 仅放行 `[__dirname, proDir]`。
   - 挂载通用静态资产复制插件，将 `${proDir}/assets/burger-motion` 与 `${proDir}/assets/skins-webp` 在 dev 中间件和 `writeBundle` 阶段映射至 `/burger-motion/src` 与 `/skins-webp`。
   - `build.sourcemap` 在 `pro` 模式下强制为 `false`。
3. 在 `apps/desktop/tsconfig.json` 中配置默认 `paths` 映射，确保开源仓独立运行 `tsc --noEmit` 零报错：

```json
{
  "compilerOptions": {
    "paths": {
      "@hanbao-pro/pet-renderer": ["./src/pet/basic-renderer.ts"],
      "@hanbao-pro/pet-menu-ext": ["./src/pet-menu/noop-extension.ts"]
    }
  }
}
```

4. 更新 `apps/desktop/package.json` 脚本：
   - `dev:lite` / `build:lite`：`lite` 纯灵动岛版。
   - `dev:community` / `build:community`（默认）：开源基础免费宠版。
   - 私有构建命令由 `hanbao-pro` 仓库脚本传入 `HANBAO_PRO_DIR` 触发。

---

### Phase B：私有仓 `hanbao-pro` 初始化与 Overlay 装配

#### Step B1：私有仓目录结构

```text
hanbao-pro/
├── Cargo.toml                         # 顶层 Workspace（聚合开源 crates + 私有 crates）
├── vendor/
│   └── hanbaodesktop/                 # Git Submodule -> git@github.com:LXWHX/hanbaodesktop.git
├── crates/
│   ├── hanbao-pet-game/               # 从开源仓迁入，后续在此落地 Schema v3
│   ├── hanbao-license/                # 预留：Steamworks DRM / 离线签名授权校验
│   └── hanbao-social/                 # 预留：Steam Lobbies + SDR 联机
├── assets/
│   ├── burger-motion/                 # 迁入原 E:/个人网站/personal_icon/burger-motion/src
│   └── skins-webp/                    # 后续：7 层纸娃娃九宫格 WebP 切图
├── frontend-pro/
│   ├── pet-renderer/
│   │   ├── index.ts                   # 导出 createPetRenderer（封装 burger-motion + 7 层贴纸）
│   │   ├── burger-loader.ts           # 从原开源仓迁入
│   │   └── specialty-palettes.ts      # 限定配色与粒子配置
│   └── pet-menu-ext/
│       └── index.ts                   # 导出 createPetMenuExtension（养成/盲盒/衣柜抽屉）
├── app-pro/
│   ├── Cargo.toml                     # 依赖 hanbao-desktop-lib(pet-window) + hanbao-pet-game
│   ├── build.rs
│   ├── tauri.pro.conf.json            # 正式版/Steam 版配置（frontendDist 指向构建产物）
│   └── src/
│       ├── main.rs                    # 调用 hanbao_desktop_lib::run_with_extension(HanbaoProExt)
│       ├── plugin.rs                  # 注册 plugin:hanbao-pro 全部 pet_game_* 命令
│       └── extension.rs               # 实现 ProExtension（启动 input_counter + PetGameRuntime）
└── docs/
    ├── hanbao_skin_asset_pipeline_agent_guide.md
    └── hanbao_skin_fx_palette_sync.md
```

#### Step B2：私有仓 Rust 装配骨架

1. `hanbao-pro/Cargo.toml`：
   - 聚合 `vendor/hanbaodesktop/crates/hanbao-{core,platform,storage,modules}`、`vendor/hanbaodesktop/apps/desktop/src-tauri`、`crates/hanbao-pet-game`、`app-pro`。
   - 复用与开源仓一致的 `[profile.release]`（`lto = true`, `opt-level = "s"`, `strip = true`）。
2. `hanbao-pro/app-pro/src/main.rs`：

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod extension;
mod plugin;

fn main() {
    hanbao_desktop_lib::run_with_extension(extension::HanbaoProExtension::new());
}
```

3. `hanbao-pro/app-pro/src/extension.rs`：
   - `capabilities()` 返回 `ProCapabilities { has_pro_pet: true, has_pet_game: true, has_wardrobe: true }`（接入 `hanbao-license` 后按实际授权/Steam AppOwnership 动态返回）。
   - `configure_builder()` 挂载 `plugin::init()`（注册 `pet_game_get_state`、`pet_game_claim_offline`、`pet_game_open_chest`、`pet_game_equip_item`、`pet_game_unlock_item`）。
   - `on_setup()` 初始化 `Arc<PetGameRuntime>`、`app.manage(...)`，订阅 `state.bus.subscribe_activity()`，并调用 `hanbao_desktop_lib::start_input_counter_task(state.bus.clone(), cancel.clone())`。
   - `on_exit()` 取消 token 并调用 `runtime.flush_save()`。

#### Step B3：私有仓前端构建命令

在 `hanbao-pro` 根目录提供构建脚本（如 `scripts/build-pro.ps1`）：

1. 设置环境变量：`HANBAO_PRO_DIR=<hanbao-pro 绝对路径>`、`HANBAO_VARIANT=pro`。
2. 在 `vendor/hanbaodesktop/apps/desktop` 执行 `npx tsc --noEmit && npx vite build`（或针对 `frontend-pro` 额外跑一次 `tsconfig.pro.json` 类型检查）。
3. 在 `hanbao-pro/app-pro` 执行 `tauri build --config tauri.pro.conf.json`，生成包含闭源桌宠、养成与资产的正式发行包。

---

### Phase C：发布保护与后续里程碑衔接

1. **前端产物保护**：
   - 在 `hanbao-pro` 构建 Release 时，在 `vite.config.ts` 中对 `variant === "pro"` 关闭 sourcemap，并启用 `minify: "terser"`（去除注释与调试符号），必要时仅对 `frontend-pro/` 与 `burger-motion/` 启用轻量混淆，避免影响 WebView2 60fps 渲染帧率。
2. **授权与 Steamworks 边界**：
   - 商业发布接入 Steamworks 时，仅在 `crates/hanbao-license` 中集成 Steamworks SDK（验证 `BIsSubscribedApp` / DLC 拥有权），通过 `ProExtension::capabilities()` 统一向下游暴露状态；绝不把 Steam AppID 或校验逻辑写进公开仓。
3. **后续里程碑执行顺序**：
   - **里程碑 1（本指南）**：完成公开仓瘦身 + `hanbao-pro` 私有仓跑通（保持 `e38c1a5` 功能等价）。
   - **里程碑 2**：直接在 `hanbao-pro` 中按 `hanbao_skin_asset_pipeline_agent_guide.md` 落地 7 层纸娃娃架构、WebP 贴纸挂载与衣柜抽屉。
   - **里程碑 3**：直接在 `hanbao-pro/crates/hanbao-pet-game` 落地 Schema v3 数值重构与长期货币黑洞。

## 6. 验收测试矩阵与红线检查命令

### 6.1 公开仓 `hanbaodesktop` 验收

```powershell
# 1. Lite 变体 Rust + 前端验证
cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --no-default-features --features lite
cd apps/desktop; npm run build:vite:lite

# 2. Community 免费基础宠变体 Rust + 前端验证
cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml
cd apps/desktop; npm run build

# 3. 红线泄漏扫描（以下查询在公开仓内必须返回 0 命中）
rg "hanbao-pet-game|hanbao_pet_game|burger-motion|SPECIALTY_BURGER_PALETTES|lava_truffle|E:/个人网站" apps/ crates/ Cargo.toml
```

- **人工冒烟检查（`community` 变体）**：
  - 悬浮基础免费宠正常显示、支持呼吸/眨眼/视线跟随/拖拽与边缘吸附变灵动岛。
  - 环绕灵动岛（`orbit-ring`）与文件拖拽中转站功能完好。
  - 右键菜单仅显示基础控制与免费配色，无养成/盲盒 Tab，DevTools Console 零报错、零未注册 IPC 警告。

### 6.2 私有仓 `hanbao-pro` 验收

```powershell
# 1. 私有 Overlay 全量检查
cargo check --manifest-path app-pro/Cargo.toml

# 2. 注入 HANBAO_PRO_DIR 构建前端并打包 Pro 变体
$env:HANBAO_PRO_DIR = (Resolve-Path .).Path
$env:HANBAO_VARIANT = "pro"
npm --prefix vendor/hanbaodesktop/apps/desktop run build
cargo tauri build --config app-pro/tauri.pro.conf.json
```

- **人工冒烟检查（`pro` 变体）**：
  - `burger-motion` 完整物理动画、叠层形变、摇晃反馈、限定色板丝带与领口阴影同步与 `e38c1a5` 行为完全一致。
  - 养成状态、盲盒开启、装扮穿戴、Raw Input 计数与 `%APPDATA%\hanbao\pet_state.json` 原子存盘全部正常。
  - 退出应用后 `pet_state.json` 触发 `flush_save()`，重启后数据无丢失。

## 7. Git 历史与开源协议处理建议

- **Git 历史取舍**：公开仓现有提交（`c8e0816`～`e38c1a5`）仅包含早期 MVP 数值原型与预览图，并不包含 `burger-motion` 引擎、7 层纸娃娃或 Schema v3 商业数值。建议在公开仓直接通过一次常规重构提交（如 `refactor(arch): split open-core community pet boundary and extract pro extension hooks`）删除旧 `crates/hanbao-pet-game` 与色板预览图，**无需强行重写公开仓库 Git 历史**，避免破坏既有 Commit 引用与克隆体验。
- **开源协议建议**：将付费养成与高级美术资产迁出后，公开仓可保持当前 `PolyForm-Noncommercial-1.0.0`（防止他人直接拿灵动岛底座去套壳商用），或视后续社区推广意愿评估是否切换为 MIT / Apache-2.0；私有仓 `hanbao-pro` 始终保持闭源全版权所有（All Rights Reserved），且两端继续严守零 AGPL 依赖红线。

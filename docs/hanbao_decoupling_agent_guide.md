# Hanbao Desktop 架构解耦与双版本边界实施指南（Agent 执行手册）

> **适用仓库**：`LXWHX/hanbaodesktop`（Rust Workspace + Tauri 2 + Vanilla TypeScript + Vite 6）  
> **任务性质**：结构解耦与构建边界搭建（不改动现有业务逻辑，不新增游戏玩法）  
> **核心目标**：在同一 Monorepo 内建立 **Lite（轻量纯工具版）** 与 **Full（全量桌宠版）** 的编译期与运行时边界，为后续新增 `hanbao-pet-game`（养成/换装）和 `hanbao-social`（串门/组队）提供零侵入接入点。

## 1. 执行前必查清单（Pre-flight Inspection）

在修改任何代码之前，请先读取并核对以下文件，列出当前所有桌宠相关引用点，确认精确的模块名、结构体名与窗口 label：

1. `AGENTS.md`（严格遵守仓库已有编码约定、提交规范与目录约束）
2. 根 `Cargo.toml`（核对 workspace members 与统一依赖版本）
3. `crates/hanbao-core/`（核对 `AppConfig`、事件契约、`PetSignalCoordinator`）
4. `crates/hanbao-storage/`（核对 `%APPDATA%\hanbao\` 目录读写与 `HistoryDb` 表初始化逻辑）
5. `crates/hanbao-modules/`（核对模块注册、`CancellationToken` 生命周期与事件发布方式）
6. `apps/desktop/src-tauri/Cargo.toml` 与 `apps/desktop/src-tauri/tauri.conf.json`
7. `apps/desktop/src-tauri/src/{lib.rs,commands.rs,state.rs,tray.rs}`（核对 `ChannelBus`、窗口创建、`pet`/`pet-menu` 相关的全部 IPC 与托盘菜单项）
8. `apps/desktop/package.json`、`apps/desktop/vite.config.ts` 及 `apps/desktop/src/` 下各窗口目录（`pet`、`pet-menu`、`island`、`onboarding`、`taskbar-battery`、`shared`）

## 2. 四条不可违背的架构红线

| 编号 | 架构红线 | 具体约束 |
| :--- | :--- | :--- |
| R1 | **严格单向依赖** | `hanbao-core`、`hanbao-platform`、`hanbao-storage`、`hanbao-modules` 禁止依赖 `hanbao-pet-game` 或 `hanbao-social`。桌宠玩法层只能作为下游订阅者消费上游事件。 |
| R2 | **事件驱动解耦** | 效率模块（番茄钟、背词、健康提醒、AI Agent HUD、输入状态等）只向事件总线发布客观的领域事件，绝不直接调用桌宠数值或换装方法。 |
| R3 | **配置与存档隔离** | `config.json` 仅保留工具与系统偏好配置。桌宠玩法存档独立为 `%APPDATA%\hanbao\pet_state.json`（或 `history.db` 中独立命名的 `pet_*` 表），由 `hanbao-pet-game` 自行管理与初始化。 |
| R4 | **前端窗口零交叉引用** | `src/pet/`、`src/pet-menu/` 与 `src/island/`、`src/taskbar-battery/` 之间禁止互相直接 `import` 内部实现；跨窗口共享类型、IPC 封装与事件常量统一放在 `src/shared/`。 |

## 3. 分步实施规格

### Step 1：创建 `crates/hanbao-pet-game` 骨架 Crate 与 Cargo Feature

1. 在根 `Cargo.toml` 的 `[workspace].members` 中新增 `crates/hanbao-pet-game`，并在 `[workspace.dependencies]` 中声明本地路径依赖。
2. 创建 `crates/hanbao-pet-game/` 最小骨架：
   - `Cargo.toml`：仅依赖 `hanbao-core`、`serde`、`serde_json`、`tokio`、`tracing` 等 workspace 已有依赖；**严禁引入 AGPL 协议依赖**，优先 MIT / Apache-2.0 / BSD。
   - `src/lib.rs`：导出占位结构 `PetGameRuntime`（接收 `ChannelBus` / 领域事件流与数据目录路径，提供 `start(cancel_token)` 生命周期方法）与空实现，保证编译通过。
   - `src/schema.rs`：预留 `PetSaveState` 版本化结构（包含 `schema_version: u32`），后续由玩法开发阶段填充。
3. 在 `apps/desktop/src-tauri/Cargo.toml` 中配置 Cargo Feature Flags：

```toml
[features]
default = ["full"]
lite = []
full = ["pet-window", "pet-game"]
pet-window = []
pet-game = ["dep:hanbao-pet-game"]

[dependencies]
hanbao-pet-game = { workspace = true, optional = true }
```

### Step 2：在 `hanbao-core` 中定义统一的下游活动事件契约

1. 检查 `hanbao-core` 与 `apps/desktop/src-tauri/src/lib.rs` 中现有的事件总线（`ChannelBus`）机制。
2. 在 `hanbao-core` 中新增（或扩展）纯事实性的 `ActivityEvent` 枚举，供所有下游订阅者（包括未来 `hanbao-pet-game`、`hanbao-social` 或统计面板）消费：
   - `PomodoroCompleted { duration_secs: u64 }`
   - `WordBatchCompleted { count: u32 }`
   - `HealthCheckIn { kind: String }`
   - `AgentTaskCompleted { agent: String }`
   - `InputActivitySummary { key_count: u32, click_count: u32, window_secs: u64 }`
3. 在对应效率模块（`pomodoro-focus`、`word-cards`、`health-reminder`、`ai-agent-hud` 等）的关键完成节点发布上述事件。要求：**上游发布代码不包含任何 `#[cfg(feature = "pet-game")]` 分支**，即使没有订阅者也能零开销丢弃。

### Step 3：隔离 Tauri 宿主层的桌宠窗口、托盘项与 IPC 命令

1. **拆分 IPC 命令**：
   - 将 `apps/desktop/src-tauri/src/commands.rs` 中仅服务于悬浮桌宠窗口（`pet` / `pet-menu`）和桌宠外观/姿态控制的命令抽离至独立文件 `apps/desktop/src-tauri/src/pet_commands.rs`。
   - 为 `pet_commands.rs` 加上 `#[cfg(feature = "pet-window")]` 门控；未来新增养成/换装命令放在 `pet_game_commands.rs` 并用 `#[cfg(feature = "pet-game")]` 门控。
   - 在 `lib.rs` 的 `tauri::generate_handler![...]` 注册处，按 feature 分离基础命令集与桌宠命令集（或通过辅助函数/宏拼接），避免 `lite` 模式出现未定义符号或死命令。
2. **收口桌宠窗口宿主逻辑**：
   - 新建 `apps/desktop/src-tauri/src/pet_host.rs`（仅在 `#[cfg(feature = "pet-window")]` 编译），集中管理 `pet` 与 `pet-menu` 窗口的初始化、Win32 No-Activate / 边缘吸附联动以及销毁逻辑。
   - `lite` 模式下提供空操作的 stub 或直接跳过 `pet_host` 初始化，确保不会创建隐藏的 `pet` WebView 窗口占用内存。
3. **清理托盘菜单与引导页**：
   - 在 `tray.rs` 中，对「显示/隐藏桌宠」「双形态切换」「桌宠模式（Orbit / Hover / Off）」等菜单项加上 `#[cfg(feature = "pet-window")]` 门控，避免 `lite` 模式下出现点击无效的菜单项。
   - 暴露一个只读命令或前端编译期常量（如 `get_app_capabilities()` 返回 `{ has_pet_window: bool, has_pet_game: bool }`），让 `island` 设置页和 `onboarding` 引导页自动隐藏桌宠专属配置卡片与步骤。

### Step 4：前端 Vite 多入口与 Tauri 双构建配置

1. **Vite 按版本裁剪入口（`apps/desktop/vite.config.ts`）**：
   - 读取环境变量 `HANBAO_VARIANT`（默认 `full`，可选 `lite`）。
   - `full` 模式：保留全部多页入口（`island`、`onboarding`、`taskbar-battery`、`pet`、`pet-menu`）及 `BURGER_MOTION_SRC` 注入。
   - `lite` 模式：仅打包 `island`、`onboarding`、`taskbar-battery`，跳过 `pet`、`pet-menu` 及 `BURGER_MOTION_SRC` 读取，确保前端产物零桌宠脚本残留。
   - 通过 `define: { __HANBAO_VARIANT__: JSON.stringify(variant) }` 注入前端编译期常量，方便设置页与引导页做死代码消除（Tree-shaking）。
2. **新增 Lite 覆盖配置（`apps/desktop/src-tauri/tauri.lite.conf.json`）**：
   - 使用 Tauri 2 的 `--config` 合并覆盖机制，仅覆写差异字段：
     - `productName`（例如 `"Hanbao Island"` 或 `"Hanbao Lite"`）
     - `identifier`（与 Full 版区分或按需保持独立）
     - `app.windows`（移除 `pet` 与 `pet-menu` 窗口声明）
     - `build.beforeBuildCommand`（注入 `HANBAO_VARIANT=lite`）
3. **更新 `apps/desktop/package.json` 脚本**：
   - `dev:full` / `dev:lite`
   - `build:full`（`tauri build`）
   - `build:lite`（`HANBAO_VARIANT=lite tauri build --config src-tauri/tauri.lite.conf.json -- --no-default-features --features lite`）
   - 若涉及 Windows PowerShell 环境变量语法，请使用跨平台方式或明确兼容 Windows 的写法。

## 4. 非目标项（Out of Scope）

执行本次解耦任务时，请**不要**做以下改动：

- 不要实现具体的养成数值公式、商店 UI、纸娃娃换装逻辑或联机网络代码。
- 不要修改 `hanbao-platform` 中已验证稳定的 Win32 No-Activate、全屏守护、OLED 位移和混合 DPI 底层实现。
- 不要引入 React / Vue 等前端框架，保持纯 Vanilla TypeScript。
- 不要破坏现有 `%APPDATA%\hanbao\config.json` 与 `history.db` 的向后兼容性。

## 5. 验证与验收标准（Verification Checklist）

完成所有修改后，按顺序执行以下检查并在最终报告中附带结果：

1. **Rust 编译矩阵检查（零错误、零新增警告）**：
   - `cargo check --workspace`
   - `cargo check -p hanbao-desktop --no-default-features --features lite`
   - `cargo check -p hanbao-desktop --features full`
   - `cargo test --workspace`
2. **前端构建产物校验**：
   - 执行 Lite 模式前端构建，检查 `apps/desktop/dist/` 目录中不包含 `pet`、`pet-menu` 页面及汉堡动画脚本。
   - 执行 Full 模式前端构建，确认所有原有窗口入口完整。
3. **依赖方向审计**：
   - 检查 `crates/hanbao-{core,platform,storage,modules}/Cargo.toml`，确认没有任何一个核心 Crate 依赖了 `hanbao-pet-game`。
   - 检查 `apps/desktop/src/island/` 与 `src/taskbar-battery/`，确认没有直接 import `src/pet/` 或 `src/pet-menu/`。
4. **运行时冒烟验证**：
   - **Lite 模式**：启动后仅显示灵动岛（及已开启的任务栏电量）；系统托盘无桌宠相关无效菜单；`onboarding` 与设置面板自动隐藏桌宠选项；现有模块（如 `sysinfo`、`pomodoro-focus`、`clipboard-shelf`）热启停正常。
   - **Full 模式**：悬浮桌宠 ⇄ 灵动岛双形态切换、右键菜单、8 套配色与所有既有交互与解耦前 100% 一致，无功能回归。

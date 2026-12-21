# AGENTS.md — 汉堡桌宠（Hanbao Desktop）

面向在本仓库工作的 AI 编程代理的操作指南。内容基于当前代码实态与架构规划提炼；若代码与历史规划文档（`docs/design.md` 或早先的 `implementation_plan.md`）存在差异，**以当前代码为准**。

---

## 1. 项目定位与技术栈

- **定位**：Windows 桌面端「悬浮桌宠 ⇄ 屏幕边缘灵动岛」双形态个人效率助手。
- **后端**：Rust Workspace + **Tauri 2** + `windows` crate (`0.58`) 原生 Win32/WinRT API。
- **前端**：WebView2 + Vite 6 + TypeScript（Vanilla TS，无前端重框架），三窗口多入口（`pet` / `island` / `onboarding`）。
- **动画单一事实源（SSoT）**：外部目录 `E:\个人网站\personal_icon\burger-motion\src`（20 个 vanilla JS 文件）。

---

## 2. 不可违背的红线

1. **禁止复制或分叉 `burger-motion`**：
   - `apps/desktop/vite.config.ts` 中的 `burgerMotionPlugin` 在 `vite dev` 阶段直接映射 `/burger-motion/src`，在 `vite build` 阶段将其复制到 `dist/burger-motion/src`。
   - `apps/desktop/src/shared/burger-loader.ts` 中的 `BURGER_SCRIPT_ORDER` 定义了严格的 20 个脚本加载顺序。禁止把 `burger-motion` 源码拷贝进本仓库提交。
2. **开源协议合规（GPL 隔离）**：
   - `xiaotang-daozai` 为 **MIT**；`HaloBattery` 仅在 `<= v1.18.x` 为 **MIT**（此前移植的 MIT 代码仍合规，见 [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt)），自 `v2.0.0` 起已变更为 **GPLv3**。
   - `BatteryHub`（GPLv3）与 `HaloBattery`（`>= v2.0.0`，GPLv3）已从 `参考功能/` 中移除，**严禁直接复制其源码或照搬实现**；后续硬件电量与系统能力须使用 Windows 原生 API（PnP/BLE/GATT）或 MIT 兼容设计。新增外部参考必须在 `THIRD_PARTY_NOTICES.txt` 补齐声明。
3. **无多余 C/外部重依赖**：
   - SQLite 通过 `crates/hanbao-storage/src/sqlite.rs` 动态加载 Windows 系统自带的 `winsqlite3.dll`，不要引入 `rusqlite` / `libsqlite3-sys`。
   - 网络请求使用 `crates/hanbao-modules/src/winhttp.rs`（WinHTTP），不要引入 `reqwest` / OpenSSL。
4. **未开启的模块必须零开销**：
   - 所有功能模块必须实现 `Module` trait 并通过 `ModuleRegistry`（`CancellationToken`）热启停；关闭时立即取消后台任务并清理缓存/心情信号。

---

## 3. 仓库结构与当前实现进度

```text
Cargo.toml                          # Rust workspace (resolver = "2", release opt-level = "s" + LTO)
THIRD_PARTY_NOTICES.txt             # MIT 参考项目声明
docs/design.md                      # 早期调研与生态地图（仅作背景参考）
crates/
  hanbao-core/                      # 领域模型、配置 schema、事件契约、心情仲裁器
    src/config.rs                   # AppConfig / AppRuntimeState / ALLOWED_PALETTES (8色) / IslandLayoutMode
    src/events.rs                   # AppSnapshot / AppEventEnvelope / AppEvent / 各模块 DTO
    src/pet_map.rs                  # PetStateMapper (CPU 迟滞) & PetSignalCoordinator (多信号优先级仲裁)
  hanbao-storage/                   # %APPDATA%\hanbao\ 持久化
    src/lib.rs                      # config.json / state.json 原子写（临时文件 + sync_all + fs::rename）
    src/sqlite.rs                   # HistoryDb (winsqlite3.dll): 剪贴板、文件暂存架、专注统计、电量历史
  hanbao-modules/                   # 可热插拔模块系统
    src/registry.rs                 # Module trait, ModuleContext, ModuleRegistry, placeholder_manifests
    src/winhttp.rs                  # 轻量 WinHTTP 客户端
    src/sysinfo_mod.rs              # [Phase 0 · 默认开启] CPU/内存采样 (2s) -> sysinfo 卡片 & pet_map
    src/wireless_battery_mod.rs     # [Phase 1 · 已实现] 本机/无线设备电量 + 续航估算 + SQLite 历史
    src/media_smtc_mod.rs           # [Phase 1 · 已实现] Windows SMTC 媒体控制 + 封面 + LRC 歌词解析
    src/weather_mod.rs              # [Phase 1 · 已实现] 实时天气与预报 + 磁盘缓存
    src/clipboard_shelf_mod.rs      # [Phase 1 · 已实现] 剪贴板监听 (文本/PNG图片) + 文件暂存架
    src/pomodoro_focus_mod.rs       # [Phase 1 · 已实现] 番茄钟 / 喝水 / 久坐提醒 + 专注统计
  hanbao-platform/                  # Win32 窗口与系统钩子 (windows 0.58)
    src/pet_window.rs               # 悬浮窗样式、物理像素多屏 DPI 换算、四边吸附区与胶囊/展开区计算
    src/island_window.rs            # 灵动岛样式、SetWinEventHook(EVENT_SYSTEM_FOREGROUND) 失焦自动收起、输入法焦点切换
    src/global_hotkey.rs            # 全局快捷键 (默认 Alt+Space) 与 shell_open_path
apps/desktop/
  vite.config.ts                    # 三窗口 Rollup 入口 + burger-motion 插件 (port 1420)
  src/shared/                       # types.ts, burger-loader.ts, theme.ts, nasa-punk.css, icons.ts
  src/pet/                          # 透明悬浮汉堡窗 (burger-host.ts: 拖拽、rAF 静置降频、隐藏/停靠时 setPaused)
  src/island/                       # 灵动岛窗 (capsule ⇄ single/grid 卡片面板 + 文件拖放暂存)
  src/onboarding/                   # 新手引导（已收口为 3 步）& 设置与模块中心（共用窗口）
  src-tauri/
    tauri.conf.json                 # pet 默认隐藏待 pet_ready 展示；island/onboarding 由后端代码管理
    src/lib.rs                      # 注册模块、Tauri commands、托盘、前景钩子、快捷键
    src/state.rs                    # AppState, ChannelBus, 拖拽循环, 四边停靠/展开/收起/共存模式状态机
    src/commands.rs                 # 前端调用的 #[tauri::command] 集合
    src/tray.rs                     # 系统托盘菜单
```

> **与早期 `implementation_plan.md` 的关键演进差异**：
> - **Phase 1 已落地**：除 Phase 0 骨架和 `sysinfo` 外，`wireless-battery`、`media-smtc`、`weather`、`clipboard-shelf`、`pomodoro-focus` 及 `HistoryDb` (SQLite) 均已实现；`ai-agent-hud` 处于 `coming_soon: true`（Phase 2 占位）。
> - **新手引导已改为 3 步**：`onboarding.ts` 与 `state.rs` (`step.clamp(1, 3)`) 均为 3 步引导流程，完成后同一窗口作为「设置与模块中心」复用。
> - **四边灵动岛与双模式**：`island` 支持 `Top / Bottom / Left / Right` 四边停靠、`single / grid` 布局及 `coexistence_mode`（悬浮宠与边缘岛共存或单形态切换）。
> - **悬浮宠窗口裁剪**：当前在 `lib.rs` / `state.rs` 中显式调用 `clear_pet_region(hwnd)`，使用整窗透明而非 `SetWindowRgn` 1-bit 裁剪，避免轮廓边缘锯齿。

---

## 4. 关键工程不变量（修改前必读）

1. **禁止在托盘回调或同步命令中同步创建 WebView2 窗口**：
   - 在 Windows Tauri 2 中，`WebviewWindowBuilder::build()` 若在托盘事件或同步 command 内调用会死锁。
   - 保持 `island` 与 `onboarding` 在 `.setup()` 中预创建并默认隐藏，关闭事件统一拦截 `CloseRequested` 并 `prevent_close()` + `hide()`；若必须在运行时懒创建，务必放进 `tauri::async_runtime::spawn`（见 `state.rs`）。
2. **非抢占焦点原则（No-Activate）**：
   - `pet` 与 `island` 窗口通过子类化拦截 `WM_MOUSEACTIVATE -> MA_NOACTIVATE` 并设置 `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`。
   - 仅当用户在 `island` 内的输入框（如天气城市、剪贴板搜索）打字时，前端调用 `set_island_input_active(true)` 临时允许激活；收起或失焦时必须恢复 `false`。
3. **多显示器与混合 DPI 坐标**：
   - Win32 定位、拖出屏幕边缘吸附检测与停靠胶囊计算必须使用基于 `MonitorWorkArea` 和 `GetDpiForWindow` / `GetDpiForMonitor` 的**物理像素**接口（如 `move_pet_window_physical_noactivate`、`compute_docked_island_physical_rect`），避免跨不同缩放比显示器时漂移。
4. **单向事件流与状态单一仲裁**：
   - Rust 后端通过 `ChannelBus`（`tauri::ipc::Channel<AppEventEnvelope>`，递增 `seq`）向各窗口推送状态；前端初始化先调 `subscribe_events` 获取 `AppSnapshot` 并建立订阅。
   - 各模块不得各自乱发长期基础心情，必须经 `ModuleContext` 喂给 `PetSignalCoordinator`（优先级：`focus_active` > `cpu_working` > `media_playing` > `low_battery` > `idle`）；一次性反馈使用 `trigger_transient_mood`。
5. **前端样式与 `pip` 映射**：
   - `island` 和 `onboarding` 统一使用 `apps/desktop/src/shared/nasa-punk.css` 与 `theme.ts`（支持 `light` / `console` 双主题，随 8 套汉堡配色动态注入 CSS 变量）。
   - `PetForm::Pip` 在前端 `burger-host.ts` 中映射为 `bot.setForm("replica")`。
6. **每次代码改动后必须重新打包 `.exe`**：
   - 任何前端或后端代码改动完成后，必须执行打包流程更新桌面端可执行文件（`apps/desktop` 下 `npm run tauri build`，生成最新的 `target/release/hanbao-desktop.exe` 及安装包）。
7. **双形态（灵动岛 ⇄ 汉堡悬浮窗）功能对齐**：
   - 所有面向用户的状态提醒与交互（特别是 `ai-agent-hud` 的待审批确认框、待选择、进行中、任务完成/异常提醒，以及健康、番茄钟、低电量等模块提醒），必须同时在 `apps/desktop/src/island/island.ts` 与 `apps/desktop/src/pet/burger-host.ts` 保持语义、优先级与状态同步对齐，禁止只改单一形态。
8. **新增桌宠配色/皮肤必须同步全套 UI 与飘带配色、粒子特效及领子阴影**：
   - 任何新增或修改汉堡配色（包括基础配色 `PaletteId` 与养成限定皮肤 `SpecialtyPaletteId`），必须同步补齐 `apps/desktop/src/shared/theme.ts` 中的 `SKIN_TOKENS`（含 `ribbon` 三色渐变飘带、`light*` / `dark*` 双主题 UI 强调色）及 `SPECIALTY_PALETTE_COLORS` / `PALETTES`，确保 `pet`、`island`、`onboarding`、`pet-menu`、`taskbar-battery` 五个窗口通过 `resolveEffectivePalette` + `applyBurgerTheme` 同步响应 `pet_palette_changed` 与 `pet-game:state-changed`。
   - 若为限定皮肤（`SpecialtyPaletteId`），还必须同步补齐 `apps/desktop/src/pet/index.html`（`#stage[data-palette="..."] #bot` CSS 变量）以及 `apps/desktop/src/shared/burger-loader.ts` 中的 `SPECIALTY_BURGER_PALETTES`（在 `loadBurgerRuntime()` 后注入 `window.BURGER_TABLES.PALETTES`），并在 `burger-host.ts` / `onboarding.ts` 中通过 `bot.setPalette(resolveEffectivePalette(...))` 同步更新 `burger-motion` 的动画随机飘带、叠加点位与粒子特效配色（详见 [docs/hanbao_skin_fx_palette_sync.md](docs/hanbao_skin_fx_palette_sync.md)）。
   - 领子接触阴影（`svg ellipse[id^="contactShadow"]`）由 `applyBurgerTheme` 根据领子色（`lettuce`）相对亮度自动计算 `--collar-shadow-alpha`，亮色领子自动降低黑度，避免发脏。

---

## 5. 新增模块标准流程

新增可配置功能模块时按以下 4 步保持一致性：
1. **契约定义**：在 `crates/hanbao-core/src/events.rs` 添加 Payload DTO 并从 `lib.rs` 导出；同步更新 `apps/desktop/src/shared/types.ts`。
2. **模块实现与生命周期**：在 `crates/hanbao-modules/src/` 实现 `Module` trait（严格监听 `cancel.cancelled()` 退出），在 `lib.rs` 导出，并在 `apps/desktop/src-tauri/src/lib.rs` 注册；若禁用需重置宠物信号或附加状态，补充到 `ModuleRegistry::disable`（`registry.rs`）。
3. **命令暴露**：如需前端交互操作，在 `apps/desktop/src-tauri/src/commands.rs` 添加 `#[tauri::command]` 并加入 `tauri::generate_handler![]`。
4. **前端渲染**：在 `apps/desktop/src/island/island.ts` 接入胶囊摘要芯片与卡片/分页视图，遵守 NASApunk 样式规范并在使用 `<input>` 时调用 `set_island_input_active`。

---

## 6. 常用构建与测试命令

- **Rust 全 workspace 单元测试**（涵盖 `hanbao-core` / `hanbao-modules` / `hanbao-platform` / `hanbao-storage`）：
  ```powershell
  cargo test --workspace
  ```
- **前端类型检查与构建**：
  ```powershell
  Set-Location apps/desktop
  npm run build
  ```
  > 注：`vite build` 会读取并复制外部路径 `E:\个人网站\personal_icon\burger-motion\src`；若在受限沙箱中运行，`tsc --noEmit` 可正常执行，但 `vite build` 的 `writeBundle` 拷贝步骤需要对该外部目录的读取权限。
- **桌面端开发调试 / 打包**（每次改动后必执行打包）：
  ```powershell
  Set-Location apps/desktop
  npm run tauri dev
  npm run tauri build
  ```
  > 产物位置：`target/release/hanbao-desktop.exe` 与 `target/release/bundle/nsis/`。

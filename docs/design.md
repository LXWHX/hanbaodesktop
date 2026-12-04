# 汉堡桌宠（hanbao）：选型、生态地图与 Phase 0 方案

> 设计阶段，尚未写代码。星标数 / 语言取自 2026-11-30 的 GitHub API。
> 已定：**Windows only、Tauri 2 起步（后续再迁原生）、Phase 0 做垂直切片。**

## Context

- 工作目录 `E:\个人网站\hanbaodesktop` 目前只有 `参考功能/`：`xiaotang-daozai`（岛仔，Rust + egui，2,187★）与 `BatteryHub` / `HaloBattery`（无线设备电量）。
- 动画已完成：`E:\个人网站\personal_icon\burger-motion` —— 10 个 vanilla JS 文件、4,993 行，零依赖零构建；运行时用 `document.createElementNS` 增删 SVG 节点（`character.js:320` 用 `innerHTML` 建骨架），带 `feGaussianBlur` / `clipPath` 滤镜；39 个状态 + base/temp/force 三层调度；形态 morph 四档 `full / orb / dot / pip`，1.05 s、双向可倒放（`MORPH-RETURN.md`）。
- 目标：桌宠 ⇄ 顶部岛双形态工具箱，先小而完整，再扩功能、换装、养成。

## 0. 结论

1. **栈：Tauri 2（Rust 核心 + WebView2 前端，动画原样复用）；原生渲染作为 Phase 4 的迁移项，不是首版。** 前端只画和交互；Rust 负责采样、蓝牙/HID、Agent 钩子、窗口、托盘。跨语言边界是**事件级**（每秒几次到几十次、几十字节），帧级动画全在前端本地，性能不受影响。
2. **窗口：双窗 + `pip` 交接**（Plan agent 结论，优于单窗动画 bounds）。宠物窗尺寸恒定、自由移动；岛窗惰性创建、终尺寸出现。`pip` 形态（0.25 缩放、去五官、只剩圆点 + 领环）天生是交接令牌：两窗在交接帧画同一个圆点，所以缝隙看不见。
3. **状态：Rust 单一事实源，但优先级仲裁仍归 `scheduler.js`。** Rust 每次只发一条语义意图，避免两套状态机打架。
4. **Agent 联动：按"先对齐、再补强"处理。** 岛仔已有 19 家额度监控 + Codex 审批，并不是空白；它缺的是实时过程状态（思考/工具/子 Agent）、多 Agent 并行、对话。这块列为 Phase 2 的加分项，不作为唯一卖点。
5. **首版验收线**：启动 <1.5 s，静置 CPU <1%，私有内存 <180 MB，不抢焦点，轮廓外 10 px 点击穿透，morph 60 fps 无闪。

## 1. 生态地图

### 1.1 桌宠引擎 / 成品

| 项目 | ★ | 语言 / 框架 | 可借鉴 |
|---|---|---|---|
| `ayangweb/BongoCat` | 25.0k | Rust（GPUI + D3D11/Metal 原生 overlay + Live2D；插件=独立进程+JSON） | 原生桌宠的工程范本；`docs/adr/0001..0003` 记录了从 Tauri/Vue 迁到单一 Rust 的理由 |
| `LorisYounger/VPet` | 7.3k | C# / WPF | 养成数值模型、MOD SDK、Steam 发布 |
| `shinyflvre/Mate-Engine` | 4.0k | C# / Unity | DesktopMate 开源替代，VRM 3D 模型 |
| `SlimeBoyOwO/LingChat` | 2.5k | Rust | 桌宠 + AI 对话 + 日程 + 情感 |
| `isHarryh/Ark-Pets` | 1.2k | Java | 角色包、互动、托盘 |
| `Adrianotiger/desktopPet` | 1.2k | C# | eSheep 复刻，经典精灵桌宠 |
| `MidraLab/uDesktopMascot` | 0.36k | C# / Unity | 轻量开源桌宠框架 |
| `mattn/gopher` | 0.28k | Go | 极简 Windows 桌宠 |
| `pixelomer/Shijima-Qt` | 0.20k | C++ | Shimeji 行为引擎 |
| `CluelessCatBurger/wl_shimeji` | 0.22k | C | Wayland 桌宠实现 |
| `TSKI433/hime-display` | 0.26k | JS | Live2D/Spine/MMD/VRoid 通用展示 |
| `smresponsibilities/diypets` | ~0 | Rust | 自称 ~7.8 MB RAM 的桌宠引擎（原生内存基准） |

### 1.2 感知 AI Agent 的桌宠（你的设想所在品类）

| 项目 | ★ | 语言 / 框架 | 可借鉴 |
|---|---|---|---|
| `rullerzhou-afk/clawd-on-desk` | 6.8k | Electron / JS | 该品类标杆：hooks+日志驱动 12 态、权限气泡+全局快捷键、HUD/额度环、Telegram/飞书远程审批、主题包 |
| `moeru-ai/airi` | 51.9k | TypeScript（Vue + Tauri） | 自托管 AI 伴侣、Live2D/VRM、长期记忆 |
| `OpenPetsHQ/openpets` | 1.4k | Electron / TS | 桌宠平台化：插件 SDK + coding-agent 集成 |
| `jofizcd/Soul-of-Waifu` | 1.5k | Python | Live2D 角色扮演 |
| `morettt/my-neuro` | 1.5k | JavaScript | Live2D + 语音 |
| `Chingyim/Clack-Clack` | 0.55k | JS/TS 类 | 键鼠同步行为设计 |
| `Bai-Cute/big-blue-fish-desktop-pet` | 0.41k | C# | 内置 4B 本地模型 + 环境感知 |
| `ntd4996/agentpet` | 0.41k | Swift | 监控 Claude Code / Codex / Cursor |
| `Wunsch2048/codex-bailong-desktop-pet` | 0.39k | Python | 气泡 + Codex 额度 |
| `rainnoon/oc-claw` | 0.37k | Rust | 监控 coding agents 的 Rust 实现 |
| `jihe520/Agentic-Desktop-Pet` | 0.35k | Python | LLM + 记忆 + 情感 + RPG |
| `Sutera-Diffusus/dsh-whale-musume` | 0.23k | JavaScript | 按工具类型换姿态、成就/小游戏/存档 |
| `Charonyuu/grokbot-office` | 11 | JavaScript | 多 bot 的 3D 办公室场景 |
| `ChanceYu/CoPet` | 43 | Rust + Tauri | 最贴近本项目的架构 |

### 1.3 工具箱 / 岛 / 组件

| 项目 | ★ | 语言 / 框架 | 可借鉴 |
|---|---|---|---|
| `Renly1994/xiaotang-daozai` | 2.2k | Rust / egui | 主参考：单透明画布、`SetWindowRgn`+`NCHITTEST`、亚克力、QuickJS 插件 |
| `glzr-io/zebar` | 3.1k | Rust + Tauri | widget/taskbar 运行时 + 生态 |
| `Tianyu199509/DeskBox` | 10k | C# / WinUI 3 | 桌面整理 + 小组件 |
| `unchihugo/FluentFlyout` | 5.0k | C# | Win11 媒体/HUD flyout |
| `microsoft/PowerToys` | 141k | C | Run / 置顶 / OCR / 批量重命名等模块 |
| `jarrodwatts/claude-hud` | 29k | JavaScript | 上下文/工具/agent HUD |
| `steipete/CodexBar` | 23k | Swift | 多 Agent 额度与用量 |
| `getagentseal/codeburn` | 12k | TypeScript | 37 种工具 token/成本追踪 |
| `farion1231/cc-switch` | 158k | Rust | 多 AI 账号/配置切换 |
| `NanmiCoder/cc-haha` | 15.7k | TypeScript | Claude Code 桌面工作台 |
| `ersinkoc/phonebox` | 9.1k | JavaScript | 旧安卓机当桌面控制面板（可联动） |

### 1.4 无线设备电量

| 项目 | ★ | 语言 / 框架 | 可借鉴 |
|---|---|---|---|
| `HeyOkay/HaloBattery` | 902 | Python + C# WinUI 3 | 托盘电量环、续航估算、115 个 provider |
| `ekmope/BatteryHub` | 5（fork；原 `krisgfx9/Wireless-Device-Battery-Monitor`） | C++ / Win32 | 任务栏电量、136 驱动、24h/7d/30d 历史 |
| `SpriteOvO/AirPodsDesktop` | 4.0k | C++ | AirPods L/R/盒电量 |
| `muedsa/BluetoothLEBatteryMonitor` | 215 | C# | 已归档的 BLE 电量参考 |
| `exelban/stats` | 43.8k | Swift | macOS 菜单栏监听范式 |

### 1.5 可直接抄的骨架

- 透明/穿透/不抢焦点：岛仔 `src/native.rs`（`WS_EX_TOOLWINDOW|NOACTIVATE|TOPMOST`、形状区域、区域外穿透、`EVENT_SYSTEM_FOREGROUND` 收起）。
- 单窗口装多页面：岛仔 `src/app.rs`（960×378 画布）+ 60/30/20/10 fps 分档（`app.rs:3068`）。
- 插件隔离：BongoCat 独立进程 + JSON 协议；岛仔 QuickJS/wasmi 沙箱。
- Agent 交互：clawd-on-desk 的 hooks + 权限气泡 + 远程审批。

## 2. 岛仔已有 vs 没做

**已有（不重复造）**：顶部/侧边停靠、5 皮肤 + Win11 亚克力、遮挡避让、OLED 位移、录屏隐藏、微信/QQ/企微/飞书/钉钉未读、Toast、HUD、SMTC 媒体 + 多播放器歌词、CalDAV/EAS/飞书/钉钉/企微/iCloud 日历（只读）、农历、待办、番茄钟/喝水/久坐、世界时钟、IMAP 邮件 + 验证码、文件暂存架、文本剪贴板 30 条、天气、系统性能（CPU/GPU/内存/磁盘/网络/温度/曲线）、蓝牙/BLE/2.4G/AirPods 电量、19 家 AI 额度、Codex 任务审批、插件市场 + QuickJS SDK、托盘/自启/诊断/更新。

| # | 缺口 | 岛仔现状 | 价值 | 成本 | 阶段 |
|---|---|---|---|---|---|
| 1 | Agent 实时过程状态（思考/工具/子 Agent/多会话） | 有额度 + Codex 审批；宠物 10 态封闭，无对话/流式/工具事件 | 中高（加分项） | 中 | 2 |
| 2 | 剪贴板图片/文件 + 富预览 + 搜索 | 只有文本 30 条，暂存架孤立 | 高 | 中 | 1 |
| 3 | 命令面板 / 启动器 / 文件搜索 | 无 | 高 | 低 | 2 |
| 4 | 截屏 OCR / 翻译 / 贴图钉屏 | 无 | 中高 | 中 | 2 |
| 5 | 通知历史 + 勿扰聚合 + 跨设备 | 只读 Toast | 中 | 中 | 2 |
| 6 | 专注 / 应用使用统计 | 只有倒计时 | 中 | 低 | 1 |
| 7 | 电量历史 + 续航估算 | 只有实时值 | 中 | 低 | 1 |
| 8 | 窗口置顶/贴边/透明度 | 无 | 中 | 低 | 2 |
| 9 | 手机联动 | 无 | 中 | 高 | 3 |
| 10 | 换装 / 养成 / 小游戏 | 只有 12 张表情 PNG | 差异化 | 高 | 3 |
| 11 | 跨平台 / ARM64 | Windows x64 only | 高成本 | 高 | 5 |

## 3. 选型（问题 3）

| 维度 | A. Tauri 2 | B. 纯 Rust 原生 | C. Electron |
|---|---|---|---|
| 复用 5k 行动画 | **≈0**（加 200–300 行 host adapter） | 4–8 周重写 | ≈0 |
| 空闲内存 | 约 90–160 MB（WebView2 3–4 进程，估算） | 25–50 MB（另有项目声称 7.8 MB） | 150–250 MB |
| 安装包 | NSIS 4–8 MB（Win11 自带 WebView2；离线内置 +约 130 MB） | 6–15 MB | 80–120 MB |
| 透明/穿透 | 窗口配置 + windows-rs 塑形 | 最强（岛仔已验证） | Chromium 成熟 |
| 事件 IPC | 0.1–0.5 ms/次，<10 次/秒无感 | 进程内 | 同左 |
| 将来迁原生 | **冻结 API + `snapshot()` 契约即可换渲染器** | — | 全量重写 |

- **B 的硬伤在资产形态**：`resvg/usvg` 只吃静态树；`feGaussianBlur`、`clipPath` 能解析，但没有运行时增删节点；每帧重建在 320 px 下约 2–10 ms 且大量分配；`vello` 不支持 SVG filter；给 5k 行写 DOM shim 不现实。唯一现实路径是"只移植数据与几何"（`tables.js`+`scheduler.js`+`pose.js`+`math.js` ≈1.6k 行），重写 `_render` 与 rigs（≈2.8k 行）。
- **决定的边界**：`packages/burger-runtime` 作为带版本的 vendored 包，源码只回 `burger-motion` 改；host 只能通过公开 API（`setMood/play/say/work/setForm/on`）+ `snapshot()` JSON 驱动。这条缝让"先 1 后 2"变成换渲染器，而不是换架构。
- **待验证（不要当已知）**：Tauri 2 透明窗在 Windows 的逐像素质量与 `WS_EX_LAYERED` 冲突；WebView2 是否 GPU 光栅高斯模糊；单/双 webview 实测内存；Win10 LTSC 缺 WebView2 的离线策略；`set_focusable` 是否在 2.x 公开。
- 环境（本机已查）：Node 24.14 ✓、WebView2 158 ✓；**Rust / MSVC Build Tools 未安装** → `winget install Rustlang.Rustup` + VS 2022 Build Tools（VC Tools + Win SDK），target `x86_64-pc-windows-msvc`。Tauri 生态在活跃维护（wry 0.58.2 / window-vibrancy 0.8.1，2026-11）。

## 4. 架构

```
hanbao/
├─ Cargo.toml                 # workspace
├─ apps/desktop/              # Tauri: src-tauri/{main,commands,tray,windows/{pet,island}}
│  └─ ui/{pet,island,settings}/index.html
├─ packages/burger-runtime/   # 原样 10 个 JS + host.js（唯一胶水）
├─ crates/hanbao-core/        # PetModel、pet_map.rs、事件类型
├─ crates/hanbao-platform/    # windows-rs：区域/拖拽/置顶/多屏
├─ crates/hanbao-collectors/  # Source trait：sysinfo / agent 日志 / BLE
├─ crates/hanbao-storage/     # config/state(JSON) + history(SQLite)
└─ docs/adr/
```

**状态总线**：Rust 持 `watch<Snapshot>`；窗口订阅先取快照，再走 per-window `tauri::ipc::Channel<AppEvent>`（有序、带 seq）。只允许 Rust→JS 领域事件；JS→Rust 仅 UI 意图（拖拽、岛开关、`petSettled`）。

**宠物映射**（`pet_map.rs`，声明式 + 迟滞；优先级仍由 `scheduler.js` 仲裁）：

| App 事件 | burger 状态 | 形态 |
|---|---|---|
| 空闲 / 悬停 | `idle` / `curious`（gaze follow） | `full` |
| 音乐 | `humming` | `full` |
| 番茄钟 / 长任务 | `working`（`setProgress`） | `full` |
| Agent 思考/搜索 | `thinking` / `searching` | `orb` |
| 工具执行/写文件 | `working` / `writing` | `orb` |
| 等待审批 | `notifying` + 气泡按钮 | `orb` |
| 完成 / 失败 | `celebrate` / `fail` | `orb` → `full` |
| 低电量 / 断网 | `drowsy` / `suspicious` | `full` |
| 收起 | `pip` + 吸边 | `pip` |
| 拖拽 | `dragging` → `bouncing` | `full` |

**窗口实现（Windows）**

- 宠物窗：`transparent:true`、`decorations:false`、`shadow:false`、`always_on_top`、`skip_taskbar`、不可聚焦、首帧前隐藏。补 `WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE`；置顶必须 `SetWindowPos(HWND_TOPMOST, SWP_NOACTIVATE)`（只改样式位无效）；`WM_MOUSEACTIVATE→MA_NOACTIVATE`。
- 命中：**不能只靠顶层 `WM_NCHITTEST`**——WebView2 有子 HWND，客户区点击先到子窗。用 `SetWindowRgn` + `CombineRgn(RGN_OR)` 拼"身体胶囊 + 头顶道具区"（每个 form 档一套，物理像素 = 逻辑 × `GetDpiForWindow()/96`）；区域外是 OS 级穿透。整窗被动用 `set_ignore_cursor_events(true)`。
- 拖拽：**不用 `start_dragging()`**（走 `HTCAPTION` 模态移动环，会激活窗口、破坏 NOACTIVATE 与 DPI）。用 `setPointerCapture` + `screenX/screenY` 增量 → Rust 约 120 Hz `SetWindowPos(SWP_NOACTIVATE|SWP_NOZORDER)`，夹到 `rcWork`。
- 岛窗：可聚焦；`window-vibrancy::apply_acrylic` 或 Tauri `windowEffects`，Win11 用 `DWMWA_SYSTEMBACKDROP_TYPE` + 圆角；acrylic 只认矩形，异形肩部以后走岛仔的独立背景窗（`composition.rs`）；Win10 回退不透明。
- 前台切换：`SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` → 非本进程则收起岛。
- 多屏/DPI：存**逻辑坐标 + 显示器 device name**；处理 `WM_DPICHANGED`/`WM_DISPLAYCHANGE` 后重算区域；Tauri per-monitor-v2。
- 录屏隐藏 `SetWindowDisplayAffinity` 留到后期（会影响自己的验收截图）。

**pip 交接序列**：触发 → JS `setForm('pip')` 且 Rust 把宠物窗补间到屏幕工作区顶部锚点 → 岛窗以隐藏态预创建并首帧画同尺寸 pip → JS 在 `formE≈1` 发 `petSettled(rect)` → Rust 一次事务「显示岛窗、隐藏宠物窗」→ 收起时反向（岛内容先缩 pip → 切回宠物窗 → `setForm('full')` → 回到记忆位置）。

**持久化**：`%APPDATA%\hanbao\config.json` + `state.json`（窗口位置/形态/配色），临时文件 + rename 原子写，带 `schema_version`；SQLite 只在 Phase 1/2 存 history；密钥走 Windows Credential Manager。

**插件**：Phase 3 再定，倾向独立进程 + 版本化 JSON 协议或 WASM，避免共享 ABI。

## 5. Phase 0 垂直切片

范围：宠物窗（透明/拖拽/穿透/置顶）+ 托盘 + 一路 `sysinfo` CPU + pip→岛交接 + 位置/配色持久化。
依赖：tauri（`tray-icon`）、autostart、single-instance、global-shortcut、notification；windows、window-vibrancy、sysinfo、serde、tokio、tracing。**推迟**：updater（要签名+端点）、sql、btleplug、positioner；**不做**：插件系统/市场/QuickJS/子进程采集/LLM/设置页（只留托盘菜单两项）/多语言。

1. `npm create tauri-app`（vanilla-ts），按上文配两个窗口。
2. 动画 vendored 进 `packages/burger-runtime/`，`host.js` 挂 `<svg>`、`new BurgerCharacter`、`applySnapshot()`。
3. Rust：托盘（显/隐/退出/自启）、单实例、2 s 采样 CPU/内存 → emit、配置文件读写。
4. 窗口行为：SetWindowRgn 命中区、指针增量拖拽、置顶/不抢焦点。
5. pip 交接 + 岛壳（随便放一个 CPU 数字即可）。

**验收（全部满足）**
1. 启动 <1.5 s 出现；任务栏无图标，Alt-Tab 无条目。
2. 静置 60 s：CPU <1%（30 fps 档），私有内存 <180 MB。
3. 在记事本输入时点宠物，焦点不离开记事本。
4. 轮廓外 10 px 点击落到下层窗口；轮廓内触发资产 `click`。
5. 压满 CPU：3 s 内 `working`，停止后 10 s 回 `idle`（证明状态总线 + 迟滞）。
6. morph 1.05 s 内 full→pip，120 fps 录屏逐帧无空洞/闪烁，岛首帧与 pip 重合误差 <2 px。
7. 收起回原位（±1 px）；重启后位置/配色保持。
8. 100%/150% 双屏来回移动，命中区与视觉偏差 <2 px、不漂移。

## 6. 路线

- **Phase 1 工具箱对齐**：系统监控卡片、无线电量（先 Windows PnP + BLE；复杂 HID 后续接 HaloBattery 式子进程）、天气、媒体+歌词、剪贴板（文本→图片）+ 暂存架、专注统计、电量历史。
- **Phase 2 差异化**：Agent 额度对齐 + 过程状态（Claude Code/Codex hooks → 本地 HTTP/命名管道）、审批气泡 + 全局快捷键、命令面板、通知中心、OCR/贴图；"宠物体征"（CPU/内存/网络/电量 → 状态）。
- **Phase 3 宠物生活**：换装（给 `character.js` 加 `mountSlot('head'|'body'|'hand', svg)`，服装跟随头部变换矩阵）、养成（VPet 式数值 + 用机统计）、小游戏彩蛋、多宠物、插件 SDK。
- **Phase 4 原生渲染迁移**（你选的"先 1 后 2"）：冻结 API/`snapshot()` 后，用 winit+wgpu 或 GPUI 重写 `_render`/rigs，复用 `tables/scheduler/pose/math` 的数据与几何。触发条件：空闲内存不达标、或 WebView2 在某些目标机器上渲染/透明出问题。
- **Phase 5（可选）**：macOS。

## 7. 风险 Top 5

| 风险 | 缓解 | 早期实验 |
|---|---|---|
| WebView2 透明窗（黑底/分层冲突/整块 alpha） | 塑形区域保证可见区内容不透明 | 裸 Tauri 画 3 个圆 + 切穿透，Win10 22H2 / Win11 23H2/24H2 × Intel/NVIDIA |
| 命中与拖拽在 DPI 下错位 | 区域由 Rust 从逻辑模型生成，DPI 换算单点 | 350 行 spike，100/125/150/200% 各点 20 次并记日志 |
| 交接缝隙/层级闪烁 | pip 令牌首帧一致 + 单事务；回退单窗 | 120 fps 录屏，只数锚点 300×200 区域帧差 |
| 空闲耗电（rAF + 高斯模糊常亮） | 遮挡即 `setPaused(true)`（资产本身无 visibility 处理）；60/30/20/10 fps 分档 | WPR 记 8 h 待机，对比暂停/不停 |
| acrylic 只认矩形、仅 Win11 | 岛窗形状=窗口圆角矩形；Win10 回退不透明 | `apply_acrylic` + 圆角 + 半透明 CSS，双系统各截一张 |

## 8. 关键参考文件

- 动画：`E:\个人网站\personal_icon\burger-motion\src\character.js`（附 `scheduler.js`、`tables.js`、`pose.js`）
- 窗口/命中/合成：`参考功能\总体设计参考\xiaotang-daozai\src\native.rs`、`layered.rs`、`composition.rs`、`app.rs`
- 电量协议：`参考功能\无线设备电量显示\HaloBattery\halo\*`、`BatteryHub\src\drivers\*`
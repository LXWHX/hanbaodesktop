<div align="center">

<img src="docs/assets/palettes/teal.jpg" width="128" alt="Hanbao Desktop Logo" />

# 汉堡桌宠 · Hanbao Desktop

**Windows 桌面端「悬浮桌宠 ⇄ 屏幕边缘灵动岛」双形态个人效率助手**

[![Version](https://img.shields.io/badge/version-v1.0.6-0ea5e9?style=flat-square)](https://github.com/LXWHX/hanbaodesktop/releases)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%2F%2011-0078d4?style=flat-square)](https://github.com/LXWHX/hanbaodesktop/releases)
[![Tech](https://img.shields.io/badge/stack-Rust%20%C2%B7%20Tauri%202%20%C2%B7%20TypeScript-f97316?style=flat-square)](#项目架构)
[![License](https://img.shields.io/badge/license-PolyForm%20Noncommercial%201.0.0-64748b?style=flat-square)](LICENSE)

[界面预览](#界面预览) · [核心特性](#核心特性) · [内置模块](#内置模块) · [快速开始](#快速开始) · [交互与快捷键](#交互与快捷键) · [从源码构建](#从源码构建) · [项目架构](#项目架构) · [致谢与协议](#致谢与协议)

</div>

---

**汉堡桌宠（Hanbao Desktop）** 是一款专为 Windows 10 / 11 打造的轻量级桌面陪伴与效率工具。基于 **Rust + Tauri 2 + 原生 Win32 API** 构建，它既是一只会在桌面上陪你工作、休息与反馈状态的交互式汉堡小宠，也可以随时贴靠屏幕四边化身为**灵动岛胶囊面板**，将系统监控、无线外设电量、AI 额度追踪、剪贴板历史、番茄专注、随手背词等高频小工具收纳于一处。

---

## 界面预览

### 灵动岛胶囊 & 悬浮汉堡（Orbit 轨道环）

<div align="center">

<img src="docs/assets/screenshots/island-capsule.png" width="680" alt="顶部灵动岛收起态胶囊" />

*顶部灵动岛胶囊：集成表情状态、时钟、CPU/GPU/内存仪表、外设电量环、天气、番茄倒计时与输入法指示灯*

<br />

| 悬浮汉堡 · Orbit 轨道环 | 灵动岛 · Bento 多组件总览 |
| :---: | :---: |
| <img src="docs/assets/screenshots/pet-orbit.png" width="320" alt="悬浮汉堡 Orbit 轨道环" /> | <img src="docs/assets/screenshots/island-bento.png" width="500" alt="灵动岛 Bento 总览" /> |

</div>

### 核心组件一览

<div align="center">

| 系统性能监控 (`sysinfo`) | 无线外设电量 (`wireless-battery`) | AI 额度监控 (`ai-quota`) |
| :---: | :---: | :---: |
| <img src="docs/assets/screenshots/card-sysinfo.png" width="280" alt="系统性能监控" /> | <img src="docs/assets/screenshots/card-battery.png" width="280" alt="无线外设与本机电量" /> | <img src="docs/assets/screenshots/card-ai-quota.png" width="280" alt="AI 额度监控" /> |

| 实时天气与预报 (`weather`) | 剪贴板与暂存架 (`clipboard-shelf`) | 番茄专注 (`pomodoro-focus`) |
| :---: | :---: | :---: |
| <img src="docs/assets/screenshots/card-weather.png" width="280" alt="实时天气与预报" /> | <img src="docs/assets/screenshots/card-clipboard.png" width="280" alt="剪贴板与暂存架" /> | <img src="docs/assets/screenshots/card-pomodoro.png" width="280" alt="番茄专注" /> |

| 健康提醒 (`health-reminder`) | 随手背词 (`word-cards`) | 实时工资 (`live-pay`) |
| :---: | :---: | :---: |
| <img src="docs/assets/screenshots/card-health.png" width="280" alt="健康提醒" /> | <img src="docs/assets/screenshots/card-word-cards.png" width="280" alt="随手背词" /> | <img src="docs/assets/screenshots/card-live-pay.png" width="280" alt="实时工资" /> |

</div>

### 设置与模块中心

<div align="center">

<img src="docs/assets/screenshots/settings-center.png" width="760" alt="汉堡桌宠设置与模块中心" />

</div>

---

## 核心特性

- **双形态自由切换 & 共存模式**
  - 支持**悬浮桌宠**与**屏幕边缘灵动岛**两种形态，可开启共存模式，也可拖拽桌宠至屏幕**上 / 下 / 左 / 右**四边自动吸附切换为灵动岛胶囊。
  - 悬浮桌宠内置 3 种伴随模式：围绕汉堡旋转的 **Orbit 轨道环**、悬停触发的 **Hover 浮岛**，以及纯桌面陪伴的 **Off** 模式。
- **原生 Win32 防打扰体验**
  - **非抢占焦点（No-Activate）**：通过 `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` 与窗口子类化拦截点击激活，日常点击查看不打断当前游戏、会议或编辑器焦点（仅在卡片内输入框打字时临时激活）。
  - **全屏游戏守护 & 自动避让**：自动识别全屏游戏、浏览器及自定义应用列表，避免遮挡关键画面。
  - **贴心护屏与隐私工具**：支持按住快捷键（默认 `Alt`）临时**鼠标穿透**、**防录屏/截屏隐藏**、**OLED 像素防烧屏位移**，以及**多显示器混合 DPI 物理像素精准适配**。
- **极致轻量，未开启模块零开销**
  - 每个功能模块通过独立的 `CancellationToken` 热启停，关闭即刻停止后台轮询并释放缓存与状态信号。
  - SQLite 持久化直接动态加载 Windows 系统自带的 `winsqlite3.dll`，网络请求直连原生 WinHTTP，前端采用纯 Vanilla TypeScript 构建，无冗余重框架。
- **丰富的外观与布局定制**
  - **8 套汉堡配色**：`teal` / `butter` / `pink` / `dusk` / `lilac` / `slate` / `black` / `blue`。
  - **6 种灵动岛布局**：`Single` / `Grid` / `Bento` / `Sidebar` / `Stack` / `Tabs`。
  - **5 种面板风格**：`Instrument` / `Glass` / `Minimal` / `Hud` / `Card`，支持开启**极简刘海**、自定义桌宠尺寸（`120–360 px`）与静置帧率（`10 / 20 / 30 / 60 FPS`）。

### 8 套汉堡配色

<div align="center">

| `teal` | `butter` | `pink` | `dusk` | `lilac` | `slate` | `black` | `blue` |
| :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| <img src="docs/assets/palettes/teal.jpg" width="84" alt="teal" /> | <img src="docs/assets/palettes/butter.jpg" width="84" alt="butter" /> | <img src="docs/assets/palettes/pink.jpg" width="84" alt="pink" /> | <img src="docs/assets/palettes/dusk.jpg" width="84" alt="dusk" /> | <img src="docs/assets/palettes/lilac.jpg" width="84" alt="lilac" /> | <img src="docs/assets/palettes/slate.jpg" width="84" alt="slate" /> | <img src="docs/assets/palettes/black.jpg" width="84" alt="black" /> | <img src="docs/assets/palettes/blue.jpg" width="84" alt="blue" /> |

</div>

---

## 内置模块

所有模块均可在「设置与模块中心」中按需单独开启或关闭，并支持在灵动岛胶囊中自定义显示排序。

| 模块 ID | 名称 | 核心能力 |
| :--- | :--- | :--- |
| `sysinfo` | **系统性能监控** | 采集 CPU、GPU（3D / 视频解码 / 复制 / 计算引擎与温度）、内存、显存、磁盘读写、网络上下行与进程排行；提供 6 种性能条样式，高负载时联动汉堡工作姿态。 |
| `wireless-battery` | **无线外设与本机电量** | 监测本机 ACPI 电池、蓝牙/PnP 设备与多品牌无线游戏外设 HID 电量；支持灵动岛 & 任务栏双常驻显示与续航估算。 |
| `ai-quota` | **AI 额度监控** | 一站式追踪 14+ AI 编程工具、官方 API/Web 与中转站余额/额度，支持本地凭证自动发现与加密存储。 |
| `ai-agent-hud` | **AI Agent 过程与审批** | 实时联动 11 款编程 Agent 的思考过程与工具调用：**已实测验证 Claude Code / OpenCode / agy**；Codex / Cursor / WorkBuddy / CodeBuddy / DeepSeek Harness / Gemini CLI / Qwen Code / Trae 为**实验性接入**。审批气泡覆盖 Claude Code / Codex / Cursor（Shell 命令）/ WorkBuddy / CodeBuddy / Qwen Code / OpenCode；agy、Gemini CLI、Trae、DeepSeek Harness 当前为状态联动。支持一键安装/卸载钩子。 |
| `clipboard-shelf` | **剪贴板与暂存架** | 事件监听文本与 PNG 图片剪贴板历史（搜索、置顶、SQLite 持久化），支持拖拽文件到桌宠或灵动岛暂存。 |
| `weather` | **实时天气与预报** | Open-Meteo / Met Norway / wttr.in 多源自动回退，提供实时天气、逐小时与 7 日预报，支持自定义城市。 |
| `pomodoro-focus` | **番茄专注** | 专注与休息倒计时，联动汉堡工作与庆祝姿态，内置 SQLite 专注时长统计。 |
| `health-reminder` | **健康提醒** | 每日喝水目标追踪、久坐定时提醒、午休免打扰与灵动岛侧面提醒气泡。 |
| `word-cards` | **随手背词** | 内置 21,000+ 全量英/日分级词库，支持艾宾浩斯复习、假名注音与拼写听写。 |
| `live-pay` | **实时工资** | 根据月薪、上下班排班与午休规则实时估算今日已赚金额与下班倒计时，支持胶囊常驻轮播。 |
| `input-status` | **输入状态灯** | 灵动岛常驻中英文输入模式、Caps / Num / Scroll Lock 状态指示灯与切换短提示。 |

> **未来计划（双版本路线）**：后续计划转向开发**桌宠游戏与互动养成**相关玩法，并同步维护两个发行版本——**现有简洁效率版**与**带桌宠游戏的版本**，方便不同使用偏好的用户自由选择。

<details>
<summary><strong>展开查看重点模块详细能力说明</strong></summary>

#### 1. 无线外设与本机电量 (`wireless-battery`)
- **支持协议与设备**：本机 ACPI 电池、Windows 蓝牙 / PnP 电量，以及 **Logitech**、**Razer**、**MCHOSE**、**CompX（Pulsar / Lamzu / Hitscan / Scyrox 等）**、**ATK / VXE / VGN**、**PlayStation 手柄**、**XInput 手柄**。
- **常驻展示**：支持仅灵动岛、仅任务栏独立浮窗（`taskbar-battery`）或双端同时显示，提供 `Ring` / `Pill` / `Bar` / `Minimal` / `Vertical` 五种样式及自定义设备颜色。
- **续航估算与历史**：通过 SQLite 记录充放电采样，计算剩余续航时间并支持自定义低电量告警阈值（`5%–50%`）。

#### 2. AI 额度监控 (`ai-quota`)
- **本地自动发现**：Codex、Claude Code、Kimi、Kiro、Antigravity、豆包、WorkBuddy、Grok Bot。
- **官方 API / Web**：DeepSeek、Gemini、MiniMax、GLM、OpenCode Go。
- **中转站支持**：New API、One API、Sub2API、通用 / 自定义中转站。
- **特色辅助**：敏感凭证本地加密存放，并支持一键安装 Claude Code statusline hook。

#### 3. 随手背词 (`word-cards`)
- **内置全量词库（共 21,204 词条）**：
  - 英语：四六级 `5,805` 词 · 雅思/考研 `6,783` 词 · 科研/计算机 `370` 词
  - 日语：五十音 `116` 词 · JLPT N5 `718` 词 · N4 `668` 词 · N3 `2,140` 词 · N2 `1,905` 词 · N1 `2,699` 词

#### 4. 系统性能监控 (`sysinfo`)
- 提供 `Gauges` / `Custom` / `Cores` / `Pulse` / `Network` / `Dashboard` 六种性能条样式，可在设置中自由挑选与排序关心的指标（CPU、GPU、RAM、VRAM、GPU 温度、上传、下载、磁盘读取、磁盘写入）。

</details>

---

## 快速开始

### 系统要求
- **操作系统**：Windows 10 (1903+) 或 Windows 11（64 位）
- **运行环境**：Microsoft Edge WebView2 Runtime（Windows 11 默认内置）

### 安装步骤
1. 前往 [**GitHub Releases**](https://github.com/LXWHX/hanbaodesktop/releases) 页面下载最新版本的 Windows 安装包（`.exe`）。
2. 双击运行安装程序，完成首次启动的三步新手引导即可开始使用。
3. 后续可在应用「设置与模块中心」中直接点击检查更新，支持一键下载并安装新版。

### 本地数据与隐私
所有用户配置、模块参数与本地历史记录均保存在本地 `%APPDATA%\hanbao\` 目录（包含 `config.json`、`state.json`、`history.db` 等文件），可在设置面板中一键打开该目录进行备份或清理。

---

## 交互与快捷键

| 操作 | 说明 |
| :--- | :--- |
| **`Alt + Space`** | 全局快捷键（可在设置中自定义），快速切换/呼出灵动岛面板 |
| **拖拽汉堡至屏幕边缘** | 拖拽悬浮桌宠贴靠屏幕**上 / 下 / 左 / 右**四边，自动停靠为灵动岛胶囊 |
| **右键汉堡 / 托盘图标** | 打开快捷操作菜单（切换开机自启、极简刘海、滑入打开对应模组、自动避让、打开设置等） |
| **拖放文件到桌宠或灵动岛** | 快速将文件收入「文件暂存架」，随时点击打开或定位所在文件夹 |
| **按住鼠标穿透键（默认 `Alt`）** | 开启穿透开关后，按住指定按键（支持 `Alt` / `Ctrl` / `Shift` / `F1–F12`）可直接穿透点击桌宠下方窗口 |

---

## 从源码构建

### 环境依赖
- **Rust**（Stable，Edition 2021）
- **Node.js** 18+ 与 `npm`
- **Visual Studio Build Tools**（勾选「使用 C++ 的桌面开发」与 Windows SDK）
- **汉堡动画资源（SSoT）**：[`apps/desktop/vite.config.ts`](apps/desktop/vite.config.ts) 默认从外部路径 `BURGER_MOTION_SRC` 读取 20 个汉堡 SVG 动画脚本。若从零拉取源码进行本地构建，请确保该动画源目录可访问或将 `BURGER_MOTION_SRC` 指向本地有效动画脚本目录。

### 常用开发与测试命令

```powershell
# 1. 运行 Rust 全 workspace 单元测试
cargo test --workspace

# 2. 安装前端依赖并进行类型检查 / 前端构建
cd apps/desktop
npm install
npm run build

# 3. 启动桌面端开发调试
npm run tauri dev

# 4. 打包 Release 可执行文件与 NSIS 安装包
npm run tauri build
```

打包产物默认输出至：
- 可执行文件：`target/release/hanbao-desktop.exe`
- 安装包：`target/release/bundle/nsis/`

---

## 项目架构

```text
hanbaodesktop/
├── crates/
│   ├── hanbao-core/         # 领域模型、AppConfig 配置 schema、事件契约、PetSignalCoordinator 心情仲裁
│   ├── hanbao-platform/     # Win32 窗口管理（No-Activate / DPI 物理坐标 / 四边吸附 / 前景钩子 / 全局快捷键）
│   ├── hanbao-storage/      # %APPDATA%\hanbao\ 原子配置读写与基于 winsqlite3.dll 的 HistoryDb
│   └── hanbao-modules/      # 可热插拔功能模块（sysinfo / wireless_battery / ai_quota / weather 等）与 WinHTTP
└── apps/desktop/
    ├── src/                 # Vanilla TS 多窗口前端（pet / pet-menu / island / onboarding / taskbar-battery）
    └── src-tauri/           # Tauri 2 宿主、ChannelBus 事件总线、托盘菜单、应用内更新器与内置词库资源
```

---

## 致谢与协议

### 开源致谢
本项目参考或使用了以下优秀开源项目的架构思路、协议实现与词库数据（完整声明见 [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt)）：
- [xiaotang-daozai](https://github.com/Renly1994/xiaotang-daozai) — Windows 无焦点悬浮窗机制与 AI 额度参考（MIT）
- [HaloBattery](https://github.com/HeyOkay/HaloBattery) — 无线外设电量监控架构与 HID 协议参考（MIT）
- [ECDICT](https://github.com/skywind3000/ECDICT) — 英语词库词条与音标释义（MIT）
- [open-anki-jlpt-decks](https://github.com/jamsinclair/open-anki-jlpt-decks) & [JLPT_Vocabulary](https://github.com/Bluskyo/JLPT_Vocabulary) — 日语 JLPT N5–N1 词库数据（MIT / CC BY）

### 开源协议
本项目基于 [**PolyForm Noncommercial License 1.0.0**](LICENSE) 开源发布：
- 允许出于**个人学习、研究、实验或非商业目的**免费使用、修改与分发。
- **禁止**未经授权的任何商业用途。

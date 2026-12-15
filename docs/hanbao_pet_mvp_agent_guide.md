# Hanbao Desktop 桌宠核心循环 MVP 实施指南（Agent 执行版）

> **文档定位**：本文件是 `hanbao-pet-game-design-draft.md` 的升级执行版，承接已完成的双版本架构解耦（`docs/hanbao_decoupling_agent_guide.md`），可直接交给编码 Agent 按 Step 1 → Step 5 落地可玩的**游戏核心循环 MVP**。
> **核心目标**：以最低美术成本跑通「键鼠敲击 / 挂机 / 离线收益 → 滋滋连击 / 阶梯盲盒 / 今日叠层 → 换色换帽 & 隐藏菜谱研发」的完整正反馈闭环，随后再衔接 `hanbao-skin-asset-pipeline-agent-guide.md` 全面铺开 7 层纸娃娃与 WebP 贴纸流水线。

## 1. 硬约束与架构红线（严禁违反）

在编写任何代码前，编码 Agent 必须遵守以下边界：

1. **依赖方向严格单向**：`crates/hanbao-core`、`crates/hanbao-platform`、`crates/hanbao-storage`、`crates/hanbao-modules` **绝不能**依赖 `hanbao-pet-game`。上游只向 `ChannelBus` 发布纯事实 `ActivityEvent`。
2. **Feature 门控完整隔离**：所有桌宠游戏逻辑、状态托管与 IPC 命令在 `apps/desktop/src-tauri` 内必须受 `#[cfg(feature = "pet-game")]` 门控；`lite` 变体编译与 `npm run build:vite:lite` 产物必须保持零桌宠代码泄漏。
3. **存档物理隔离**：游戏状态独立持久化到 `%APPDATA%\hanbao\pet_state.json`，绝不污染 `config.json` 或主业务数据库；写盘必须使用 `tmp + rename` 原子写入。
4. **技术栈与协议红线**：前端保持纯 Vanilla TypeScript + SVG + CSS，严禁引入 React / Vue 等框架；Rust 与前端严禁引入 AGPL 依赖（仅允许 MIT / Apache-2.0 / BSD / CC0）。
5. **前端窗口零交叉引用**：`apps/desktop/src/pet/` 与 `apps/desktop/src/pet-menu/` 不得引用 `apps/desktop/src/island/` 内部模块，共享类型统一放在 `apps/desktop/src/shared/types.ts`。
6. **隐私与外设性能红线**：Windows 全局键鼠计数**严禁使用 `WH_KEYBOARD_LL` / `WH_MOUSE_LL` 全局低级钩子**（会拖慢高回报率外设并触发安全软件误报），且**严禁记录任何按键内容、虚拟键码序列、鼠标坐标或前台窗口文本**，仅在内存中做纯计数聚合。

## 2. 核心玩法与数值规格

经济系统围绕两种本地资产运转：**芝士币（`cheese_coins`）**用于解锁配色与帽子，**烘焙经验（`exp`）**用于提升汉堡等级并提高基础挂机速率。所有机制均坚持**零惩罚原则**（无饿死、无生病、无掉级）。

### 2.1 主循环：键鼠计数 + 阶梯盲盒 + 在线/离线挂机（占 70%–80% 产出）

| 机制 | 核心规则与数值公式 | 体验与防刷控制 |
| :--- | :--- | :--- |
| **键鼠计数与阶梯盲盒** | 每次有效按键按下或鼠标点击计 `+1`（同时给予 `+0.2` 经验，累计取整）。为解决首小时反馈过慢，每日盲盒门槛采用阶梯制：**第 1 个 100 次、第 2 个 300 次、第 3 个 600 次、第 4 个起固定 1,000 次**。 | 过滤键盘长按连发（Key Repeat）；有效输入速率上限 `15 次/秒`；溢出进度保留至下一箱；跨日重置阶梯，保留未开盲盒。 |
| **滋滋炙烤连击（Sizzle Fever）** | 维护热度槽 `sizzle_heat`（`0.0..=100.0`）。每次有效输入 `+1.2` 热度；停止输入超过 `3s` 后按 `-3.0/s` 温和回落。热度达到 `100.0` 时触发 **Sizzle Fever（持续 60 秒）**：期间输入计入盲盒进度 **×1.5**，桌宠周围冒出轻量 SVG 蒸汽/小火花。 | 结束时热度柔和回落至 `30.0`，无惩罚、不弹窗；连续写代码或聊天爆发期自然进入高潮节奏。 |
| **今日份巨无霸叠层（Daily Tower）** | 当日敲击达成 `1,000 / 3,000 / 5,000 / 10,000` 次里程碑时，除发放芝士币（`+15 / +25 / +40 / +80`）外，`daily_stack_layers` 依次从 `0` 增至 `4`（对应叠加：双层肉饼 → 流心煎蛋 → 脆培根 → 黄金洋葱圈）。 | 桌宠本体随叠层实时增高，菜单内可查看「今日份汉堡小票」；跨日重置当天叠层为 `0`，永久记录历史最高层数 `max_daily_stack`。 |
| **在线挂机收益** | 应用运行期间每 `60 秒` 结算一次（全屏游戏避让隐藏或切回灵动岛时照常计算）。基础速率：`1.0` 芝士币/分、`1.0` 经验/分。 | 综合倍率：`total_idle_mult = (1.0 + level_bonus + recipe_bonus) * active_buff_mult`，其中 `level_bonus = (level - 1) * 0.05`，`recipe_bonus = discovered_recipes.len() * 0.04`，Buff 倍率封顶 `2.5x`。 |
| **离线收益桶** | 应用启动时计算 `elapsed = now.saturating_sub(last_settled_at).min(8 * 3600)`。当 `elapsed >= 300`（至少离线 5 分钟）时，按在线综合速率的 **55%** 结算进 `pending_offline_coins`（向下取整）。 | 防系统时钟回拨保护（`saturating_sub`）；有可领离线收益时在桌宠旁显示轻气泡，点击一键领取，不弹模态框。 |

### 2.2 辅助循环：既有 `ActivityEvent` 倍率 Buff（占 20%–30% 产出）

直接复用已在 `crates/hanbao-core/src/events.rs` 中导出的 `ActivityEvent`：

| 事件变体 | 即时奖励 | 限时 Buff 效果 | 节流与日上限 |
| :--- | :--- | :--- | :--- |
| `PomodoroCompleted` | `+30` 芝士币、`+20` 经验、盲盒进度 `+150` | 激活 25 分钟 `pomodoro_boost`（挂机倍率 `×1.5`） | 每日最多 12 次 |
| `WordBatchCompleted` | `+15` 芝士币、`+10` 经验 | 激活 30 分钟 `word_clarity`（敲击计入盲盒倍率 `×1.2`） | 每日最多 10 次 |
| `HealthCheckIn` | `+10` 芝士币、`+8` 经验 | 激活 20 分钟 `health_vitality`（挂机倍率 `×1.1`） | 每日最多 8 次 |
| `AgentTaskCompleted` | `+5` 芝士币、`+5` 经验 + 桌宠欢呼 toast | 无独立倍率，刷新「专注/元气」轻状态 | 冷却 5 分钟 |

### 2.3 MVP 极简奖励出口与「隐藏菜谱研发」

MVP 阶段不依赖外部美术流水线，内置最小闭环目录（后续无痛迁移到 `assets/pet-catalog.json`）：

- **5 套 CSS 变量配色（`palette`）**：
  - `butter`（经典芝士，默认免费解锁）
  - `charcoal`（竹炭黑金，直购 `80` 币）
  - `matcha`（宇治抹茶，直购 `80` 币）
  - `strawberry`（草莓甜心，直购 `80` 币）
  - `cyber`（赛博霓虹，直购 `100` 币）
- **4 个帽子槽位选项（`hat`，含无帽子 + 3 个内联占位 SVG）**：
  - `hat_none`（无头饰，默认解锁）
  - `hat_chef`（厨师帽，直购 `120` 币）
  - `hat_crown`（小皇冠，直购 `120` 币）
  - `hat_headphones`（监听耳机，直购 `120` 币）
- **盲盒抽取规则**：
  - 每次开启消耗 `unopened_chests -= 1`。
  - 若存在未解锁的配色或帽子，**100% 优先从「未解锁池」中随机抽取 1 件**（MVP 阶段保证零挫败感）。
  - 若 MVP 池已全解锁，自动折算为 `+35` 芝士币 + `+15` 经验。
- **5 个隐藏菜谱（`Recipe Discovery`）**：每次更换配色或帽子时自动匹配，首次命中永久收录 `discovered_recipes`，每个菜谱永久提供 **+4% 在线挂机倍率**并触发庆祝提示：

| 菜谱 ID | 触发组合（`palette` + `hat`） | 展示名称 |
| :--- | :--- | :--- |
| `recipe_michelin_classic` | `butter` + `hat_chef` | 《米其林经典堡》 |
| `recipe_night_coder` | `charcoal` + `hat_headphones` | 《深夜码农堡》 |
| `recipe_royal_matcha` | `matcha` + `hat_crown` | 《皇家抹茶甜点堡》 |
| `recipe_berry_princess` | `strawberry` + `hat_crown` | 《草莓甜心公主堡》 |
| `recipe_cyber_dj` | `cyber` + `hat_headphones` | 《赛博音浪堡》 |

- **升级经验公式**：`exp_to_next(level) = 100 * level`（满额自动升级并保留溢出经验）。

## 3. 持久化 Schema 规范（`%APPDATA%\hanbao\pet_state.json`）

在已有 `crates/hanbao-pet-game/src/schema.rs` 的 `PetSaveState` 上扩展字段，所有新增字段必须标注 `#[serde(default)]` 以确保向下兼容既有骨架存档：

```json
{
  "schema_version": 2,
  "pet_id": "uuid-v4",
  "nickname": "小汉堡",
  "level": 1,
  "exp": 0,
  "cheese_coins": 0,
  "mood": "chill",
  "equipped": {
    "palette": "butter",
    "hat": "hat_none"
  },
  "unlocked_palettes": ["butter"],
  "unlocked_hats": ["hat_none"],
  "discovered_recipes": [],
  "idle": {
    "last_settled_at": 1797240900,
    "pending_offline_coins": 0,
    "pending_offline_secs": 0
  },
  "input_stats": {
    "lifetime_taps": 0,
    "today_taps": 0,
    "today_chests_earned": 0,
    "chest_progress": 0.0,
    "unopened_chests": 0,
    "daily_stack_layers": 0,
    "max_daily_stack": 0
  },
  "active_buffs": [],
  "daily_caps": {
    "date": "2026-12-14",
    "pomodoro_count": 0,
    "word_batch_count": 0,
    "health_count": 0,
    "last_agent_reward_at": 0,
    "milestones_claimed": []
  }
}
```

> **说明**：`sizzle_heat` 和 `fever_until` 属于纯运行时瞬态（重启归零），不需要写入 `pet_state.json`，只在推送给前端的 `PetGameSnapshot` DTO 中携带。

## 4. 分步工程实施清单（Step 1 – Step 5）

### Step 1：Win32 Raw Input 全局键鼠计数源（`crates/hanbao-platform`）

1. 在 `crates/hanbao-platform/src/` 下新建 `input_counter.rs` 并从 `lib.rs` 导出（非 Windows 平台提供 no-op stub，保证跨平台 `cargo check` 通过）。
2. 使用 Windows Raw Input API（`RegisterRawInputDevices` 注册键盘 `usUsagePage = 0x01, usUsage = 0x06` 与鼠标 `usUsagePage = 0x01, usUsage = 0x02`，标志位 `RIDEV_INPUTSINK`）挂载在独立后台线程的隐藏消息窗口（`HWND_MESSAGE`）。
3. **去连发与纯计数逻辑**：
   - 键盘：仅处理 `WM_INPUT` 内的 `RIM_TYPEKEYBOARD`。维护一个长度为 256 的本地 `bool` 数组按扫描码/虚拟键索引记录当前按下状态；仅在「从未按下 → 按下」跳变时将 `AtomicU32` 键击计数 `+1`，抬起（`RI_KEY_BREAK`）时清零，彻底过滤长按连发且不存储任何键序历史。
   - 鼠标：仅在 `usButtonFlags` 包含 `RI_MOUSE_LEFT_BUTTON_DOWN`、`RI_MOUSE_RIGHT_BUTTON_DOWN` 或 `RI_MOUSE_MIDDLE_BUTTON_DOWN` 时将 `AtomicU32` 点击计数 `+1`。
4. 启动独立异步/定时汇总任务：每 `1500ms` 原子交换读取增量，若 `key_presses + mouse_clicks > 0`，通过回调/闭包向 `ChannelBus` 发送 `ActivityEvent::InputActivitySummary`；监听 `CancellationToken` 时优雅销毁消息窗口并退出线程。
5. 在 `apps/desktop/src-tauri/src/pet_host.rs`（受 `#[cfg(feature = "pet-game")]` 门控）启动该采集器，确保 `lite` 变体完全不启动全局输入监听。

### Step 2：完善 `crates/hanbao-pet-game` 核心引擎与存储

在 `crates/hanbao-pet-game/src/` 下拆分为清晰模块：

- `schema.rs`：定义 `PetSaveState`、`PetGameSnapshot`（含瞬态 `sizzle_heat`、`is_fever`、`fever_remaining_secs`、`chest_target`、`exp_to_next`、`idle_coins_per_min`、`daily_receipt`）、`ChestOpenResult`、`PetGameToast`。
- `catalog.rs`：声明式静态定义 MVP 的 5 套配色、4 个帽子选项、5 个隐藏菜谱及阶梯盲盒/里程碑常量表，提供查询与配方匹配函数 `match_recipe(palette, hat) -> Option<&RecipeDef>`。
- `engine.rs`：**纯内存状态机**（无 I/O、时间由调用方传入 `now_ts: i64` 以便单元测试）：
  - `settle_offline(now_ts)`：结算离线收益桶与跨日重置检查。
  - `on_input_summary(keys, clicks, window_ms, now_ts)`：速率封顶（`15/s`）、推进 `sizzle_heat` 与 Fever 状态、按倍率累加 `chest_progress` 并产出盲盒、触发当日里程碑与 `daily_stack_layers`。
  - `on_tick(now_ts)`：热度回落、过期 Buff 清理、每 60 秒结算在线挂机币与经验、升级结算。
  - `on_activity_event(event, now_ts)`：处理番茄钟/背词/健康打卡/Agent 任务奖励与 Buff。
  - `claim_offline()`、`open_chest(rng_seed)`、`equip_item(slot, item_id)`（含隐藏菜谱检测）、`unlock_item(slot, item_id)`。
- `storage.rs`：实现 `%APPDATA%\hanbao\pet_state.json` 的读取（损坏时自动备份为 `.bak` 并回退默认存档）与原子写入（先写 `pet_state.json.tmp` 再 `rename`）。
- `lib.rs`：`PetGameRuntime` 持有 `Arc<Mutex<PetGameEngine>>`（或 `tokio::sync::RwLock`），同时运行：
  - `broadcast::Receiver<ActivityEvent>` 消费循环；
  - `1s` 节拍器驱动 `on_tick`（热度衰减、在线挂机结算）与 `30s` 节流存盘；
  - 对外暴露同步/异步命令方法与 `state-changed` / `toast` 通知回调；收到 `CancellationToken` 取消信号时立即执行一次最终存盘。

### Step 3：Tauri 宿主层 IPC 契约（`pet_commands.rs` & `lib.rs`）

全部代码严格包裹在 `#[cfg(feature = "pet-game")]` 内：

1. 在 `apps/desktop/src-tauri/src/pet_commands.rs` 新增 5 个命令并在 `lib.rs` 注册：
   - `pet_game_get_state() -> Result<PetGameSnapshot, String>`
   - `pet_game_claim_offline() -> Result<PetGameSnapshot, String>`
   - `pet_game_open_chest() -> Result<ChestOpenResult, String>`
   - `pet_game_equip_item(slot: String, item_id: String) -> Result<PetGameSnapshot, String>`（`slot` 仅允许 `"palette"` 或 `"hat"`）
   - `pet_game_unlock_item(slot: String, item_id: String) -> Result<PetGameSnapshot, String>`
2. 事件推送规范：
   - `pet-game:state-changed`：常规输入和热度变化按 `1500ms` 节流推送；开箱、领离线桶、换装、升级、进入 Fever、发现新菜谱时立即推送。
   - `pet-game:toast`：推送轻量瞬时提示事件（如 `chest_ready`、`recipe_discovered`、`milestone_reached`、`level_up`），供桌宠窗口展示 2.5 秒自动消失的小气泡。

### Step 4：前端最小闭环（`apps/desktop/src/pet/` & `src/pet-menu/`）

1. **共享类型（`apps/desktop/src/shared/types.ts`）**：补齐 `PetGameSnapshot`、`ChestOpenResult`、`PetGameToast` 与对应 IPC 封装。
2. **桌宠本体视觉（`apps/desktop/src/pet/`）**：
   - **CSS 变量换色**：在汉堡根容器挂载 `data-palette="butter|charcoal|matcha|strawberry|cyber"`，通过 CSS 变量统一驱动面包、肉饼、芝士与描边配色，复用现有 `BURGER_MOTION_SRC` 弹跳动画。
   - **占位帽子槽位**：在汉堡顶层预留 `<g data-layer="hat">`，内联渲染 `hat_chef` / `hat_crown` / `hat_headphones` 三个极简扁平矢量帽（为后续 7 层纸娃娃保持完全一致的挂点语义）。
   - **今日叠层夹心**：在汉堡中段预留 `<g data-layer="daily-stack">`，按 `daily_stack_layers (0..=4)` 动态渲染额外肉饼/煎蛋/培根/洋葱圈夹层并平滑抬高顶包 `translateY`。
   - **滋滋连击动效**：`is_fever === true` 时在容器上切换 `.is-sizzle-fever` 类，通过纯 CSS 动画渲染 2–3 缕轻量上升蒸汽/小星火（GPU 合成层 `transform/opacity`，不触发重排）。
   - **轻交互气泡**：仅在 `pending_offline_coins > 0` 或 `unopened_chests > 0` 时在桌宠右上角显示紧凑小徽章，点击直接调用 `pet_game_claim_offline` 或 `pet_game_open_chest`，避免遮挡视野。
3. **养成与换装面板（`apps/desktop/src/pet-menu/`）**：
   - 新增「汉堡养成」轻量标签页（纯 Vanilla TS DOM 更新），包含：
     - 顶部状态条：等级、经验进度、芝士币、当前挂机速率（含 Buff 与菜谱加成明细）、Sizzle 热度条与盲盒进度条（支持一键开箱）。
     - 换装区：5 套配色色块 + 4 个帽子按钮（未解锁显示直购价格，已解锁点击即穿）。
     - 菜谱图鉴与今日小票：展示 5 个隐藏菜谱（未发现显示 `???` 提示，已发现显示名称与 `+4%` 加成）+ 一行「今日份汉堡小票」（今日敲击数、当前叠层数、历史最高层数）。

### Step 5：后续阶段边界声明（本轮明确不做）

编码 Agent 完成上述 MVP 后立即停止扩 scope，以下内容留待后续独立里程碑：
- 完整 7 层纸娃娃换型与透明 WebP 贴纸挂载（按 `hanbao-skin-asset-pipeline-agent-guide.md` 推进）。
- 异步串门与实时同屏组队（`crates/hanbao-social`）。

## 5. 验收测试与构建检查清单

编码 Agent 提交前必须全部跑通并汇报结果：

1. **`hanbao-pet-game` 单元测试（`cargo test -p hanbao-pet-game`）**：
   - 阶梯盲盒阈值验证：`100 → 300 → 600 → 1000`，以及跨日重置阶梯但保留未开盲盒。
   - 速率封顶与连发保护：单秒超 `15` 次输入被正确截断。
   - Sizzle Fever 状态机：升温触发 `×1.5` 盲盒进度加成、60 秒到期回落至 `30.0`、停手 3 秒后温和衰减。
   - 隐藏菜谱发现：穿戴指定 `palette + hat` 首次触发收录与 `+4%` 挂机加成，重复穿戴不重复触发。
   - 今日叠层里程碑：`1k / 3k / 5k / 10k` 依次增加 `daily_stack_layers` 并发放芝士币，跨日清零且保留 `max_daily_stack`。
   - 离线收益桶：8 小时上限截断、不足 5 分钟不弹气泡、系统时间回拨（`now < last_settled_at`）返回 0 不 panic。
   - 盲盒抽卡：未解锁池优先、全解锁后正确折算 `+35` 币。
   - 持久化原子写：正常读写、旧版 `schema_version: 1` 存档向下兼容、损坏 JSON 自动回退。
2. **Rust 双版本编译矩阵**：
   - `cargo check --workspace`（0 错误、0 新增警告）
   - `cargo check -p hanbao-desktop --no-default-features --features lite`（0 错误、0 新增警告）
   - `cargo check -p hanbao-desktop --features full`（0 错误、0 新增警告）
   - `cargo test --workspace --no-fail-fast`（新增测试全绿，不引入回归）
3. **前端构建与依赖审计**：
   - `npm run build:vite:lite`：确认输出目录仍不包含 `pet`、`pet-menu` 与游戏状态代码。
   - `npm run build`：Full 变体构建成功，且 `src/island/` 零引用 `src/pet/` 或 `src/pet-menu/`。
   - 检查 `crates/hanbao-{core,platform,storage,modules}/Cargo.toml` 均未引入 `hanbao-pet-game` 或 AGPL 依赖。

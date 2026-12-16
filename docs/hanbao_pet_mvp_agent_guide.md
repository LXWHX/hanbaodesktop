# Hanbao Desktop 桌宠核心循环 MVP 实施指南（Agent 执行版 · 组合 A 升级版）

> **文档定位**：本文件为 `hanbao-pet-game` 的升级执行规范，全面适配 **Open Core（`hanbaodesktop`）+ Private Overlay（`hanbao-pro`）** 双仓架构，并融入**「无感被动升级 × 轻度主动日常 × 零美术增量变异收集 × 灵动岛轻社交」**（组合 A）设计，可直接交给编码 Agent 按 Step 1 → Step 5 落地。
> **核心目标**：在不破坏办公/学习免打扰体验的前提下，以最低美术成本跑通「本地桌面行为/键鼠/挂机/离线收益 → 滋滋连击/阶梯盲盒/今日叠层/职业演化 → 7 层兼容词条换装/Shader 异色基因融合/每日悬赏 → 灵动岛好友共鸣与异步便签串门」的完整高耐玩闭环，并与 Schema v3 云同步字段及后续 Phase 5 `hanbao-social` 无缝衔接。

## 1. 硬约束与架构红线（严禁违反）

在编写任何代码前，编码 Agent 必须遵守以下边界：

1. **双仓与依赖方向严格单向**：
   - 公开底座仓（`hanbaodesktop`，在 `hanbao-pro` 中经 `vendor/hanbaodesktop` 引用）的 `crates/hanbao-core`、`crates/hanbao-platform`、`crates/hanbao-storage`、`crates/hanbao-modules` **绝不能**依赖 `hanbao-pet-game` 或任何 `hanbao-pro` 私有 crate。上游只向 `ChannelBus` 发布纯事实 `ActivityEvent`。
   - 完整游戏引擎、词条/融合数值、变异样式与社交扩展均留在私有扩展仓 `hanbao-pro`（通过 Tauri 2 `hanbao-pro` 插件、`ProExtension` trait 与 Vite `HANBAO_PRO_DIR` 别名覆写接入）。
2. **变体门控完整隔离**：`lite`（纯灵动岛）与 `community`（基础免费宠 `BasicPetRenderer`）变体编译及 `npm run build:vite:lite` 产物必须保持零 `pro` 游戏逻辑泄漏；所有闭源游戏状态、命令与监听采集器仅在 `pro` / `pet-game` 门控下启用。
3. **存档物理隔离与原子写入**：游戏状态独立持久化到 `%APPDATA%\hanbao\pet_state.json`，绝不污染 `config.json` 或主业务数据库；写盘必须使用 `pet_state.json.tmp` + `rename` 原子写入，并自带 `revision` 与 `updated_at_ms` 字段以支持后续跨渠道轻量云同步。
4. **技术栈与协议红线**：前端保持纯 Vanilla TypeScript + SVG + CSS（零 React/Vue 框架）；Rust 与前端严禁引入任何 `AGPL` 依赖（仅允许 MIT / Apache-2.0 / BSD / CC0）。
5. **前端窗口零交叉引用**：`pet/` 与 `pet-menu/` 不得直接 import `island/` 内部模块；灵动岛上的轻社交共鸣胶囊仅通过 `shared/types.ts` 定义的只读快照与事件总线通信。
6. **隐私、外设与办公免打扰红线**：
   - Windows 全局键鼠计数**严禁使用 `WH_KEYBOARD_LL` / `WH_MOUSE_LL` 全局低级钩子**（会拖慢高回报率鼠标/键盘并触发安全软件误报），必须使用 Raw Input API 做纯内存计数。
   - 桌面行为感知**严禁记录或上传按键内容、键码序列、鼠标坐标、剪贴板或前台窗口标题原文**；仅在本地读取前台进程名并通过静态白名单映射为 4 个枚举类别（`Focus` / `Leisure` / `Media` / `Idle`）。
   - 检测到全屏游戏或音视频会议进程时必须自动进入**静默模式（`is_quiet_mode = true`）**：资源照常结算，但暂停气泡、吐槽举牌与弹窗动画。

## 2. 核心玩法与数值规格（双轨闭环）

经济系统坚持**零惩罚原则**（无饿死、无生病、无掉级、离线照样攒保底收益），分为**无感被动层**（办公/学习时零打扰积累）与**主动轻度日常层**（休息/摸鱼 3–5 分钟消耗与正反馈）。

### 2.1 无感被动层：键鼠 + 桌面行为职业演化 + 挂机（占 70%–80% 产出）

| 机制 | 核心规则与数值公式 | 体验与防刷控制 |
| :--- | :--- | :--- |
| **键鼠计数与阶梯盲盒** | 每次有效按键按下或鼠标点击计 `+1`（同时给予 `+0.2` 经验，累计取整）。每日盲盒门槛阶梯制：**第 1 个 100 次、第 2 个 300 次、第 3 个 600 次、第 4 个起固定 1,000 次**。 | 过滤键盘长按连发（Key Repeat）；有效输入速率上限 `15 次/秒`；溢出进度保留至下一箱；跨日重置阶梯，保留未开盲盒。 |
| **滋滋炙烤连击（Sizzle Fever）** | 维护瞬态热度槽 `sizzle_heat`（`0.0..=100.0`）。每次有效输入 `+1.2` 热度；停止输入超 `3s` 后按 `-3.0/s` 回落。满 `100.0` 触发 **Sizzle Fever（60 秒）**：盲盒进度 **×1.5**，桌宠冒出轻量 SVG 蒸汽/小星火。 | 结束时热度柔和回落至 `30.0`，无惩罚、不弹窗；静默模式下只享受倍率加成，不显示特效。 |
| **本地桌面行为感知与职业演化（新增）** | `hanbao-platform` 每 `5s` 本地轮询前台进程名并映射为 4 类活动，每累计满 `60s` 同类活动产出对应**灵感碎片 +1** 与**职业经验 +1**：<br>- `Focus`（IDE/文档/笔记/终端）→ `focus_gear`（逻辑齿轮）+ 极客主厨经验<br>- `Leisure`（视频/社交/资讯浏览器）→ `slacker_crumb`（摸鱼碎屑）+ 摸鱼观察员经验<br>- `Media`（系统音频/音乐播放）→ `rhythm_note`（律动音符）+ 赛博 DJ 经验<br>- `HighAPM`（Sizzle Fever 或高频键鼠分钟）→ `spark_ember`（热力火花）+ 键鼠狂人经验 | 仅统计本地白名单分类，单类碎片每日产出上限 `180` 个；职业等级每 `120` 经验升 1 级（解锁称号与轻量吐槽举牌文案，静默模式自动抑制举牌）。 |
| **今日份巨无霸叠层（Daily Tower）** | 当日敲击达成 `1,000 / 3,000 / 5,000 / 10,000` 次里程碑时，发放芝士币（`+15 / +25 / +40 / +80`），`daily_stack_layers` 从 `0` 增至 `4`（双层肉饼 → 流心煎蛋 → 脆培根 → 黄金洋葱圈）。 | 桌宠本体随叠层实时增高，跨日清零当天叠层，永久记录 `max_daily_stack`。 |
| **在线与离线挂机收益** | 在线每 `60s` 结算一次，基础速率 `1.0` 芝士币/分、`1.0` 经验/分。综合倍率：`total_idle_mult = (1.0 + level_bonus + recipe_bonus + affix_idle_bonus) * active_buff_mult`（Buff 倍率封顶 `2.5x`）。离线超过 `5 分钟` 时按在线综合速率的 **55%** 结算，上限 `8 小时`（可被词条扩展至最高 `12 小时`）。 | `level_bonus = (level - 1) * 0.05`，`recipe_bonus = discovered_recipes.len() * 0.04`；防系统时钟回拨（`saturating_sub`）；上线以轻徽章一键领取。 |

### 2.2 辅助循环：既有 `ActivityEvent` 与灵动岛联动（占 20%–30% 产出）

直接复用 `crates/hanbao-core/src/events.rs` 的 `ActivityEvent`，并新增 2 个纯事实事件：

| 事件变体 | 即时奖励 | 限时 Buff / 状态效果 | 节流与日上限 |
| :--- | :--- | :--- | :--- |
| `PomodoroCompleted` | `+30` 芝士币、`+20` 经验、`+5` 逻辑齿轮、盲盒进度 `+150` | 激活 25 分钟 `pomodoro_boost`（挂机倍率 `×1.5`） | 每日最多 12 次 |
| `WordBatchCompleted` | `+15` 芝士币、`+10` 经验、`+3` 逻辑齿轮 | 激活 30 分钟 `word_clarity`（盲盒进度 `×1.2`） | 每日最多 10 次 |
| `HealthCheckIn` | `+10` 芝士币、`+8` 经验 | 激活 20 分钟 `health_vitality`（挂机倍率 `×1.1`） | 每日最多 8 次 |
| `AgentTaskCompleted` | `+5` 芝士币、`+5` 经验、`+2` 逻辑齿轮 | 刷新元气状态 + 轻欢呼气泡 | 冷却 5 分钟 |
| `AppCategoryPulse`（新增） | 推进对应类别 60s 累计器 | 驱动职业经验、碎片产出与 `is_quiet_mode` 切换 | 每 `5s` 聚合发射 |
| `MediaPlaybackPulse`（新增） | 播放中每 60s 产出 `+1` 律动音符 | 桌宠切入轻节拍摇摆态 | 每 `10s` 聚合发射 |

### 2.3 主动轻度日常层：词条化 7 层部件、Shader 异色变异、基因融合炉与每日悬赏

无需新增大量原画，用**部件实例 + 渲染变体（Shader/CSS Filter）+ 词条池**把耐玩度拉升一个量级，并原生兼容 Phase 1 的 7 层纸娃娃管线（`layer: 0..=6`，MVP 先开放 `palette` 与 `hat` 两个可见槽位，其余 5 层数据结构就位）：

#### 1. 部件品质、零美术成本变体（`variant`）与词条池
每次开盲盒或融合都会生成一个独立的 `PartInstance`：
- **基础目录（MVP 最小闭环，后续无缝扩展至 `assets/pet-catalog.json`）**：
  - `palette`（5 套 CSS 变量配色）：`butter`（默认）、`charcoal`（80 币）、`matcha`（80 币）、`strawberry`（80 币）、`cyber`（100 币）。
  - `hat`（4 个头饰，含无头饰 + 3 个内联 SVG）：`hat_none`（默认）、`hat_chef`（120 币）、`hat_crown`（120 币）、`hat_headphones`（120 币）。
- **5 种零原画变体（`variant`）**（纯 CSS/SVG 滤镜实现，零新增位图）：
  - `normal`（常规，基础权重 `76%`）
  - `pastel`（马卡龙柔粉，权重 `12%`，`filter: saturate(0.75) brightness(1.08) hue-rotate(15deg)`）
  - `holo`（全息扫光，权重 `6%`，CSS 渐变高光扫过动画）
  - `glitch`（赛博故障，权重 `4%`，轻量色散偏移描边）
  - `gold`（鎏金限定，权重 `2%`，暖金高光 + 极简星点）
- **4 种品质与轻功能词条（`affixes`）**：
  - `common`（0 词条）、`rare`（1 词条）、`epic`（1–2 词条）、`legendary`（2 词条）。
  - 词条池示例：`idle_coins_pct`（+3%–12% 挂机币）、`chest_speed_pct`（+4%–15% 盲盒进度）、`focus_gear_pct`（+10%–25% 专注碎片）、`offline_cap_mins`（+30–120 分钟离线桶上限）、`variant_luck_pct`（+2%–8% 融合异色概率）。
- **盲盒抽取规则**：
  - 消耗 `unopened_chests -= 1`。
  - 若基础图鉴中仍有未拥有的模板，**前 6 次必优先补齐未解锁模板**（保证早期零挫败）；此后允许抽出重复模板的新 `variant` / 更高 `rarity` 实例，作为**基因融合炉**的优质素材。

#### 2. 基因融合炉（Fusion Oven — 核心货币与废件回收池）
- **配方**：消耗 **3 件未穿戴部件实例** + **30 芝士币** + **10 个任意灵感碎片**。
- **产出规则**：
  - 从 3 件投入部件中随机继承 1 个目标模板（优先继承品质最高者），成品品质至少不低于投入件的最低品质，且有 `35%` 概率升阶。
  - **异色保底（Pity Counter）**：融合自带更高的稀有变体概率（`holo/glitch/gold` 合计 `25%`）；每连续 `10` 次未出稀有变体，第 `10` 次**100% 保底产出 `holo` / `glitch` / `gold` 之一**并清零保底计数。
  - 重复低品质部件也可直接分解为 `+12` 芝士币 + `+2` 热力火花，彻底杜绝背包冗余与货币溢出。

#### 3. 隐藏菜谱、变异图鉴与每日 3 条悬赏订单
- **5 个隐藏菜谱（`Recipe Discovery`）**：穿戴对应 `palette + hat` 首次触发，每个永久 `+4%` 在线挂机倍率：
  - `butter + hat_chef` → 《米其林经典堡》
  - `charcoal + hat_headphones` → 《深夜码农堡》
  - `matcha + hat_crown` → 《皇家抹茶甜点堡》
  - `strawberry + hat_crown` → 《草莓甜心公主堡》
  - `cyber + hat_headphones` → 《赛博音浪堡》
- **变异图鉴（`codex_unlocked`）**：记录所有已点亮的 `(template_id, variant)` 组合；每点亮 `5` 个图鉴格子永久 `+2%` 挂机倍率，并在 Phase 4 直接挂钩 Steam 成就。
- **每日悬赏订单（`daily_bounties`，每天 0 点刷新 3 条）**：例如「今日累计专注 30 分钟」「触发 2 次 Sizzle Fever」「在融合炉合成 1 次部件」「递给伙伴 1 次咖啡」，每完成 1 条奖励 `+40` 芝士币 + `+1` 盲盒或指定碎片。

#### 4. 灵动岛轻社交与异步串门（MVP 本地 NPC 跑通，Phase 5 零重构接真实好友）
- **共鸣伙伴胶囊（灵动岛折叠区 1–3 槽位）**：展示伙伴的当前状态（如“隔壁拉面堡 · 专注 38m”）。点击「递杯咖啡 / 碰拳」消耗 `10` 芝士币，立即触发 **30 分钟 `resonance_boost`（全产出 `×1.5`）**，每日上限 3 次。
- **异步串门便签（`sticky_notes`）**：每天上线或完成悬赏时，伙伴会在桌宠角落留下一张轻量可拖动/可一键关闭的小便签（如“今天的代码没有 Bug！”），并顺手留下 `+15` 芝士币的“串门小费”。
- **无缝演进**：MVP 阶段由内置 3 个本地 NPC 邻居驱动完整状态机与 UI；Phase 5 接入 `hanbao-social` 后，仅替换数据源为真实好友心跳与异步信箱，引擎与前端零返工。

- **升级经验公式**：`exp_to_next(level) = 100 * level`（满额自动升级并保留溢出经验）。

## 3. 持久化 Schema v3 规范（`%APPDATA%\hanbao\pet_state.json`）

将 `hanbao-pet-game` 的 `PetSaveState` 升级为 **`schema_version: 3`**，全部新增字段标注 `#[serde(default)]` 并提供 `migrate_to_v3()`，确保既有 v1 / v2 存档无损升级（旧版 `unlocked_palettes / unlocked_hats` 自动转为 `common + normal` 的 `part_instances`）：

```json
{
  "schema_version": 3,
  "revision": 1,
  "updated_at_ms": 1797384000000,
  "pet_id": "uuid-v4",
  "nickname": "小汉堡",
  "level": 1,
  "exp": 0,
  "cheese_coins": 0,
  "fragments": {
    "focus_gear": 0,
    "slacker_crumb": 0,
    "rhythm_note": 0,
    "spark_ember": 0
  },
  "mood": "chill",
  "equipped_slots": {
    "palette": "inst-butter-default",
    "hat": "inst-hat-none-default"
  },
  "part_instances": [
    {
      "instance_id": "inst-butter-default",
      "template_id": "butter",
      "layer": 0,
      "slot": "palette",
      "rarity": "common",
      "variant": "normal",
      "affixes": [],
      "origin": "starter",
      "created_at_ms": 1797384000000
    }
  ],
  "codex_unlocked": ["butter:normal", "hat_none:normal"],
  "discovered_recipes": [],
  "fusion": {
    "total_fusions": 0,
    "rare_variant_pity": 0
  },
  "career": {
    "focus_xp": 0,
    "leisure_xp": 0,
    "media_xp": 0,
    "apm_xp": 0,
    "equipped_title": "新手汉堡学徒"
  },
  "idle": {
    "last_settled_at": 1797384000,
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
  "daily_bounties": [],
  "social_inbox": {
    "resonance_buff_until": 0,
    "today_resonance_count": 0,
    "sticky_notes": [],
    "visiting_pets": []
  },
  "daily_caps": {
    "date": "2026-12-15",
    "pomodoro_count": 0,
    "word_batch_count": 0,
    "health_count": 0,
    "last_agent_reward_at": 0,
    "milestones_claimed": [],
    "fragment_earned_today": {
      "focus_gear": 0,
      "slacker_crumb": 0,
      "rhythm_note": 0,
      "spark_ember": 0
    }
  }
}
```

> **说明**：`sizzle_heat`、`fever_until`、`is_quiet_mode` 与 `current_app_category` 均为纯运行时瞬态，不落盘，仅在推送给前端的 `PetGameSnapshot` DTO 中携带。每次成功落盘时递增 `revision += 1` 并刷新 `updated_at_ms`。

## 4. 分步工程实施清单（Step 1 – Step 5）

### Step 1：Win32 Raw Input 计数源 + 本地进程分类器（`crates/hanbao-platform`）

1. **Raw Input 键鼠计数（`input_counter.rs`）**：
   - 使用 Windows Raw Input API（`RegisterRawInputDevices`，标志位 `RIDEV_INPUTSINK`）挂载在独立后台线程的隐藏消息窗口（`HWND_MESSAGE`）；非 Windows 平台提供 no-op stub。
   - 键盘维护长度为 256 的本地 `bool` 数组按扫描码去连发，仅「未按下 → 按下」跳变时 `AtomicU32` `+1`，不记录任何键序；鼠标监听左/中/右键按下事件计数。
   - 每 `1500ms` 原子交换增量，非零时向 `ChannelBus` 发送 `ActivityEvent::InputActivitySummary`。
2. **本地进程分类与静默检测（`activity_classifier.rs`）**：
   - 每 `5s` 通过 Win32 `GetForegroundWindow` + `GetWindowThreadProcessId` + `QueryFullProcessImageNameW` 获取当前前台可执行文件名（**不读取窗口标题**），并检查是否处于全屏独占/会议白名单。
   - 通过内置静态白名单表映射为 `AppCategory::{Focus, Leisure, Media, Idle}` 以及 `is_quiet_mode: bool`（匹配常见全屏游戏或 Zoom/Teams/腾讯会议/飞书会议等），仅发送枚举脉冲 `ActivityEvent::AppCategoryPulse`。
3. 两个采集器均由 `hanbao-pro` 插件宿主层在 `pro` 变体启动时拉起，监听 `CancellationToken` 优雅退出；`lite` 与 `community` 变体不启动。

### Step 2：升级 `hanbao-pet-game` 核心引擎与 Schema v3 存储（私有仓 `hanbao-pro`）

在 `hanbao-pet-game/src/` 下保持清晰模块化拆分：

- `schema.rs`：定义 Schema v3 `PetSaveState`、`PartInstance`、`Affix`、`DailyBounty`、`StickyNote`、`PetGameSnapshot`、`ChestOpenResult`、`FusionResult`、`PetGameToast`，以及 `migrate_v1_v2_to_v3()`。
- `catalog.rs`：声明式定义 5 套配色、4 个帽子、5 种 `variant` 权重表、词条池、5 个隐藏菜谱、4 条职业称号阶梯、每日悬赏模板池与 3 个 MVP 本地 NPC 串门伙伴。
- `engine.rs`：**纯内存确定性状态机**（无 I/O，时间与 RNG 种子由外部注入便于单测）：
  - `settle_offline(now_ts)`：结算离线桶（纳入词条扩展上限）、跨日重置阶梯/叠层/日上限并刷新 3 条 `daily_bounties` 与 1 条每日 NPC 串门便签。
  - `on_input_summary(keys, clicks, window_ms, now_ts)`：15/s 封顶、推进 `sizzle_heat` & Fever、按词条与共鸣倍率推进盲盒与里程碑。
  - `on_app_category_pulse(category, is_quiet, now_ts)`：更新 `is_quiet_mode`，按 60s 桶累积 4 类碎片与职业 XP，触达升级阈值解锁新称号。
  - `on_tick(now_ts)`：热度回落、过期 Buff 与共鸣清理、每 60s 结算在线挂机收益、自动升级。
  - `on_activity_event(event, now_ts)`：处理番茄钟/背词/健康打卡/Agent 任务/媒体播放脉冲。
  - `open_chest(rng_seed)`：前 6 次优先未解锁模板，之后产出带 `rarity + variant + affixes` 的 `PartInstance` 并更新 `codex_unlocked`。
  - `fuse_parts(instance_ids: [String; 3], fragment_type, rng_seed)`：校验 3 件未穿戴实例 + 30 币 + 10 碎片，执行升阶与 10 次保底异色判定，记录 `codex_unlocked` 并推进相关悬赏进度。
  - `salvage_part(instance_id)`：分解未穿戴重复件返还 `+12` 币 + `+2` 热力火花。
  - `equip_instance(slot, instance_id)` & `unlock_template(slot, template_id)`：换装自动重算词条总加成并检测隐藏菜谱。
  - `claim_bounty(bounty_id)`、`trigger_resonance(partner_id, now_ts)`、`dismiss_sticky_note(note_id)`。
- `storage.rs`：加载与兼容迁移 `pet_state.json`（损坏时备份 `.bak` 并回退默认档），原子写入时自动递增 `revision` 并更新 `updated_at_ms`。
- `lib.rs`：`PetGameRuntime` 消费 `broadcast::Receiver<ActivityEvent>`，以 `1s` 节拍器驱动 `on_tick`、`30s` 节流存盘，并在退出信号时执行最终落盘。

### Step 3：Tauri `hanbao-pro` 插件 IPC 契约

所有命令均注册在 `hanbao-pro` 插件层（仅 `pro` 变体暴露）：

1. **核心命令（10 个）**：
   - `pet_game_get_state() -> Result<PetGameSnapshot, String>`
   - `pet_game_claim_offline() -> Result<PetGameSnapshot, String>`
   - `pet_game_open_chest() -> Result<ChestOpenResult, String>`
   - `pet_game_equip_instance(slot: String, instance_id: String) -> Result<PetGameSnapshot, String>`
   - `pet_game_unlock_template(slot: String, template_id: String) -> Result<PetGameSnapshot, String>`
   - `pet_game_fuse_parts(instance_ids: Vec<String>, fragment_type: String) -> Result<FusionResult, String>`
   - `pet_game_salvage_part(instance_id: String) -> Result<PetGameSnapshot, String>`
   - `pet_game_claim_bounty(bounty_id: String) -> Result<PetGameSnapshot, String>`
   - `pet_game_trigger_resonance(partner_id: String) -> Result<PetGameSnapshot, String>`
   - `pet_game_dismiss_note(note_id: String) -> Result<PetGameSnapshot, String>`
2. **事件推送规范**：
   - `pet-game:state-changed`：常规输入与热度按 `1500ms` 节流推送；开箱、融合、领赏、换装、升级、触发共鸣时立即推送。
   - `pet-game:toast`：推送轻量 2.5s 自动消失气泡（`chest_ready` / `rare_variant_hit` / `recipe_discovered` / `bounty_done` / `level_up`）；当 `is_quiet_mode === true` 时后端直接抑制非主动操作产生的 toast。

### Step 4：前端覆写层最小闭环（`hanbao-pro` Vite Overlay）

1. **共享类型（`shared/types.ts`）**：补齐 Schema v3 的 `PetGameSnapshot`、`PartInstance`、`FusionResult`、`DailyBounty`、`StickyNote` 与 IPC 封装。
2. **桌宠本体视觉（`pet/`）**：
   - **配色 + 零美术变体管线**：汉堡根容器挂载 `data-palette="..."` 与 `data-variant="normal|pastel|holo|glitch|gold"`，用纯 CSS 变量 + 合成层滤镜/扫光动画（`transform/opacity/filter`）实现异色、全息、故障、鎏金效果，直接兼容后续 7 层 WebP 图层。
   - **槽位与叠层**：保留 `<g data-layer="hat">`（3 顶内联矢量帽）与 `<g data-layer="daily-stack">`（`0..=4` 层夹心动态抬高顶包），以及 `.is-sizzle-fever` 蒸汽动效。
   - **轻交互气泡与串门便签**：仅在非静默态且存在待领离线币/未开盲盒时显示右上角迷你徽章；桌面角落渲染最多 1 张可拖动、一键关闭的伙伴便签（带领取小费按钮）。
3. **灵动岛轻社交共鸣胶囊（通过 `shared/` 只读快照渲染）**：
   - 在灵动岛展开态增加 1 行紧凑的「共鸣伙伴」胶囊条（1–3 个伙伴状态点），点击「递咖啡」调用 `pet_game_trigger_resonance` 激活 30 分钟双倍掉落，无需切窗口。
4. **养成与融合面板（`pet-menu/`，纯 Vanilla TS DOM）**：
   - **总览与悬赏页**：等级、经验、芝士币、4 种灵感碎片、当前职业称号、Sizzle 热度条、盲盒进度（一键开箱）+ 3 条每日悬赏订单卡片。
   - **换装与词条页**：按槽位展示已有 `PartInstance`（带品质色框、变体徽章、词条属性明细），支持穿戴、直购未解锁基础模板、或一键分解多余件。
   - **基因融合炉页**：3 个投料槽 + 碎片选择器 + 醒目的「异色保底进度条（`X / 10`）」+ 融合结果动效卡片。
   - **图鉴与串门页**：5 个隐藏菜谱进度、`(template × variant)` 变异图鉴矩阵、今日份汉堡小票，以及伙伴串门记录。

### Step 5：后续阶段边界声明（本轮明确不做）

编码 Agent 完成上述 MVP 后立即停止扩 scope，以下内容留待既定后续里程碑：
- 7 层纸娃娃全量换型与外部 WebP 贴纸资源生产（按 Phase 1 `hanbao-skin-asset-pipeline-agent-guide.md` 推进，直接复用本轮 `PartInstance` 与 `data-variant` 管线）。
- 真实多端网络联机、好友列表与实时自习室房间（Phase 5 `crates/hanbao-social`，直接接管本轮 `social_inbox` 与共鸣接口）。

## 5. 验收测试与构建检查清单

编码 Agent 提交前必须全部跑通并汇报结果：

1. **`hanbao-pet-game` 单元测试（`cargo test -p hanbao-pet-game`）**：
   - **Schema 兼容迁移**：旧版 `schema_version: 1` 与 `2` 存档无损迁移至 `v3`，原已解锁配色/帽子自动生成合法 `PartInstance` 并点亮基础图鉴；损坏 JSON 自动备份 `.bak` 回退。
   - **阶梯盲盒与防刷**：`100 → 300 → 600 → 1000` 阶梯正确推进，跨日重置阶梯但保留未开盲盒；单秒超 `15` 次输入被截断。
   - **Sizzle Fever & 静默模式**：升温触发 `×1.5` 盲盒进度、60s 到期回落 `30.0`、停手 3s 回落；`is_quiet_mode = true` 时收益正常结算但被动 toast 被抑制。
   - **本地职业与碎片**：4 类 `AppCategoryPulse` 每累计 60s 正确产出对应碎片与职业 XP，并遵守单类每日 `180` 上限。
   - **基因融合炉与保底**：扣减 3 件未穿戴部件 + 30 币 + 10 碎片；禁止投入已穿戴部件；连续 9 次未出稀有变体后第 10 次 100% 触发 `holo/glitch/gold` 并重置 `rare_variant_pity`。
   - **词条汇总、菜谱与每日悬赏**：穿戴带词条实例正确影响挂机倍率/盲盒速度/离线桶上限；5 个隐藏菜谱首次命中 `+4%` 且不重复触发；悬赏达成与领奖状态流转正确。
   - **共鸣与离线桶**：递咖啡触发 30 分钟 `×1.5`（日限 3 次）；离线桶支持词条扩展上限、不足 5 分钟不提示、时钟回拨不 panic。
2. **Rust 多变体编译矩阵**：
   - 公开仓 `cargo check --workspace` 与 `lite` / `community` 变体编译 0 错误、0 新增警告。
   - 私有仓 `hanbao-pro` `pro` 变体编译与 `cargo test --workspace --no-fail-fast` 全绿。
3. **前端构建、隐私与依赖审计**：
   - `npm run build:vite:lite` 产物确认零 `pet`、`pet-menu`、`pro` 游戏代码泄漏；`island/` 零直接引用 `pet/` 或 `pet-menu/`。
   - 审计 `activity_classifier.rs` 与 `input_counter.rs`：确认零 `WH_KEYBOARD_LL`/`WH_MOUSE_LL` 调用、零窗口标题与键码落盘/外发。
   - 审计所有 `Cargo.toml` 与 `package.json`：零 `AGPL` 依赖，且 `hanbaodesktop` 公开仓各 crate 零反向依赖 `hanbao-pet-game`。

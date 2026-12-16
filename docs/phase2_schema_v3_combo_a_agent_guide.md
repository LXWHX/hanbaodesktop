# Hanbao Pro Phase 2 实施指南：Schema v3 完备化、4 条货币黑洞与组合 A 玩法融合（Agent 执行版）

> **基线锚点**：基于 `hanbao-pro` 提交 `1a16419`（`v1.1.0`）与 `vendor/hanbaodesktop` 公开底座仓。
> **核心目标**：在**完全保留 `1a16419` 已落地去通胀底盘与 7 层纸娃娃管线**的前提下，完成：
> 1. **Step 0**：修复 `1a16419` 中前端 5 档叠层截断与清单加载缓存 2 个小缺陷；
> 2. **Step 1**：补齐 Schema v3 云存档字段（`revision`、`updated_at_ms`）与组合 A 扩展数据结构（全量向下兼容 `1a16419` 存档）；
> 3. **Step 2**：落地 **4 条货币黑洞**（铁板火候、保温箱、特调酱料台、菜谱升星），并将特调酱料台直接对接 `paper-doll-rig.ts` 现成的 `data-variant` 实现零美术增量异色染色；
> 4. **Step 3**：落地**组合 A 无感被动层**（Rust 本地进程白名单分类 + 全屏/会议自动静默 + 桌面职业与碎片产出）；
> 5. **Step 4–5**：落地**每日悬赏 + 灵动岛轻社交共鸣/异步便签预埋**（Phase 2 本地 NPC 驱动，Phase 5 直接无缝切换 `crates/hanbao-social`）。

## 1. 硬约束与架构红线（严禁违反）

1. **已定型去通胀底盘不可破坏**：严禁改动 `crates/hanbao-pet-game/src/engine.rs` 与 `catalog.rs` 中已定型的核心常量：
   - `BASE_IDLE_COINS_PER_MIN = 0.4`、`BASE_IDLE_EXP_PER_MIN = 0.5`、`OFFLINE_RATE_RATIO = 0.5`（仅可经由保温箱黑洞温和提升至最高 `0.65`）
   - `LEVEL_BONUS_PER_LEVEL = 0.02`、`MAX_LEVEL_BONUS = 0.60`、`exp_to_next = 150 * lv^1.6`
   - 盲盒双门控：`CHEST_COOLDOWN_SECS = 45 * 60`、`MAX_CHEST_SLOTS = 3`、`DAILY_CHEST_CAP = 12`、首箱 `300` 次、后续 `1,500` 次、稀有度权重 `62 / 26 / 10 / 2`、10 抽史诗 / 30 抽未拥有传说保底、重复返还 `35%`
   - `FEVER_DURATION_SECS = 45`、`FEVER_COOLDOWN_SECS = 120`（Fever 仅掉币不加速盲盒）
   - `DAILY_MILESTONES` 5 档：`3,000 / 8,000 / 18,000 / 35,000 / 60,000`
2. **双仓边界严格单向**：
   - 公开仓 `vendor/hanbaodesktop` 仅允许在 `hanbao-core` 新增纯事实枚举/事件 `ActivityEvent::AppCategoryPulse` 与在 `hanbao-platform` 新增纯本地分类采集器 `activity_classifier.rs`，**绝不**引入任何游戏逻辑或反向依赖 `hanbao-pet-game`。
   - 所有游戏引擎、4 条黑洞、染色、悬赏、社交预埋与 IPC 命令全部留在 `hanbao-pro` 私有仓。
3. **变体隔离与零泄漏**：`lite` 与 `community` 变体不启动 `activity_classifier`、不包含任何 `pro` 游戏代码；`npm run build:vite:lite` 产物零泄漏。
4. **技术栈与协议红线**：前端保持纯 Vanilla TypeScript + SVG + CSS（零 React/Vue）；Rust 与前端零 `AGPL` 依赖；`island/`、`pet/`、`pet-menu/` 三窗口零直接互相 import，跨窗口通信仅走 `shared/types.ts` 契约与 Tauri 事件。
5. **隐私与办公免打扰红线**：
   - `activity_classifier.rs` **严禁读取或记录窗口标题原文、按键内容、键码序列或剪贴板**，仅读取前台进程可执行文件名并经本地静态白名单映射为 4 个枚举值。
   - 检测到全屏独占应用或音视频会议进程时，设置 `is_quiet_mode = true`：收益照常结算，但后端抑制所有非主动操作产生的 `pet-game:toast` 与吐槽气泡。

## 2. Step 0：顺手修复 `1a16419` 的 2 个小缺陷

在进入 Phase 2 主线前，先提交一笔干净的修补：

1. **统一 5 档今日叠层上限**（对齐 `catalog.rs` 的 `DAILY_MILESTONES` 5 档）：
   - `frontend-pro/pet-renderer/index.ts` 第 63、80、117 行：将 `Math.min(4, ...)` 改为 `Math.min(5, ...)`。
   - `frontend-pro/pet-renderer/paper-doll-rig.ts` 第 658、684 行：将 `Math.min(4, ...)` 改为 `Math.min(5, ...)`，并确认第 5 档（`宇宙巨无霸顶盖`）在 `dailyStackLayer` 中有对应叠层渲染与顶包抬高。
   - `frontend-pro/pet-menu-ext/index.ts` 第 133 行：将 `叠层 ${snap.daily_receipt.daily_stack_layers}/4` 改为 `/5`。
2. **修复 `loadPetCatalog()` 失败后永久缓存空清单**：
   - `frontend-pro/pet-renderer/catalog-loader.ts` 第 74 行：在 `.catch(...)` 中先执行 `cachedManifestPromise = null;` 再返回兜底空对象，确保启动瞬间偶发 fetch 失败时后续调用可正常重试。

## 3. Step 1：Schema v3 完备化与云存档字段预埋

在 `crates/hanbao-pet-game/src/schema.rs` 保持 `PET_SAVE_SCHEMA_VERSION = 3`，在 `PetSaveState` 上以 `#[serde(default)]` 增量扩展以下字段（确保 `1a16419` 与更早 `v1/v2` 存档 100% 无损加载）：

### 3.1 云存档与同步元数据（`PetSaveState` 顶层）
- `pub revision: u64`（默认 `0`；每次 `save_pet_state_atomic` 写盘前由引擎/运行时自增 `+1`）
- `pub updated_at_ms: i64`（默认 `0`；每次状态变更写盘时刷新为当前 UTC 毫秒时间戳）

### 3.2 4 条货币黑洞与异色染色存档结构
```rust
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum CosmeticVariant {
    Normal,
    Pastel,
    Holo,
    Glitch,
    Gold,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct KitchenUpgradesSave {
    pub griddle_heat_lv: u8,                     // 铁板火候 0..=10
    pub warmer_lv: u8,                           // 保温箱 0..=5
    pub sauce_pity_count: u32,                   // 特调酱料台异色保底计数（满 8 必出未拥有高稀有变体）
    pub total_sauce_brews: u64,                  // 累计调酱次数
    pub recipe_stars: HashMap<String, u8>,       // 已发现菜谱星级 1..=5（缺省按 1 星计）
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct VariantCollectionSave {
    /// 每个 item_id 已解锁的变体列表（normal 随本体默认拥有，不强制落盘）
    pub unlocked_variants: HashMap<String, Vec<CosmeticVariant>>,
    /// 每个槽位（7 槽位）当前生效的染色变体，缺省为 Normal
    pub equipped_variants: HashMap<String, CosmeticVariant>,
    /// 已点亮的 "(item_id):(variant)" 图鉴集合（如 "hat_chef:holo"）
    pub variant_codex: Vec<String>,
}
```

### 3.3 组合 A：本地职业、碎片、每日悬赏与异步社交预埋
```rust
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct FragmentWallet {
    pub focus_gear: u64,     // 逻辑齿轮（Focus 专注产出）
    pub slacker_crumb: u64,  // 摸鱼碎屑（Leisure 休闲产出）
    pub rhythm_note: u64,    // 律动音符（Media 音频产出）
    pub spark_ember: u64,    // 热力火花（Sizzle Fever / 高频键鼠产出）
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CareerSave {
    pub fragments: FragmentWallet,
    pub daily_fragments_earned: FragmentWallet, // 跨日清零，单类日上限 120
    pub focus_xp: u64,
    pub leisure_xp: u64,
    pub media_xp: u64,
    pub apm_xp: u64,
    pub equipped_title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DailyBountySave {
    pub id: String,
    pub kind: String,        // "focus_mins" | "fever_count" | "sauce_brew" | "resonance_send" | "taps_count"
    pub label: String,
    pub target: u64,
    pub progress: u64,
    pub reward_coins: u64,
    pub reward_fragment_kind: String,
    pub reward_fragments: u64,
    pub claimed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct StickyNoteSave {
    pub note_id: String,
    pub author_name: String,
    pub message: String,
    pub tip_coins: u64,
    pub tip_claimed: bool,
    pub created_at: i64,
    pub pos_x: i32,
    pub pos_y: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SocialInboxSave {
    pub resonance_buff_until: i64,     // 递咖啡触发的 30 分钟 ×1.5 共鸣截止时间戳
    pub today_resonance_count: u32,    // 每日上限 3 次，跨日清零
    pub sticky_notes: Vec<StickyNoteSave>,
}
```

### 3.4 `storage.rs` 规范化升级
- 在 `normalize_loaded_state()` 中补齐：`griddle_heat_lv.min(10)`、`warmer_lv.min(5)`、`equipped_variants` 仅保留该槽位当前已解锁装扮所拥有的合法变体（否则回退 `Normal`）、`recipe_stars` 仅保留已发现菜谱且 `clamp(1, 5)`。
- 在 `save_pet_state_atomic()` 调用前（`PetGameRuntime` 落盘路径）统一执行 `state.revision = state.revision.saturating_add(1)` 与 `state.updated_at_ms = now_unix_ms()`。

## 4. Step 2：4 条货币黑洞与特调酱料台数值规格

在 `crates/hanbao-pet-game/src/catalog.rs` 与 `engine.rs` 实现以下 4 条核心货币黑洞，所有公式保持确定性、无膨胀失控：

| 黑洞模块 | 等级/范围 | 消耗公式 | 收益与玩法联动 |
| :--- | :--- | :--- | :--- |
| **1. 铁板火候 (`griddle_heat`)** | `Lv 0..=10` | `cost(next_lv) = [300, 500, 800, 1200, 1800, 2600, 3600, 4800, 6200, 8000]` 芝士币 | 每级令 Sizzle Fever 掉币效率 `+10%`（满级 `2.0×`），且今日叠层里程碑金币 `+8%/级`（满级 `+80%`）。不触碰 `0.4 币/分` 基础挂机线。 |
| **2. 保温箱 (`warmer`)** | `Lv 0..=5` | `cost(next_lv) = [500, 1200, 2500, 5000, 10000]` 芝士币 | 每级令离线收益上限 `+1 小时`（`8h → 13h`），离线折算率从 `0.50×` 提升 `+0.03×/级`（满级 `0.65×`）。 |
| **3. 特调酱料台 (`sauce_station`)** | 对任意已解锁非默认 7 层装扮调制 | 每次固定消耗 `180` 芝士币 + `12` 个指定/任意灵感碎片 | 从 `{pastel: 45%, holo: 30%, glitch: 17%, gold: 8%}` 抽取 1 种染色变体：<br>- **8 抽异色保底**：若连续 `7` 次未出未拥有的高稀有变体（`holo / glitch / gold`），第 `8` 次 **100% 保底产出 1 种该件未拥有的高稀有变体**（若该件高稀有全满则改为全池保底）；<br>- **重复染色返还**：抽到该件已拥有的变体时返还 `60` 芝士币，且保底计数 `+1`；<br>- **图鉴长线加成**：每新点亮 1 个 `variant_codex` 格子，永久提供 `+0.5%` 挂机倍率（总上限 `+25%`）。 |
| **4. 菜谱升星 (`recipe_stars`)** | 已发现菜谱 `1★..=5★` | 升至 `2★ / 3★ / 4★ / 5★` 分别消耗 `600 / 1800 / 4500 / 10000` 芝士币 + `15 / 30 / 50 / 80` 灵感碎片 | 原有 1★ 隐藏菜谱提供 `+4%` 挂机倍率；每升 1 星额外 `+2%`（5★ 达 `+12%`），9 个菜谱满星总加成封顶清晰可控。 |

> **挂机综合倍率更新公式**：
> `total_idle_mult = (1.0 + level_bonus + recipe_star_bonus + codex_bonus) * active_buff_mult`
> 其中 `level_bonus <= 0.60`、`codex_bonus = (variant_codex.len() as f64 * 0.005).min(0.25)`、`active_buff_mult <= 2.5`（含番茄钟、健康打卡与共鸣递咖啡）。

## 5. Step 3：组合 A 无感被动层（本地进程白名单 + 自动静默）

### 5.1 公开底座仓（`vendor/hanbaodesktop`）最小纯事实改动
1. **`crates/hanbao-core/src/events.rs`**：
   - 新增枚举 `AppCategory { Focus, Leisure, Media, Idle }`（`Serialize, Deserialize, Clone, Copy, PartialEq, Eq`）。
   - 在 `ActivityEvent` 新增变体：`AppCategoryPulse { category: AppCategory, is_quiet_mode: bool, elapsed_secs: u32 }`。
2. **`crates/hanbao-platform/src/activity_classifier.rs`**（非 Windows 平台提供 no-op stub）：
   - 独立后台异步任务，每 `5s` 轮询一次当前前台窗口所属进程名（`GetForegroundWindow` → `GetWindowThreadProcessId` → `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` → `QueryFullProcessImageNameW`，仅取 `Path::file_name()` 小写字符串，**绝不读取窗口标题**）。
   - 静态白名单分类：
     - `Focus`：`code.exe`, `cursor.exe`, `windsurf.exe`, `idea64.exe`, `clion64.exe`, `rustrover64.exe`, `devenv.exe`, `windowsterminal.exe`, `wt.exe`, `powershell.exe`, `obsidian.exe`, `notion.exe`, `winword.exe`, `excel.exe`, `powerpnt.exe`, `wps.exe`, `typora.exe`。
     - `Media`：`cloudmusic.exe`, `qqmusic.exe`, `spotify.exe`, `foobar2000.exe`, `potplayermini64.exe`, `vlc.exe`。
     - `Leisure`：`chrome.exe`, `msedge.exe`, `firefox.exe`, `bilibili.exe`, `wechat.exe`, `qq.exe`, `discord.exe`, `telegram.exe`, `steam.exe`。
     - 其余归为 `Idle`。
   - 静默模式判定（`is_quiet_mode = true`）：前台进程命中会议白名单（`zoom.exe`, `teams.exe`, `ms-teams.exe`, `wemeetapp.exe`, `feishu.exe`, `dingtalk.exe`）或检测到全屏窗口（前台窗口矩形覆盖所在显示器 `MONITORINFO.rcMonitor` 且非桌面壳进程 `explorer.exe`）。
   - 经 `ChannelBus` 发布 `ActivityEvent::AppCategoryPulse`，监听 `CancellationToken` 优雅退出。

### 5.2 私有扩展仓接入（`app-pro/src/extension.rs` & `engine.rs`）
1. 在 `app-pro/src/extension.rs` 的 `on_setup()` 中，紧随 `start_input_counter_task` 启动 `start_activity_classifier_task(state.bus.clone(), self.cancel.clone())`（确保 `lite`/`community` 零启动）。
2. 在 `crates/hanbao-pet-game/src/engine.rs` 新增瞬态字段 `is_quiet_mode: bool`、`current_app_category: AppCategory`、`category_sec_acc: [u32; 4]`：
   - 收到 `AppCategoryPulse` 更新 `is_quiet_mode` 与 `current_app_category`；同类别累计满 `60s` 时产出 `+1` 对应碎片（遵守单类每日 `120` 上限）与 `+1` 对应职业 XP；每完成 1 次 Sizzle Fever 额外产出 `+2` `spark_ember` 与 `+5` `apm_xp`。
   - 4 条职业阶梯（每累计 `120 / 400 / 1000 / 2500` XP 解锁新称号）：极客主厨、摸鱼观察员、赛博 DJ、键鼠狂人。
   - 当 `is_quiet_mode == true` 时，`on_input_summary` / `on_tick` / `on_app_category_pulse` 产生的被动 `toasts` 自动过滤清空（玩家主动点击开箱/染色/领赏仍正常反馈）。

## 6. Step 4：每日悬赏、轻社交预埋与 Tauri IPC 契约

### 6.1 每日悬赏与本地 NPC 串门（`engine.rs`）
- **每日 3 条悬赏（`daily_bounties`）**：跨日结算时基于日期哈希确定性抽取 3 条（覆盖专注分钟数、触发 Fever 次数、敲击次数、特调酱料或递咖啡），进度在对应事件发生时自动累加；完成后点击领取获得 `40–80` 芝士币 + `8–15` 对应碎片。
- **共鸣伙伴（MVP 3 位内置 NPC 邻居：`隔壁拉面堡`、`夜宵薯条君`、`冰美式打工人`）**：
  - 随本地时间段展示拟真状态（如上午/下午显示“正在专注”，午休/晚间显示“摸鱼中”）。
  - 玩家点击「递杯咖啡」消耗 `10` 芝士币，激活 30 分钟 `resonance_boost`（挂机与敲击溢出收益 `×1.5`，纳入 `active_buff_mult` 封顶 `2.5×`），每日限 `3` 次。
- **异步串门便签（`sticky_notes`）**：每日首次上线自动收到 1 张来自 NPC 邻居的鼓励/吐槽便签（附带 `+15` 芝士币串门小费），可一键收下小费并关闭，桌面最多同时保留 1 张。

### 6.2 `app-pro/src/plugin.rs` 新增 7 个 Tauri 命令
在现有 5 个命令基础上追加注册（全部遵循 `emit_game_updates(&app, &snapshot, toasts)`）：
1. `pet_game_upgrade_sink(sink_kind: String) -> Result<PetGameSnapshot, String>`（`"griddle_heat"` | `"warmer"`）
2. `pet_game_brew_variant(slot: String, item_id: String, fragment_kind: String) -> Result<SauceBrewResult, String>`
3. `pet_game_equip_variant(slot: String, variant: CosmeticVariant) -> Result<PetGameSnapshot, String>`
4. `pet_game_star_recipe(recipe_id: String) -> Result<PetGameSnapshot, String>`
5. `pet_game_claim_bounty(bounty_id: String) -> Result<PetGameSnapshot, String>`
6. `pet_game_trigger_resonance(partner_id: String) -> Result<PetGameSnapshot, String>`
7. `pet_game_dismiss_note(note_id: String) -> Result<PetGameSnapshot, String>`

同时在 `PetGameSnapshot` 中补齐：`revision`、`updated_at_ms`、`is_quiet_mode`、`current_app_category`、`kitchen_upgrades`、`fragments`、`career`、`unlocked_variants`、`equipped_variants`、`variant_codex`、`daily_bounties`、`social_inbox`、`resonance_partners`。

## 7. Step 5：前端覆写层增量接入（零重绘、纯 Vanilla TS）

1. **共享类型（`frontend-pro/pet-renderer/pro-types.ts`）**：同步扩充 `ProPetGameSnapshot` 与 `SauceBrewResult` 类型定义。
2. **桌宠渲染器（`frontend-pro/pet-renderer/index.ts` & `paper-doll-rig.ts`）**：
   - 将 `snapshot.equipped_variants[slot]` 直接透传给 `PaperDollRig` 已有的 `data-variant` 属性（无需重写任何 CSS filter，开箱即用 `pastel / holo / glitch / gold` 视觉表现）。
   - 在 `pet-renderer` 外层阶段容器支持最多 1 张紧凑可关闭的「串门便签」轻浮层（`is_quiet_mode === true` 时自动隐藏），点击“收下小费”调用 `pet_game_dismiss_note`。
3. **衣柜抽屉（`frontend-pro/pet-menu-ext/wardrobe-drawer.ts`）**：
   - 已解锁装扮卡片新增一行紧凑的「变体圆点选择器」（仅高亮已染出的 `normal / pastel / holo / glitch / gold`），点击直接调用 `pet_game_equip_variant` 切换染色，并保留试穿预览联动。
4. **养成菜单（`frontend-pro/pet-menu-ext/index.ts`）**：
   - 保持轻量紧凑布局，划分为 4 个清晰 Tab：
     - **总览与悬赏**：等级/经验、芝士币与 4 种碎片、当前职业称号、静默态指示灯、盲盒充能/开箱、3 条每日悬赏领奖卡。
     - **7 层衣柜**：复用现有 `wardrobe-drawer.ts`（带染色变体切换）。
     - **灶台与酱料台**：铁板火候升级、保温箱升级、特调酱料台（选择已解锁装扮 + 选择碎片 + 醒目 `X / 8` 异色保底进度条 + 一键调酱）。
     - **菜谱与图鉴**：9 个隐藏菜谱展示与 1★–5★ 升星按钮、变异图鉴收集度与当前加成、今日 5 档汉堡小票。
5. **灵动岛共鸣胶囊（通过 `shared/types.ts` 只读事件，严禁跨窗 import）**：
   - 在灵动岛展开面板底部预留 1 行紧凑「共鸣伙伴」状态条（展示 1–3 个伙伴状态点与「递咖啡」按钮），点击直接 invoke `plugin:hanbao-pro|pet_game_trigger_resonance`，全程不切窗口。

## 8. 验收测试与构建检查清单

编码 Agent 完成后必须逐项跑通并汇报结果：

1. **`hanbao-pet-game` 单元测试（`cargo test -p hanbao-pet-game`）**：
   - **旧档无损迁移**：加载 `1a16419` 的 `schema_version: 3` 旧 JSON（不含 `revision`、`kitchen_upgrades`、`career` 等新字段）以及 `v1/v2` JSON，均无损升级且 `normalize_loaded_state` 通过；每次写盘 `revision` 严格递增且 `updated_at_ms > 0`。
   - **4 条货币黑洞**：铁板火候 Lv 0→10 费用与 Fever/叠层加成正确；保温箱 Lv 0→5 正确提升离线时长（8h→13h）与折算率（0.50→0.65）；菜谱升星 1★→5★ 费用校验与挂机加成计算正确。
   - **特调酱料台与 8 抽保底**：扣减 180 币 + 12 碎片；禁止对未解锁件或默认件染色；连续 7 次未出高稀有变体后第 8 次 100% 出 `holo/glitch/gold` 并重置 `sauce_pity_count`；重复变体正确返还 60 币；点亮 `variant_codex` 正确叠加 `+0.5%/格`（封顶 `+25%`）。
   - **桌面行为与静默模式**：`AppCategoryPulse` 每 60s 正确产碎片与职业 XP、遵守单类每日 `120` 上限；`is_quiet_mode = true` 时收益照算但被动 toast 被抑制。
   - **每日悬赏与轻社交**：跨日刷新 3 条悬赏与 1 张 NPC 便签；递咖啡扣 10 币激活 30 分钟 `×1.5` 共鸣且日限 3 次；收下便签小费不重复发放。
2. **多变体 Rust 编译与测试矩阵**：
   - 公开仓 `cargo check --workspace`、`lite` / `community` 变体 0 错误 0 警告。
   - 私有仓 `hanbao-pro`：`cargo test --workspace --no-fail-fast` 全绿；`scripts/build-pro.ps1` 打包通过。
3. **前端、隐私与依赖审计**：
   - `frontend-pro/**/*.ts` 执行 `tsc --noEmit` 0 错误；`npm run build:vite:lite` 零 `pro` 代码泄漏。
   - 确认 5 档叠层在渲染器与小票中均正常显示（无 `4` 截断）；确认 `loadPetCatalog()` 失败后可重试。
   - 审计 `activity_classifier.rs`：零窗口标题读取、零键码记录、零网络外发；审计全部 `Cargo.toml` / `package.json`：零 `AGPL` 依赖、公开仓零反向依赖 `hanbao-pet-game`。

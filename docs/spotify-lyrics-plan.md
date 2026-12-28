# 实施计划：Spotify 实时歌词 + 中文翻译 / 日文罗马音（混合形态）

> 目标：在 Hanbao Desktop 中构建零登录门槛、低开销、多源级联的 **Windows SMTC / Spotify 实时歌词与翻译/日文罗马音系统**，采用「**灵动岛媒体控制中枢 + 可选按需独立桌面歌词浮窗 + 桌宠听歌联动**」的混合形态。

---

## 0. 工程红线与设计约束

本计划严格遵循仓库 [AGENTS.md](file:///E:/个人网站/hanbaodesktop/AGENTS.md) 中的所有红线：

1. **开源协议隔离（零 GPL/AGPL）**：不复制 `BetterLyrics` / `LrcApi` / `YesPlayMusic` / `Spicy Lyrics` / `Beautiful Lyrics` 的任何代码；仅参考 MIT / Apache-2.0 设计思路（如 `LRCLIB`、`LDDC`、`Lyricify-Lyrics-Helper`），如新增外部库需同步更新 [THIRD_PARTY_NOTICES.txt](file:///E:/个人网站/hanbaodesktop/THIRD_PARTY_NOTICES.txt)。
2. **零 C / OpenSSL 重依赖**：所有 HTTP 请求复用 [winhttp.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-modules/src/winhttp.rs)；持久化复用基于 `winsqlite3.dll` 的 [sqlite.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-storage/src/sqlite.rs)；新增 Rust crate 仅限纯 Rust + MIT/Apache-2.0。
3. **未开启零开销**：`media-smtc` 模块默认关闭，通过 `ModuleRegistry`（`CancellationToken`）热启停；独立桌面歌词浮窗（`lyrics-overlay`）**不在启动时预创建**，开启时在异步上下文按需创建，关闭时直接 `close()` 销毁释放 WebView2 内存。
4. **非抢占焦点原则（No-Activate）**：桌面歌词浮窗默认 `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` + `MA_NOACTIVATE`；灵动岛内仅在手动搜索歌词输入框聚焦时调用 `set_island_input_active(true)`，失焦即恢复 `false`。
5. **双形态与全皮肤同步**：同步灵动岛（`island`）、桌宠悬浮窗（`pet` 听歌 `humming` 心情 + 轨道环展示）以及桌面歌词浮窗（`lyrics-overlay`），全量接入 `applyBurgerTheme` + `pet_palette_changed` + `pet-game:state-changed`（覆盖 8 套基础皮肤与 Pro 限定皮肤）。
6. **变更后打包验证**：完成代码改动并跑通测试后，执行 `npm run tauri build` 生成最新 `.exe` 与安装包。

---

## 1. 已确认的设计决策

> [!NOTE]
> 以下 2 项已由用户确认锁定：

1. **日文汉字 → 罗马音自动补救引擎（方案 A — 已锁定）**：
   - 使用纯 Rust crate **`ib-romaji`**（MIT，开启默认 `compress-words`，零 C 依赖），完全离线开箱即用（安装包约 `+4.8 MB`）。
   - 仅当歌词源（网易云 `romalrc` / QQ `roma`）未提供罗马音且原文检测到假名（日文）时触发自动注音，并写入 SQLite `lyrics_cache` 永久复用。
2. **中文翻译策略（方案 B — 已锁定）**：
   - **源站人工翻译优先**：优先展示 QQ 音乐（`trans`）和网易云（`tlyric`）自带的官方/社区人工中文翻译（覆盖绝大部分热门日/英/韩歌曲，质量远高于机翻）。
   - **按需机翻兜底**：对于冷门、刚发行或仅 LRCLIB 命中的无翻译曲目，**默认不自动调用机翻**；在灵动岛媒体卡提供「**机翻本曲**」按钮（按需整曲批量翻译并永久缓存到 SQLite），设置页同步支持填入自定义 OpenAI 兼容 / DeepL Key 或手动开启自动机翻。

---

## 2. 总体架构与数据流

```mermaid
flowchart LR
    SMTC["Windows SMTC (WinRT)<br/>Spotify / 网易云 / QQ 等"] --> Clock["时钟与漂移补偿引擎<br/>(事件驱动 + 本地插值 + 零进度降级)"]
    Clock --> Mod["MediaSmtcModule"]
    Mod --> Cache["SQLite HistoryDb<br/>lyrics_cache 表"]
    Mod --> Cascade["多源级联检索 (winhttp.rs)<br/>QQ音乐 → 网易云 → LRCLIB"]
    Cascade --> Merge["LRC 解析 & 三轨对齐<br/>orig / trans / roma"]
    Merge --> Enrich["缺失补救管线<br/>日文罗马音 + 批量中文翻译"]
    Enrich --> Cache
    Mod --> Bus["ChannelBus (AppEvent)"]
    Mod --> PetMood["PetSignalCoordinator<br/>humming / listening"]
    Bus --> Island["灵动岛 (island)<br/>胶囊芯片 + 完整媒体歌词卡"]
    Bus --> Pet["桌宠窗 (pet)<br/>听歌心情 + 轨道环摘要"]
    Bus --> Overlay["独立桌面歌词浮窗 (lyrics-overlay)<br/>按需创建 / 鼠标穿透锁定"]
```

---

## 3. 数据契约与存储变更设计

### 3.1 核心 DTO 与配置（`hanbao-core` & `types.ts`）

- **[MODIFY] [crates/hanbao-core/src/events.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-core/src/events.rs)** & **[lib.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-core/src/lib.rs)**
- **[MODIFY] [apps/desktop/src/shared/types.ts](file:///E:/个人网站/hanbaodesktop/apps/desktop/src/shared/types.ts)**

新增结构：
```rust
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MediaTimelineMode {
    SmtcSynced,    // SMTC 返回有效进度 + LastUpdatedTime 插值
    LocalFallback, // Spotify 进度恒为 0/冻结时的本地起播计时降级
    Static,        // 无同步时间轴（纯文本歌词）
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LyricLineDto {
    pub time_secs: f64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trans: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roma: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LyricCandidateDto {
    pub provider: String,          // "qq" | "netease" | "lrclib"
    pub provider_track_id: String,
    pub title: String,
    pub artist: String,
    pub duration_secs: Option<f64>,
    pub has_trans: bool,
    pub has_roma: bool,
    pub score: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MediaSmtcPayload {
    pub has_session: bool,
    pub track_key: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source_app: String,
    pub playback_status: String,   // "playing" | "paused" | "stopped"
    pub is_music: bool,
    pub is_ad_or_podcast: bool,
    pub cover_data_url: Option<String>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub position_updated_at_ms: u64,
    pub timeline_mode: MediaTimelineMode,
    pub offset_ms: i32,
    pub lyrics_status: String,     // "idle" | "loading" | "synced" | "plain" | "not_found" | "skipped"
    pub lyrics_provider: Option<String>,
    pub trans_source: Option<String>, // "provider" | "auto_translate" | "custom_api"
    pub roma_source: Option<String>,  // "provider" | "local_engine"
    pub has_trans: bool,
    pub has_roma: bool,
    pub lines: Vec<LyricLineDto>,
    pub candidates: Vec<LyricCandidateDto>,
    pub show_trans: bool,
    pub show_roma: bool,
    pub overlay_enabled: bool,
    pub overlay_locked: bool,
    pub updated_at_ms: u64,
}
```

- **[MODIFY] [crates/hanbao-core/src/config.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-core/src/config.rs)**：
  - 将 `"media-smtc"` 加入 `default_page_order()`、`ALLOWED_ORBIT_TUNNEL_MODULES` 与 `ALLOWED_ORBIT_RING_MODULES`。
  - 在 `AppRuntimeState` 补充桌面歌词浮窗位置字段（`lyrics_overlay_anchor: Option<(i32, i32)>`、`lyrics_overlay_ratio_x: f64`、`lyrics_overlay_ratio_y: f64`），支持多屏记忆。
  - `modules["media-smtc"].settings` 承载模块级配置：`session_policy`（`music_first` / `spotify_only` / `auto`）、`show_trans`（默认 `true`）、`show_roma`（默认 `true`）、`auto_translate`（默认 `false`，按需手动点「机翻本曲」）、`auto_romaji`（默认 `true`）、`translate_engine`（`free` / `openai_compat` / `deepl` / `off`）、`translate_endpoint`、`translate_api_key`、`translate_model`、`overlay_enabled`（默认 `false`）、`overlay_locked`（默认 `false`）、`overlay_font_size`、`overlay_opacity`、`overlay_max_lines`。

### 3.2 SQLite 歌词持久化缓存（`hanbao-storage`）

- **[MODIFY] [crates/hanbao-storage/src/sqlite.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-storage/src/sqlite.rs)**：
  - 在 `HistoryDb::open` 中新增 `lyrics_cache` 表：
    ```sql
    CREATE TABLE IF NOT EXISTS lyrics_cache (
        track_key TEXT PRIMARY KEY,
        title TEXT NOT NULL,
        artist TEXT NOT NULL,
        duration_secs REAL NOT NULL DEFAULT 0,
        provider TEXT NOT NULL,
        provider_track_id TEXT NOT NULL DEFAULT '',
        raw_lrc TEXT NOT NULL,
        trans_lrc TEXT,
        roma_lrc TEXT,
        trans_source TEXT,
        roma_source TEXT,
        offset_ms INTEGER NOT NULL DEFAULT 0,
        manual_pinned INTEGER NOT NULL DEFAULT 0,
        updated_at_ms INTEGER NOT NULL,
        last_accessed_ms INTEGER NOT NULL
    );
    CREATE INDEX IF NOT EXISTS idx_lyrics_last_accessed
        ON lyrics_cache(last_accessed_ms DESC);
    ```
  - 提供方法：`get_lyrics_cache`、`upsert_lyrics_cache`、`update_lyrics_offset`、`delete_lyrics_cache`、`clear_lyrics_cache`、`prune_lyrics_cache`（保留最近 500 首或手选固定条目）。

---

## 4. 分阶段实施路线图

### Phase 0：本机 Spotify SMTC 快速验证（约 0.5 小时）
- 在 `crates/hanbao-modules` 中以 `#[ignore]` 集成测试运行一次本机 SMTC 读取，实测当前环境 Spotify 客户端的 `SourceAppUserModelId`、`GetTimelineProperties()`（`Position`/`EndTime`/`LastUpdatedTime` 是否有值）以及封面流格式，为 `smtc.rs` 的补偿阈值提供真实基准数据。

---

### Phase 1：后端核心 + 灵动岛完整媒体歌词卡 + 桌宠双形态联动（约 4 人日）

#### 1.1 `media-smtc` 模块拆分实现（`crates/hanbao-modules/src/media_smtc/`）
- **[NEW] `crates/hanbao-modules/src/media_smtc/mod.rs`**：
  - 实现 `Module` trait（`id: "media-smtc"`、`default_enabled: false`、`category: ModuleCategory::Productivity`、`icon: "lyrics"`）。
  - 通过 `mpsc::UnboundedSender<MediaCommand>` 接收控制/选词/偏移/刷新/配置更新指令；严格监听 `cancel.cancelled()` 退出，退出时撤销 WinRT 事件回调并释放任务。
- **[NEW] `crates/hanbao-modules/src/media_smtc/smtc.rs`**：
  - 订阅 WinRT `CurrentSessionChanged`、`MediaPropertiesChanged`、`PlaybackInfoChanged`、`TimelinePropertiesChanged`，辅以 1s 低频兜底检查，确保切歌/暂停 < 100ms 响应。
  - **会话策略过滤**：`music_first` 优先锁定 `Spotify.exe`、`cloudmusic.exe`、`QQMusic.exe`、`AppleMusic` 等音乐应用，避免刷网页视频抢占歌词；`spotify_only` 仅追踪 Spotify。
  - **Spotify 时钟与容错引擎**：
    - 切歌瞬间（`track_key` 变化）立即清零本地时钟，屏蔽旧曲目残余 `Position` 脏包；
    - 当处于 `Playing` 且 `EndTime == 0` 或连续 2s `Position` 停在 `0` 时，自动切换为 `MediaTimelineMode::LocalFallback`，用本地单调时钟从 0 起算（配合歌词源返回的时长）；
    - 自动识别免费版广告（`Title == "Advertisement"` / 歌手为空 / 时长 < 35s）与长播客（时长 > 15 min 或 `MediaPlaybackType::Video`），跳过歌词检索。
  - 封面缩略图异步读取并压缩/转 Data URL，按 `track_key` 做内存单曲缓存避免重复编码。
- **[NEW] `crates/hanbao-modules/src/media_smtc/normalizer.rs`**：
  - 清洗歌名与歌手噪声（`- Remastered YYYY`、`(feat. ...)`、`(Radio Edit)`、`[Live]`、`.mp3/.flac`、全半角统一）。
  - 候选打分算法：标题相似度 + 歌手匹配 + **时长差加权（`abs(delta) <= 3s` 强加分）**，抑制 Live/伴奏/翻唱误匹配。
- **[NEW] `crates/hanbao-modules/src/media_smtc/lrc_parser.rs`**：
  - 支持 `[mm:ss.xx]` / `[mm:ss.xxx]`、同行多时间戳展开、元信息标签过滤、无时间轴纯文本降级。
  - **三轨时间轴对齐器**：以原文 `orig` 为基准，在 `±150ms` 容差窗口内归并 `trans` 与 `roma`，处理源站翻译与原文毫秒微偏的问题。
- **[NEW] `crates/hanbao-modules/src/media_smtc/providers.rs`**：
  - 定义 `LyricProvider` trait，切歌防抖 600ms + 单曲 `CancellationToken` 防并发乱序覆写。
  - **Provider 1 — QQ 音乐无登录源**：`u.y.qq.com/cgi-bin/musicu.fcg` 搜索 + `c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg`（`Referer: https://y.qq.com/portal/player.html`），获取 `lyric` / `trans` / `roma`。
  - **Provider 2 — 网易云匿名源**：轻量纯 Rust 实现 eapi/weapi 加密（无 OpenSSL），调用 `/eapi/song/lyric/v1` 获取 `lrc` / `tlyric` / `romalrc`，重点覆盖日文罗马音与社区校对翻译。
  - **Provider 3 — LRCLIB 兜底源**：`lrclib.net/api/get` → `lrclib.net/api/search`，强覆盖欧美与冷门外语歌。
  - **跨源补全策略**：若主源拿到同步原词但缺翻译或罗马音，可优先检查候选源是否带对应轨，仍缺失再交由 `enrich.rs`。
- **[NEW] `crates/hanbao-modules/src/media_smtc/enrich.rs`**：
  - **日文脚本识别 & 罗马音补全（`ib-romaji`）**：仅当文本包含平/片假名时判定为日文（避免误给纯中文加注罗马音），使用 `ib_romaji::HepburnRomanizer`（惰性 `OnceLock` 单例，仅在启用且命中日文歌时初始化）逐行贪心最长匹配生成自然罗马音，写入 `lyrics_cache`。
  - **按需中文翻译补全**：当源站缺 `trans` 且用户点击「机翻本曲」（或手动开启 `auto_translate`）时，按 ≤ 40 行/批合并编号，经 `winhttp.rs` 调用免配端点或用户自定义 OpenAI 兼容 / DeepL 接口，解析对齐后回写 SQLite `lyrics_cache`。

#### 1.2 模块注册、心情联动与 Tauri 命令
- **[MODIFY] [crates/hanbao-modules/src/registry.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-modules/src/registry.rs)**：
  - 补回 `ModuleContext::set_media_state(music_playing, other_playing)` 对接已有的 [pet_map.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-core/src/pet_map.rs#L139-L225)。
  - 在 `ModuleRegistry::disable("media-smtc")` 中调用 `set_media_state(false, false)` 并在 Phase 2 联动关闭桌面歌词浮窗。
- **[MODIFY] [crates/hanbao-modules/src/lib.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-modules/src/lib.rs)** & **[apps/desktop/src-tauri/src/lib.rs](file:///E:/个人网站/hanbaodesktop/apps/desktop/src-tauri/src/lib.rs)** & **[state.rs](file:///E:/个人网站/hanbaodesktop/apps/desktop/src-tauri/src/state.rs)**：注册 `MediaSmtcModule` 并挂入 `Phase1Handles` / `AppState`。
- **[MODIFY] [apps/desktop/src-tauri/src/commands.rs](file:///E:/个人网站/hanbaodesktop/apps/desktop/src-tauri/src/commands.rs)**：新增命令：
  - `media_control(action, value)`（播放/暂停、上一首、下一首、Seek）
  - `media_lyrics_set_offset(track_key, offset_ms)`
  - `media_lyrics_search(query)`
  - `media_lyrics_select_candidate(track_key, provider, provider_track_id)`
  - `media_lyrics_refresh(force)`
  - `media_lyrics_translate_current(track_key)`（按需触发「机翻本曲」并落盘缓存）
  - `media_clear_lyrics_cache()`

#### 1.3 前端灵动岛 + 桌宠 + 设置页接入
- **[MODIFY] [apps/desktop/src/island/island.ts](file:///E:/个人网站/hanbaodesktop/apps/desktop/src/island/island.ts)**（及样式）：
  - **胶囊芯片**：封面缩略/音波点 + 当前歌词单行（暂停或无词时展示 `歌名 - 歌手`），本地 100ms 计时器平滑推进，零后端高频 IPC。
  - **展开态媒体歌词卡片**（遵循 NASApunk 风格，适配 `Single` / `Grid` / `Sidebar` / `Tabs` 等布局）：
    - 顶部区：封面、歌名/歌手/来源标签（`SPOTIFY` / `SMTC`）、上/播停/下控制、可拖动进度条（`LocalFallback` 态显示提示徽标）；
    - 主歌词区：居中自动滚动同步歌词，当前句主题强调色高亮，支持同句堆叠显示 `罗马音` + `中文翻译`，点击任意行可跳转播放；
    - 底部工具条：`[译]` 翻译开关、`[罗]` 罗马音开关、缺翻译时显示 `[机翻]` 按需翻译按钮、`[-0.5s]` / `[+0.5s]` 时间偏移微调、`[换词]` 手动搜索与候选列表（输入框聚焦/失焦严格调用 `set_island_input_active`）、`[桌面词]` 浮窗开关（Phase 2 接通）。
- **[MODIFY] [apps/desktop/src/pet/burger-host.ts](file:///E:/个人网站/hanbaodesktop/apps/desktop/src/pet/burger-host.ts)**：
  - 桌宠听歌态 `humming` 心情 + 切歌轻跳反馈；
  - 轨道环与悬浮摘要接入 `media-smtc`（展示当前歌名与播放/暂停快捷操作，满足双形态对齐红线）。
- **[MODIFY] [apps/desktop/src/onboarding/onboarding.ts](file:///E:/个人网站/hanbaodesktop/apps/desktop/src/onboarding/onboarding.ts)**：
  - 模块中心新增「媒体与歌词（Spotify / SMTC）」卡片及设置面板（会话绑定策略、翻译/罗马音开关、自定义翻译 API 配置、缓存清理）。

---

### Phase 2：可选按需独立桌面歌词浮窗 `lyrics-overlay`（约 2.5 人日）

#### 2.1 Win32 平台层
- **[NEW] `crates/hanbao-platform/src/lyrics_window.rs`** & **[MODIFY] `crates/hanbao-platform/src/lib.rs`**：
  - `configure_lyrics_window(hwnd)`：设置 `WS_POPUP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | HWND_TOPMOST`、DWM 去边框/去圆角/去动画，注册独立 Win32 子类拦截 `WM_MOUSEACTIVATE -> MA_NOACTIVATE`，并在锁定穿透时对 `WM_NCHITTEST` 返回 `HTTRANSPARENT`。
  - `set_lyrics_click_through(hwnd, locked)`：切换 `WS_EX_TRANSPARENT` 与子类原子标志。
  - `compute_lyrics_overlay_physical_rect(...)`：按物理像素定位在主屏（或用户上次拖放屏幕）底部任务栏上方居中（默认逻辑尺寸 `680 × 104`，留 `24dp` 安全边距），完美兼容多屏混合 DPI。

#### 2.2 懒创建与关闭即销毁生命周期（零开销守则）
- **[MODIFY] [apps/desktop/vite.config.ts](file:///E:/个人网站/hanbaodesktop/apps/desktop/vite.config.ts)**：新增第 6 入口 `"lyrics-overlay": src/lyrics/index.html`。
- **[MODIFY] [apps/desktop/src-tauri/capabilities/default.json](file:///E:/个人网站/hanbaodesktop/apps/desktop/src-tauri/capabilities/default.json)**：将 `"lyrics-overlay"` 加入 `windows` 列表，确保事件监听权限正常。
- **[MODIFY] [apps/desktop/src-tauri/src/state.rs](file:///E:/个人网站/hanbaodesktop/apps/desktop/src-tauri/src/state.rs)**、**[commands.rs](file:///E:/个人网站/hanbaodesktop/apps/desktop/src-tauri/src/commands.rs)**、**[tray.rs](file:///E:/个人网站/hanbaodesktop/apps/desktop/src-tauri/src/tray.rs)**：
  - **禁止在 `.setup()` 预创建**；仅当 `media-smtc` 运行且 `overlay_enabled == true` 时在 `tauri::async_runtime::spawn` 中按需创建窗口；关闭或禁用模块时直接 `win.close()` 回收全部 WebView2 内存并清理 `ChannelBus` 注册。
  - 接入 `evaluate_auto_avoid()`：检测到全屏游戏（`fullscreen_game_guard`）时自动隐藏，退出游戏自动恢复。
  - 新增命令：`lyrics_overlay_set_visible`、`lyrics_overlay_set_locked`、`lyrics_overlay_begin_drag`、`lyrics_overlay_reset_position`。
  - **防“锁死找不到解锁口”机制**：提供 3 条独立解锁路径——① 灵动岛媒体卡「解锁桌面词」按钮；② 系统托盘菜单「解锁/开关桌面歌词」；③ 设置页开关（可选全局快捷键 `Alt+Shift+L`）。

#### 2.3 桌面歌词浮窗前端
- **[NEW] `apps/desktop/src/lyrics/index.html`**、**`lyrics.ts`**、**`lyrics.css`**：
  - 透明无边框居中排版：主歌词大字（带柔和自适应深浅背景描边阴影，保证在纯白/纯黑壁纸上均清晰可读）+ 可选罗马音 + 可选中文翻译。
  - 悬停浮现半透明微控制条（拖拽把手、上一首/播停/下一首、`-0.5s/+0.5s`、字号调整、一键锁定鼠标穿透、关闭）；移出或锁定后控制条完全隐身。
  - 复用 `subscribe_events` + `applyBurgerTheme` + 监听 `pet_palette_changed` 与 `pet-game:state-changed`，自动随 8 套基础皮肤和 Pro 限定皮肤切换当前句高亮强调色。

---

## 5. 测试与验证计划

### 5.1 自动化测试
1. **Rust 单元测试（`cargo test --workspace`）**：
   - `normalizer`：Spotify Remaster / feat / Live 歌名清洗与时长打分排序测试；
   - `lrc_parser`：多时间戳展开、毫秒解析、三轨 `±150ms` 对齐合并、纯文本降级测试；
   - `enrich`：日文 vs 纯中文判定、日文罗马音转换输出、批量翻译分片与回填解析测试；
   - `sqlite`：`lyrics_cache` 增删改查、单曲 `offset_ms` 记忆、LRU/上限淘汰测试；
   - `registry`：`media-smtc` 热启停取消任务并重置 `PetSignalCoordinator` 听歌心情测试。
2. **前端类型与构建验证**：
   - `Set-Location apps/desktop; npx tsc --noEmit; npm run build`
3. **桌面端完整打包验证**（符合 `AGENTS.md` 红线 #6）：
   - `Set-Location apps/desktop; npm run tauri build`（校验最新 `target/release/hanbao-desktop.exe` 及 NSIS 安装包产出）。

### 5.2 手工实机验收清单
- [ ] **Spotify 日文歌**：自动匹配并同屏展示「日文原词 + 罗马音 + 中文翻译」，验证源站有 `romalrc` 与源站缺失触发自动注音两种场景。
- [ ] **Spotify 英文 / 中文歌**：自动匹配原词 + 中文翻译（中文歌不误触发机翻/罗马音）。
- [ ] **时间轴同步与偏移**：拖动进度条、暂停/恢复、快速连切 5 首无错词；点击 `-0.5s/+0.5s` 重切回同一首后偏移值仍记忆。
- [ ] **广告/播客/浏览器场景**：播放 Spotify 广告不搜废词；开 B 站/YouTube 时 `music_first` 策略不抢走 Spotify 歌词。
- [ ] **桌面歌词浮窗（Phase 2）**：开启出现、关闭后任务管理器确认无残留 WebView2；跨 100%/150% 双屏拖拽无缩放漂移；锁定穿透后完全不挡点击并可从托盘/灵动岛顺利解锁；启动全屏游戏自动隐藏。
- [ ] **皮肤与双形态同步**：切换基础 8 色与 Pro 限定皮肤时，灵动岛卡片与桌面歌词高亮色实时同步；桌宠同步进入 `humming` 心情。

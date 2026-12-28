# 实施计划：汉堡鼠标伴侣（`burger-cursor`，参考 `brocketdesign/cat-cursor`）

> 目标：在 Hanbao Desktop 中打造轻量、零残留、全皮肤同步的「**迷你汉堡光标伴侣**」可选模块——保留 Windows 原生精准指针不遮挡点击，在指针旁以纯 Win32 原生透明穿透分层窗呈现一只可随移动微倾、点击 Q 弹、滚轮翻滚、静止打盹的迷你汉堡。

---

## 0. 工程红线与合规约束

本计划严格遵循 [AGENTS.md](file:///E:/个人网站/hanbaodesktop/AGENTS.md) 红线：

1. **版权与协议合规**：`brocketdesign/cat-cursor` 仓库无明确 `LICENSE`（默认保留所有权利），**严禁复制或移植其任何源码、帧图或配置**；仅借鉴“光标伴侣交互设计”，基于汉堡 IP 与 Windows 原生 API 从零实现。
2. **禁止复制 `burger-motion`**：不拷贝或分叉 `burger-motion` 源码；光标伴侣使用纯 Rust 轻量 2D 矢量/SDF 渲染器，通过颜色协议与当前皮肤同步。
3. **零新增重依赖 / 零新增 WebView2**：
   - 100% 复用 [Cargo.toml](file:///E:/个人网站/hanbaodesktop/Cargo.toml) 已启用的 `windows 0.58` Win32 features（`UpdateLayeredWindow`、`CreateDIBSection`、`GetCursorPos`、`HiDpi`、`RegisterRawInputDevices`），不引入 C 库或新 crate。
   - **不新增 WebView2 窗口**（避免 +40~80MB 内存与高频跨屏合成抖动），整套模块常驻内存控制在 **~1–2 MB**。
4. **未开启零开销**：注册为 `ModuleRegistry` 标准热插拔模块（`default_enabled: false`）；关闭时通过 `CancellationToken` 立即销毁 Win32 窗口、退出渲染线程并释放 DIB 缓冲。
5. **零系统残留风险**：MVP **不调用 `SetSystemCursor` 修改系统指针**，彻底规避 Release 模式 `panic = "abort"` 或异常强杀导致系统光标无法复原的问题，进程退出窗口即刻消失。
6. **反作弊友好**：不安装全局 `WH_MOUSE_LL` 钩子，直接复用项目唯一的 Raw Input sink（[input_counter.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-platform/src/input_counter.rs)），并联动 `fullscreen_game_guard` 在全屏游戏时自动隐藏暂停。
7. **变更后打包验证**：完成改动与测试后，执行 `npm run tauri build` 更新最新 `.exe` 与安装包。

---

## 1. 总体架构与数据流

```mermaid
flowchart LR
    Cursor["Win32 GetCursorPos<br/>+ MonitorWorkArea (物理像素/DPI)"] --> Loop["固定步长驱动循环<br/>(60Hz 移动 → 12Hz 打盹 → 静置休眠)"]
    RawIn["InputCounterHandle<br/>(复用唯一 RIDEV_INPUTSINK)"] --> Pulse["无锁原子脉冲<br/>click_seq / wheel_seq / wheel_dir"]
    Pulse --> Loop
    Theme["基础 8 色 + Pro 限定皮肤<br/>(bun / lettuce / accent)"] --> Render["纯 Rust 抗锯齿 SDF 渲染器<br/>(32bpp 预乘 Alpha DIB)"]
    Guard["fullscreen_game_guard<br/>+ hide_from_capture"] --> Win["Win32 原生透明穿透分层窗<br/>UpdateLayeredWindow"]
    Loop --> Physics["弹簧阻尼物理 & 4 态状态机<br/>Moving / Clicking / Scrolling / Napping"]
    Physics --> Render
    Render --> Win
```

---

## 2. 关键技术设计

### 2.1 复用唯一 Raw Input Sink（点击 & 滚轮感知）
- **[MODIFY] [crates/hanbao-platform/src/input_counter.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-platform/src/input_counter.rs)**
  - Win32 限制同一进程只能注册一个 `RIDEV_INPUTSINK`（见 [pet_host.rs](file:///E:/个人网站/hanbaodesktop/apps/desktop/src-tauri/src/pet_host.rs#L8-L10) 注释），因此绝不重复注册。
  - 在 `input_counter.rs` 中新增进程级只增不减的无锁原子计数：
    - `GLOBAL_CLICK_SEQ: AtomicU32`（每次左/右/中键按下 `+1`）
    - `GLOBAL_WHEEL_SEQ: AtomicU32`（每次滚轮事件 `+1`）
    - `GLOBAL_WHEEL_DIR: AtomicI32`（记录最近一次滚轮方向 `+1 / -1`）
  - 暴露只读函数 `pub fn read_mouse_pulse() -> (u32, u32, i32)`：光标伴侣线程按差值感知点击与滚轮，**完全不干扰 `pet_host.rs` 的 `take_counts()`**。
  - 兜底：若在无 `pet-window` 特性的构建中 `InputCounterHandle` 尚未启动，允许 `burger-cursor` 模块在启动时按需拉起共享实例。

### 2.2 纯 Win32 原生透明穿透分层窗
- **[NEW] `crates/hanbao-platform/src/cursor_companion.rs`** & **[MODIFY] [crates/hanbao-platform/src/lib.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-platform/src/lib.rs)**
  - 窗口样式：`WS_POPUP` + `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`。
  - 预分配单块 32bpp BGRA 预乘 Alpha `CreateDIBSection` 内存画布（如逻辑画布 `72 × 72 dp`，按指针所在屏幕的 `dpi / 96.0` 计算物理像素尺寸），每帧就地写入并调用 `UpdateLayeredWindow` 一次完成位置移动与位图刷新，避免每帧堆分配与闪烁。
  - **跨屏混合 DPI 自适应**：每次移动查询 `get_monitor_work_area_at_point(px, py)`（复用 [pet_window.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-platform/src/pet_window.rs)）；当所在屏幕 DPI 变化时重建对应物理尺寸的 DIB，并保持相对光标的逻辑偏移一致（默认右下 `+18dp, +20dp`）。
  - **边缘防裁切翻转**：当光标靠近当前显示器右边缘或下边缘导致伴侣将出界时，平滑将目标偏移翻转至光标左侧或上方。
  - **防录屏联动**：支持 `set_window_exclude_from_capture(hwnd, hide_from_capture)`，与主窗隐私设置保持一致。

### 2.3 弹簧物理、4 态动画与三段式降频
- **[NEW] `crates/hanbao-modules/src/burger_cursor/physics.rs`**
  - **弹簧阻尼跟随**：支持 3 档手感预设（`snappy` 紧随 / `bouncy` Q 弹 / `lazy` 懒散追逐），通过二阶弹簧阻尼模型计算位置与速度向量 `(vx, vy)`。
  - **4 个 MVP 交互状态**：
    1. **移动伴飞（`Moving`）**：根据水平速度 `vx` 计算身体微倾角（`±18°`）+ 步伐微弹跳 + 眼睛朝向运动方向。
    2. **点击反馈（`Clicking`）**：检测到 `click_seq` 变化 → 触发 220ms Q 弹挤压回弹（squash & stretch）+ 3~4 颗主题色迷你星光粒子飞散。
    3. **滚轮互动（`Scrolling`）**：检测到 `wheel_seq` 变化 → 沿 `wheel_dir` 方向执行 320ms 轻快 360° 翻滚。
    4. **闲置打盹（`Napping`）**：指针连续静止超过 `idle_nap_secs`（默认 6 秒）→ 汉堡缓慢沉降、闭眼微呼吸 + 头顶漂浮小 `Zzz`。
  - **三段式自适应降频（应对 1000Hz+ 高回报率鼠标）**：
    - **活跃期**（移动/点击/滚轮/未收敛）：上限 `60Hz`（可配 `30Hz`），绝不逐包重绘；
    - **打盹期**（静止 6s ~ 15s）：降频至 `12Hz` 渲染呼吸与 `Zzz`；
    - **深度静置期**（静止 > 15s 且动画稳态）：跳过 `UpdateLayeredWindow`，仅每 `50ms` 轮询 `GetCursorPos` + 脉冲计数（空闲 CPU < 0.1%）。

### 2.4 纯 Rust 抗锯齿迷你汉堡渲染器 & 全皮肤同步
- **[NEW] `crates/hanbao-modules/src/burger_cursor/renderer.rs`**
  - 采用解析 SDF（Signed Distance Field）圆角/胶囊/椭圆抗锯齿绘制（或 2x SSAA 软光栅），保证在高分屏与 100% 屏下边缘均丝滑无锯齿。
  - **迷你汉堡视觉分层**：底面包 → 肉饼/夹心 → 生菜波浪领子（领子接触阴影 alpha 按领子相对亮度自动计算，亮色领子自动降黑避免发脏，对齐红线 #8）→ 顶面包 + 3 颗小芝麻 → 灵动双眼（睁眼高光 / 眨眼弧线 / 打盹闭眼）+ 腮红 + 粒子/Zzz。
  - **全皮肤同步（基础 8 色 + Pro 限定皮肤）**：
    - 基础 8 色（`teal` / `butter` / `pink` / `dusk` / `lilac` / `slate` / `black` / `blue`）内置与 [types.ts](file:///E:/个人网站/hanbaodesktop/apps/desktop/src/shared/types.ts#L76-L157) 一致的 `(bun, lettuce, accent)` 色表，后端监听 `PetPaletteChanged` 自动切换；
    - Pro 限定皮肤（`SpecialtyPaletteId`）由前端在 `applyBurgerTheme` / `pet-game:state-changed` 时调用轻量命令 `burger_cursor_sync_colors(bun, lettuce, accent)` 同步 RGB 到 Rust 渲染器，实现 100% 全皮肤覆盖。

### 2.5 配置契约、模块集成与 UI 变更
- **[MODIFY] [crates/hanbao-core/src/events.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-core/src/events.rs)** & **[lib.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-core/src/lib.rs)** & **[apps/desktop/src/shared/types.ts](file:///E:/个人网站/hanbaodesktop/apps/desktop/src/shared/types.ts)**
  - 新增 `BurgerCursorPayload`：
    ```rust
    #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
    pub struct BurgerCursorPayload {
        pub active: bool,
        pub paused_by_fullscreen: bool,
        pub size: String,          // "sm" | "md" | "lg"
        pub follow_style: String,  // "snappy" | "bouncy" | "lazy"
        pub fps_cap: u32,          // 30 | 60
        pub hide_in_fullscreen: bool,
        pub enable_click_fx: bool,
        pub enable_scroll_roll: bool,
        pub idle_nap_secs: u32,
        pub updated_at_ms: u64,
    }
    ```
- **[NEW] `crates/hanbao-modules/src/burger_cursor/mod.rs`**：实现 `Module` trait（`id: "burger-cursor"`，`default_enabled: false`，`category: ModuleCategory::Pet`，`icon: "burger"`）。
- **[MODIFY] [crates/hanbao-modules/src/lib.rs](file:///E:/个人网站/hanbaodesktop/crates/hanbao-modules/src/lib.rs)** & **[apps/desktop/src-tauri/src/lib.rs](file:///E:/个人网站/hanbaodesktop/apps/desktop/src-tauri/src/lib.rs)** & **[state.rs](file:///E:/个人网站/hanbaodesktop/apps/desktop/src-tauri/src/state.rs)**：
  - 注册 `BurgerCursorModule` 并挂入 `Phase1Handles` / `AppState`。
  - 在 `state.rs` 的 `evaluate_auto_avoid()` 与 `apply_capture_exclusion()` 中联动控制光标伴侣的临时隐藏/恢复（全屏游戏自动隐藏、防录屏同步）。
  - 监听 `set_palette` 自动同步基础 8 色。
- **[MODIFY] [apps/desktop/src-tauri/src/commands.rs](file:///E:/个人网站/hanbaodesktop/apps/desktop/src-tauri/src/commands.rs)**：
  - `burger_cursor_update_settings(settings)`
  - `burger_cursor_sync_colors(bun: String, lettuce: String, accent: String)`（供 Pro 限定皮肤动态同步）
- **[MODIFY] [apps/desktop/src/onboarding/onboarding.ts](file:///E:/个人网站/hanbaodesktop/apps/desktop/src/onboarding/onboarding.ts)** & **[theme.ts](file:///E:/个人网站/hanbaodesktop/apps/desktop/src/shared/theme.ts)**：
  - 在模块中心新增「汉堡光标伴侣」卡片与设置区：总开关（热启停，关闭即释放）、大小（小 `32dp` / 中 `42dp` / 大 `54dp`）、跟随手感（紧随 / Q 弹 / 懒散）、帧率上限（`30 / 60 FPS`）、点击星光开关、滚轮翻滚开关、闲置打盹时间、全屏游戏自动隐藏开关 + 一行透明提示：“受 Windows 安全机制限制，在管理员提权窗口与开始菜单上方会自动退让，不影响系统操作”。
  - 在 `applyBurgerTheme` 生效后（去重节流）将解析后的 `(bun, lettuce, accent)` 同步给后端（仅当光标伴侣启用时生效）。

---

## 3. 分阶段排期与二期展望

### Phase 1（MVP，约 5 ~ 7 人日）
1. **平台层（1.5 ~ 2 天）**：`input_counter.rs` 无锁脉冲扩展 + `cursor_companion.rs` Win32 分层窗、DIB 管理与多屏 DPI 自适应。
2. **渲染与物理（2 ~ 3 天）**：`physics.rs` 弹簧阻尼/贴边翻转/三段式降频 + `renderer.rs` 纯 Rust SDF 抗锯齿迷你汉堡（4 态动画 + 粒子 + 全皮肤着色）。
3. **集成与设置 UI（1.5 ~ 2 天）**：`ModuleRegistry` 接入、全屏避让/防录屏联动、设置中心 UI 与多屏高刷实机调优打包。

### Phase 2（趣味与效率增强，可选 +2 ~ 3 人日）
- **待机小玩具**：静止进入打盹前先在指针旁追逐小芝麻/薯条/番茄丁。
- **迷你状态微标联动**：番茄钟专注、AI Agent 待审批、低电量告警时在迷你汉堡头顶显示对应小徽标（遵守双形态状态同步理念）。
- **实验性系统指针换肤（`.cur`）**：作为独立高级开关提供，配套 `%APPDATA%\hanbao\` dirty-flag 启动自愈 + 托盘「一键恢复默认鼠标」，绝不改写持久化注册表。

---

## 4. 测试与验收计划

### 4.1 自动化测试
1. **Rust 单元测试（`cargo test --workspace`）**：
   - `physics.rs`：弹簧阻尼收敛性、右/下屏边缘偏移自动翻转、静止超时进入 `Napping` 与深度休眠判定；
   - `renderer.rs`：不同 DPI 物理尺寸下 DIB 像素输出有效、Alpha 预乘边界合法（`r,g,b <= a`）、亮/暗领子阴影 alpha 差异正确；
   - `input_counter.rs`：脉冲计数器递增不破坏 `take_counts()` 语义；
   - `registry.rs`：`burger-cursor` 热启停取消任务且状态归零。
2. **前端类型与构建验证**：
   - `Set-Location apps/desktop; npx tsc --noEmit; npm run build`
3. **桌面端完整打包验证**（符合 `AGENTS.md` 红线 #6）：
   - `Set-Location apps/desktop; npm run tauri build`

### 4.2 手工实机验收清单
- [ ] **精准点击与日常办公**：在 VS Code / 浏览器 / Figma 中正常点击、框选、拖拽，迷你汉堡完全鼠标穿透且不遮挡点击热点。
- [ ] **4 态交互手感**：快速甩鼠标有自然滞后与微倾、左/右键点击触发 Q 弹与星光、滚轮上下滚动触发对应方向 360° 翻滚、静止 6s 进入呼吸打盹 `Zzz`。
- [ ] **多屏混合 DPI 与边缘**：跨越 100% / 150% / 200% 显示器无尺寸跳变或坐标漂移；指针移到屏幕右下角时汉堡自动滑到左上侧不裁切。
- [ ] **性能与零开销**：1000Hz 鼠标高频晃动无卡顿，静置 15s 后任务管理器 CPU 占用 < 0.1%，内存增量 ~1–2MB；关闭模块后窗口立即销毁、线程退出。
- [ ] **避让与皮肤同步**：启动全屏游戏自动隐藏、切出恢复；切换 8 套基础皮肤与 Pro 限定皮肤时迷你汉堡配色实时同步。

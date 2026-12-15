# Hanbao Desktop 汉堡皮肤、纸娃娃换装与素材流水线实施指南（Agent 执行手册）

> **适用仓库**：`LXWHX/hanbaodesktop`（需先完成 `hanbao-decoupling-agent-guide.md` 的双版本边界解耦）  
> **任务目标**：落地「CSS 变量换色 + 7 层 SVG/WebP 混合纸娃娃引擎 + 声明式素材清单 + 离线素材切图去底脚本」，让后续新增皮肤、帽子、背景、家具和道具做到**零改代码、纯加配置与素材**。  
> **技术与协议约束**：保持纯 Vanilla TypeScript + Vite 6 + Rust；严禁引入 React/Vue 或任何 AGPL 协议依赖；所有第三方外部素材必须在清单中记录来源与协议（优先 CC0 / MIT / 已购授权）。

## 1. 执行前必查清单（Pre-flight Inspection）

动手前请先通读以下文件，确认现有汉堡渲染和动画驱动的精确实现：

1. `apps/desktop/vite.config.ts`（核对 `BURGER_MOTION_SRC` 注入逻辑及 Lite/Full 构建分支）
2. `apps/desktop/src/pet/`（核对当前汉堡 SVG DOM 结构、8 套配色切换机制与动画挂点）
3. `crates/hanbao-pet-game/`（核对 `PetSaveState` 与 `equipped` 槽位字段）
4. `apps/desktop/src-tauri/src/pet_commands.rs`（核对前后端桌宠 IPC 命令）

## 2. 资产目录结构与文件规范

所有桌宠视觉素材统一收口在 `apps/desktop/src/pet/assets/` 下（确保 `HANBAO_VARIANT=lite` 构建时完全不打包该目录）；离线加工脚本放在仓库根级 `tools/asset-pipeline/`（不进入客户端产物）：

```text
hanbaodesktop/
├── tools/
│   └── asset-pipeline/
│       ├── slice_sticker_sheet.py     # AI 九宫格/网格贴纸自动切图、去底、转透明 WebP
│       ├── validate_catalog.py        # 清单完整性、文件体积与协议字段校验脚本
│       └── prompt_templates.md        # 统一画风的 AI 生图 Prompt 模板
└── apps/desktop/src/pet/
    ├── rig/
    │   ├── burger_rig.ts              # 7 层 SVG/WebP 混合纸娃娃渲染引擎
    │   ├── palette.ts                 # CSS 变量换色驱动
    │   └── catalog_loader.ts          # 清单加载、容错回退与缓存
    ├── wardrobe/
    │   └── wardrobe_panel.ts          # 轻量纯 TS 换装/配色/家具切换抽屉
    └── assets/
        ├── pet-catalog.json           # 唯一声明式素材与皮肤清单
        └── parts/
            ├── tray/                  # 底部托盘 / 桌面垫 / 光环 (.svg 或 .webp)
            ├── base_bun/              # 底部面包坯 (.svg)
            ├── patty/                 # 主料层 (.svg 或 .webp)
            ├── cheese_veggie/         # 夹心与酱料 (.svg 或 .webp)
            ├── top_bun/               # 顶部面包坯 (.svg)
            ├── face/                  # 五官表情 (.svg)
            ├── hat/                   # 帽子 / 头饰 (.svg 或 .webp)
            └── props/                 # 桌面家具 / 小摆件 / 背景挂件 (.webp 或 .svg)
```

## 3. 分步实施规格

### Step 1：CSS 变量换色重构（零成本量产换色皮肤）

1. 在 `apps/desktop/src/pet/` 的汉堡基础样式中定义统一的语义化 CSS 变量，并将汉堡本体 SVG 内的硬编码颜色全部替换为 `var(--hb-...)`：

| CSS 变量名 | 用途说明 | 示例值（`butter`） |
| :--- | :--- | :--- |
| `--hb-bun-main` | 面包坯主色 | `#F4C16E` |
| `--hb-bun-shadow` | 面包坯暗部/底边阴影 | `#D99B43` |
| `--hb-bun-highlight` | 面包高光/芝麻点缀 | `#FFF2CC` |
| `--hb-patty-main` | 主料默认底色 | `#7A422B` |
| `--hb-cheese-main` | 芝士/酱料默认色 | `#FFCC33` |
| `--hb-veggie-main` | 蔬菜/点缀辅助色 | `#63B85B` |
| `--hb-outline` | 统一描边颜色 | `#2D2420` |
| `--hb-accent` | 情绪光晕/高光强调色 | `#FF8A5B` |

2. 将现有 8 套配色（`teal` / `butter` / `pink` / `dusk` / `lilac` / `slate` / `black` / `blue`）无损迁移至 `pet-catalog.json` 的 `palettes` 数组，并额外预置 4–6 套扩展主题配色（如 `matcha`、`strawberry`、`cyber_neon`、`mono_ink`）用于验证纯配置扩展能力。
3. 换色时仅修改根容器 `#hb-rig` 的 inline CSS custom properties，**不重建 SVG DOM**，确保动画不中断、零闪烁。

### Step 2：7 层 SVG + WebP 混合纸娃娃骨架（`burger_rig.ts`）

1. **统一画布与锚点坐标系**：根 `<svg>` 固定 `viewBox="0 0 128 128"`，严格按自底向上分层，并与 `BURGER_MOTION_SRC` 动画分组对齐：

| 渲染顺序 | 分组容器 | 槽位 ID | 推荐锚点区域 (`x, y, w, h`) | 推荐格式 |
| :---: | :--- | :--- | :--- | :--- |
| 1 | `#hb-base-group` | `tray` | `12, 92, 104, 32` | `.svg` / `.webp` |
| 2 | `#hb-bottom-group` | `base_bun` | `20, 82, 88, 26` | `.svg`（支持换色） |
| 3 | `#hb-mid-group` | `patty` | `18, 66, 92, 22` | `.svg` / `.webp` |
| 4 | `#hb-mid-group` | `cheese_veggie` | `18, 58, 92, 18` | `.svg` / `.webp` |
| 5 | `#hb-top-group` | `top_bun` | `20, 26, 88, 40` | `.svg`（支持换色） |
| 6 | `#hb-top-group` | `face` | `32, 38, 64, 24` | `.svg` |
| 7 | `#hb-top-group` | `hat` | `24, 2, 80, 40` | `.svg` / `.webp` |

2. **双格式渲染支持（核心提速设计）**：
   - `render_kind: "svg_fragment"`：读取干净的 `<g>` 内部 SVG 片段并注入对应槽位容器，自动继承 `--hb-*` 配色变量。
   - `render_kind: "webp_image"`：在对应 `<g data-slot="...">` 内生成 `<image href="..." x="..." y="..." width="..." height="..." preserveAspectRatio="xMidYMid meet" />`。所有从独立游戏素材站（如 itch.io / Kenney.nl）获取或由生图大模型生成的透明贴纸都能零转换直接挂载，且自动跟随父级分组做挤压/弹跳动画。
3. **预留桌面家具/背景挂件层**：在 `#hb-rig` 外侧或独立图层预留 `#hb-room-back`（背景/桌垫）与 `#hb-room-props`（最多 2–3 个桌面小摆件锚点，如左角咖啡杯、右角小盆栽），均通过相同 `webp_image` / `svg_fragment` 机制渲染。

### Step 3：声明式 `pet-catalog.json` Schema 与双端契约

1. 在 `apps/desktop/src/pet/assets/pet-catalog.json` 中定义完整清单结构，示例如下：

```json
{
  "schema_version": 1,
  "palettes": [
    {
      "id": "butter",
      "name": "黄油经典",
      "price": 0,
      "tokens": {
        "--hb-bun-main": "#F4C16E",
        "--hb-bun-shadow": "#D99B43",
        "--hb-bun-highlight": "#FFF2CC",
        "--hb-patty-main": "#7A422B",
        "--hb-cheese-main": "#FFCC33",
        "--hb-veggie-main": "#63B85B",
        "--hb-outline": "#2D2420",
        "--hb-accent": "#FF8A5B"
      }
    }
  ],
  "items": [
    {
      "id": "top_bun_classic",
      "name": "经典芝麻顶",
      "slot": "top_bun",
      "render_kind": "svg_fragment",
      "asset": "parts/top_bun/classic.svg",
      "anchor": { "x": 20, "y": 26, "w": 88, "h": 40 },
      "price": 0,
      "rarity": "common",
      "license_source": "original"
    },
    {
      "id": "hat_ninja_band",
      "name": "忍者护额",
      "slot": "hat",
      "render_kind": "webp_image",
      "asset": "parts/hat/ninja_band.webp",
      "anchor": { "x": 24, "y": 6, "w": 80, "h": 36 },
      "price": 60,
      "rarity": "rare",
      "license_source": "ai_generated_internal"
    }
  ]
}
```

2. 在 `crates/hanbao-pet-game` 中补齐与该清单对应的只读校验与装备切换方法（切换前检查 `unlocked_items`，若引用了已被移除的部件 ID 则安全回退至该槽位 `price == 0` 的默认部件）。

### Step 4：构建离线素材加工流水线（`tools/asset-pipeline/`）

1. **编写 `slice_sticker_sheet.py`**（仅依赖 Python 3 + `Pillow` + `numpy`）：
   - **输入参数**：`--input sheet.png --grid 3x3 --slot hat --prefix hat_pack1 --size 256 --bg-tol 28 --out-dir apps/desktop/src/pet/assets/parts/hat/`。
   - **核心处理管线**：
     1. 按 `--grid` 均分切出每个子格（可选 `--inset` 裁掉网格线 4–6 px）。
     2. **基于四周边界的泛洪去底（Flood-fill background removal）**：从子图四条边向内清除接近纯白/指定背景色的像素（容差 `--bg-tol`），并对轮廓外缘 1 px 做轻度 Alpha 羽化——避免误删物品内部的白色高光（如眼睛高光、厨师帽本体）。
     3. 自动计算非透明像素包围盒（Bounding Box），保持纵横比缩放并居中贴到 `256×256`（留 8% 安全边距）透明画布上，导出为高质量透明 `.webp`（`quality=90, method=6`）。
     4. 可选 `--emit-json` 参数，将生成的条目片段打印到终端或写入草稿文件，方便直接粘贴进 `pet-catalog.json`。
2. **编写 `validate_catalog.py`**：
   - 校验 `pet-catalog.json` 语法、ID 唯一性、每个 `slot` 至少有 1 个免费默认件。
   - 校验每个 `asset` 对应文件存在，且单文件体积不超过 `80 KB`（防止塞入未压缩大图导致安装包膨胀）。
   - 校验每个条目都填写了非空的 `license_source`（如 `original`、`cc0_kenney`、`mit_fluent_emoji`、`itch_paid_<author>`、`ai_generated_internal`），禁止留空或出现 AGPL 来源。
3. **编写 `tools/asset-pipeline/prompt_templates.md`**：内置 3 套可直接复制给生图模型的标准模板（帽子/头饰 3×3 九宫格、桌面摆件/家具 3×3 九宫格、特殊主料/托盘 3×3 九宫格），统一强调：「垫现有汉堡截图作为参考、正面视角、粗圆角深色描边扁平贴纸风、纯白底无阴影、每格单件居中不越界」。

### Step 5：轻量衣柜抽屉 UI 与端到端验收

1. 在 `apps/desktop/src/pet/wardrobe/wardrobe_panel.ts` 实现无框架的轻量换装面板（从 `pet-menu` 右键菜单触发打开）：
   - 顶部 Tab 切换：「配色（Palettes）」+ 7 个部件槽位 +「桌面摆件（Props）」。
   - 点击条目实时驱动 `burger_rig.ts` 预览并调用 `pet_game_commands.rs` 持久化到 `pet_state.json`。
2. 首批内置基础素材（用于冒烟与验证流水线）：至少提供 8 套既有配色 + 2 套新配色、每个核心槽位 2 个可切换部件（至少包含 1 个 `svg_fragment` 和 1 个 `webp_image` 示例，验证双格式混挂）。

## 4. 非目标项（Out of Scope）

- 本阶段不开发盲盒抽卡概率、商城定价平衡或挂机收益数值逻辑（属于 M2）。
- 本阶段不接入联机同步或云端拉取素材（属于 M3/M4）。
- 不要把 `tools/asset-pipeline/` 目录打进 Tauri 安装包资源里。

## 5. 验证与验收标准（Verification Checklist）

完成实施后，请逐项验证并在总结中汇报：

1. **素材与清单校验**：运行 `python3 tools/asset-pipeline/validate_catalog.py`，退出码为 `0`，无缺失文件、无超大图片、无空协议字段。
2. **切图脚本自测**：用一张合成测试网格图运行 `slice_sticker_sheet.py`，确认成功输出居中透明 `.webp` 且内部白色区域未被误抠。
3. **视觉与动画回归（Full 模式）**：
   - 默认启动时与原有 8 套配色视觉一致，无错位、无裁切。
   - 在衣柜抽屉切换配色、`svg_fragment` 换型件与 `webp_image` 贴纸件，确认所有部件严格跟随 `BURGER_MOTION_SRC` 弹跳/挤压动画，且在 100% / 150% / 200% DPI 下清晰无锯齿。
   - 重启应用后，上次保存的配色与 7 槽位穿搭从 `pet_state.json` 正确恢复。
4. **双版本隔离回归（Lite 模式）**：
   - 执行 Lite 模式构建（`HANBAO_VARIANT=lite`），确认 `apps/desktop/dist/` 中**不包含** `pet-catalog.json` 及 `parts/` 下任何素材文件，`cargo check -p hanbao-desktop --no-default-features --features lite` 零错误通过。

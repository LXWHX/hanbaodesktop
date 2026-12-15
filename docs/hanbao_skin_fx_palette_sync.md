# 汉堡限定皮肤：动画飘带、叠加点位与粒子特效配色同步记录

> 记录日期：2026-12-15

## 1. 问题现象

在桌面端切换限定皮肤（`lava_truffle` / `matcha` / `mango_sunset` / `cyber`）时：
- 汉堡 SVG 本体（面包胚、生菜领子、描边）与 UI 静态彩条（`.np-sf-stripe`）已随皮肤变色；
- 但 `burger-motion` 驱动的**动画随机飘带**（`engine.particles`）、**三点旁叠加点位/星标**（`--stage-accent2` / `--fg` / `badgeColor`）以及**粒子特效**（`confetti` / `sparkles` / `swirl` / `shiver` / `crumbs`）仍停留在旧的基础配色。

## 2. 根因分析

1. `burger-motion` 外部源码（`E:\个人网站\personal_icon\burger-motion\src`）中的 `BURGER_TABLES.PALETTES` 仅内置 8 套基础配色，不含游戏内 4 套限定皮肤。
2. 之前仅在 [apps/desktop/src/pet/index.html](apps/desktop/src/pet/index.html) 中通过 `#stage[data-palette="..."] #bot` 覆盖 CSS 变量，未在 JS 侧向 `BURGER_TABLES.PALETTES` 注册限定皮肤，也未调用 `bot.setPalette(effectivePalette)`。
3. `burger-motion` 的粒子与飘带系统在 `setPalette(id)` 时读取 `BURGER_TABLES.PALETTES[id]` 并通过 `PAL.apply` 生成 `out.fx` 与 `fx.setPalette(out.palette, out.dust)`；找不到 `id` 时会回退到 `teal`。

## 3. 修复方案（不修改外部 `burger-motion` SSoT）

1. **[apps/desktop/src/shared/burger-loader.ts](apps/desktop/src/shared/burger-loader.ts)**：
   - 在 `loadBurgerRuntime()` 完成 20 个脚本加载后，通过 `registerSpecialtyPalettes()` 向 `window.BURGER_TABLES.PALETTES` 动态注册 `lava_truffle`、`matcha`、`mango_sunset`、`cyber` 四套完整调色板（含 `bg`、`bun`、`bunShade`、`lettuce`、`lettuceShade`、`ink`、`blush`、`hl`、`dark`）。
2. **[apps/desktop/src/pet/burger-host.ts](apps/desktop/src/pet/burger-host.ts)**：
   - 在 `applyPalette()` 与 `syncGameVisualLayers()` 中统一通过 `resolveEffectivePalette(currentBasePalette, gamePal)` 计算当前生效皮肤，并在 `activeBot.paletteId !== effectivePalette` 时调用 `activeBot.setPalette(effectivePalette)`。
3. **[apps/desktop/src/onboarding/onboarding.ts](apps/desktop/src/onboarding/onboarding.ts)**：
   - 在 `syncActiveBurgerTheme()` 与 `mountPreviewBot()` 中同步调用 `previewBot.setPalette(effective)`，确保设置页预览汉堡的飘带与粒子颜色一致。

## 4. 后续新增限定皮肤检查清单

新增任意 `SpecialtyPaletteId` 时，需同步更新以下 4 处：
1. `crates/hanbao-pet-game/src/catalog.rs`（物品定义与稀有度）
2. `apps/desktop/src/shared/theme.ts`（`SKIN_TOKENS` 含 `ribbon` 三色渐变 + `SPECIALTY_PALETTE_COLORS`）
3. `apps/desktop/src/pet/index.html`（`#stage[data-palette="..."] #bot` CSS 变量）
4. `apps/desktop/src/shared/burger-loader.ts`（`SPECIALTY_BURGER_PALETTES` 注册表）

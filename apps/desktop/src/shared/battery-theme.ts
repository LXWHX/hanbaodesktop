import { getPaletteCoreColors } from "./theme";
import { type AnyPaletteId, type WirelessBatteryDevice } from "./types";

interface BrandThemeRule {
  brand: string;
  color: string;
  keywords: string[];
}

const BRAND_THEME_RULES: BrandThemeRule[] = [
  {
    brand: "罗技",
    color: "#00B8FC",
    keywords: ["logitech", "logi", "罗技", "g pro", "gpw", "superlight", "mx master", "mx anywhere", "mx keys", "g502", "g304", "g903", "g733", "g915"],
  },
  {
    brand: "雷蛇",
    color: "#44D62C",
    keywords: ["razer", "雷蛇", "viper", "deathadder", "basilisk", "blackwidow", "huntsman", "barracuda", "naga", "cobra"],
  },
  {
    brand: "Apple",
    color: "#0A84FF",
    keywords: ["apple", "airpods", "magic mouse", "magic keyboard", "magic trackpad", "beats"],
  },
  {
    brand: "赛睿",
    color: "#FF5900",
    keywords: ["steelseries", "赛睿", "aerox", "arctis", "apex", "rival"],
  },
  {
    brand: "海盗船",
    color: "#F5C400",
    keywords: ["corsair", "海盗船", "virtuoso", "dark core", "k100", "harpo"],
  },
  {
    brand: "ROG",
    color: "#FF1E42",
    keywords: ["rog", "asus", "华硕", "harpe", "keris", "azoth", "gladius", "chakram"],
  },
  {
    brand: "HyperX",
    color: "#E62020",
    keywords: ["hyperx", "极度未知", "pulsefire", "cloud"],
  },
  {
    brand: "Sony / PS",
    color: "#0070D1",
    keywords: ["sony", "dualsense", "dualshock", "playstation", "wh-1000", "wf-1000", "ps5", "ps4", "inzone"],
  },
  {
    brand: "Xbox",
    color: "#107C10",
    keywords: ["xbox", "microsoft", "surface"],
  },
  {
    brand: "Nintendo",
    color: "#E60012",
    keywords: ["nintendo", "switch", "joy-con", "pro controller"],
  },
  {
    brand: "Keychron",
    color: "#FF6B35",
    keywords: ["keychron", "渴创"],
  },
  {
    brand: "NuPhy",
    color: "#2EC4B6",
    keywords: ["nuphy"],
  },
  {
    brand: "Wooting",
    color: "#FFB800",
    keywords: ["wooting"],
  },
  {
    brand: "卓威",
    color: "#D62828",
    keywords: ["zowie", "benq", "卓威"],
  },
  {
    brand: "Pulsar",
    color: "#3B82F6",
    keywords: ["pulsar"],
  },
  {
    brand: "Lamzu",
    color: "#EC4899",
    keywords: ["lamzu", "兰族"],
  },
  {
    brand: "Finalmouse",
    color: "#A855F7",
    keywords: ["finalmouse"],
  },
  {
    brand: "ATK / VGN",
    color: "#6366F1",
    keywords: ["vgn", "atk", "vxe", "dragonfly"],
  },
  {
    brand: "迈从",
    color: "#00C2A8",
    keywords: ["mchose", "迈从"],
  },
  {
    brand: "雷柏",
    color: "#00A0E9",
    keywords: ["rapoo", "雷柏"],
  },
  {
    brand: "华为",
    color: "#CF0A2C",
    keywords: ["huawei", "华为", "freebuds", "freelace"],
  },
  {
    brand: "小米",
    color: "#FF6900",
    keywords: ["xiaomi", "小米", "redmi", "红米"],
  },
  {
    brand: "三星",
    color: "#3B82F6",
    keywords: ["samsung", "galaxy buds", "三星"],
  },
  {
    brand: "Bose",
    color: "#0EA5E9",
    keywords: ["bose", "quietcomfort"],
  },
  {
    brand: "JBL",
    color: "#FF5500",
    keywords: ["jbl"],
  },
  {
    brand: "森海塞尔",
    color: "#0096D6",
    keywords: ["sennheiser", "森海塞尔", "momentum"],
  },
];

export const DEVICE_COLOR_PRESETS: string[] = [
  "#00B8FC",
  "#44D62C",
  "#FF5900",
  "#FF1E42",
  "#F5C400",
  "#A855F7",
  "#EC4899",
  "#0A84FF",
  "#00C2A8",
];

export function normalizeHexColor(raw: string | null | undefined): string | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  return /^#[0-9a-fA-F]{6}$/.test(trimmed) ? trimmed.toUpperCase() : null;
}

export function detectDeviceBrandTheme(
  device: Pick<WirelessBatteryDevice, "name" | "source">,
): { brand: string; color: string } | null {
  const haystack = `${device.name} ${device.source}`.toLowerCase();
  for (const rule of BRAND_THEME_RULES) {
    if (rule.keywords.some((kw) => haystack.includes(kw))) {
      return { brand: rule.brand, color: rule.color };
    }
  }
  return null;
}

export function paletteFallbackColor(paletteId?: AnyPaletteId | string): string {
  const core = getPaletteCoreColors(paletteId);
  return core.lettuce ?? core.accent ?? "#00B8FC";
}

export function resolveDeviceThemeColor(
  device: Pick<WirelessBatteryDevice, "id" | "name" | "source">,
  customColors?: Record<string, string> | null,
  fallbackHex = "#00B8FC",
): { color: string; label: string; isCustom: boolean; brand: string | null } {
  const custom = normalizeHexColor(customColors?.[device.id]);
  const detected = detectDeviceBrandTheme(device);
  if (custom) {
    return {
      color: custom,
      label: "自定义主题色",
      isCustom: true,
      brand: detected?.brand ?? null,
    };
  }
  if (detected) {
    return {
      color: detected.color,
      label: `品牌色 · ${detected.brand}`,
      isCustom: false,
      brand: detected.brand,
    };
  }
  return {
    color: normalizeHexColor(fallbackHex) ?? "#00B8FC",
    label: "默认主题色",
    isCustom: false,
    brand: null,
  };
}

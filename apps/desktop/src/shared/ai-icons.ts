export type AiAccentId =
  | "brand"
  | "violet"
  | "orange"
  | "blue"
  | "cyan"
  | "pink"
  | "gold"
  | "green";

export type AiRelayIconId =
  | "key"
  | "layers"
  | "plane"
  | "bolt"
  | "link"
  | "arrows"
  | "box"
  | "blossom";

export interface AiAccentMeta {
  id: AiAccentId;
  name: string;
  color: string;
}

export const AI_ACCENTS: AiAccentMeta[] = [
  { id: "brand", name: "品牌默认", color: "" },
  { id: "violet", name: "星云紫", color: "#8B5CF6" },
  { id: "orange", name: "琥珀橙", color: "#F97316" },
  { id: "blue", name: "航天蓝", color: "#3B82F6" },
  { id: "cyan", name: "青盐蓝", color: "#06B6D4" },
  { id: "pink", name: "珊瑚粉", color: "#EC4899" },
  { id: "gold", name: "箔金", color: "#EAB308" },
  { id: "green", name: "信号绿", color: "#10B981" },
];

export const AI_RELAY_ICONS: { id: AiRelayIconId; name: string }[] = [
  { id: "layers", name: "堆叠" },
  { id: "key", name: "密钥" },
  { id: "plane", name: "航线" },
  { id: "bolt", name: "闪电" },
  { id: "link", name: "链路" },
  { id: "arrows", name: "双矢" },
  { id: "box", name: "节点" },
  { id: "blossom", name: "花簇" },
];

export type AiProviderCategory = "local" | "api" | "relay" | "oauth" | "cookie";

export interface AiProviderMeta {
  id: string;
  name: string;
  short: string;
  category: AiProviderCategory;
  brandColor: string;
  isBalance: boolean;
  hint: string;
}

export const AI_PROVIDER_META: Record<string, AiProviderMeta> = {
  codex: {
    id: "codex",
    name: "Codex",
    short: "CDX",
    category: "local",
    brandColor: "#10A37F",
    isBalance: false,
    hint: "自动读取本机 ~/.codex/auth.json",
  },
  claude: {
    id: "claude",
    name: "Claude",
    short: "CLD",
    category: "local",
    brandColor: "#D97757",
    isBalance: false,
    hint: "仅读取本机桌面端或 Claude Code 状态栏记录，零网络请求",
  },
  kimi: {
    id: "kimi",
    name: "Kimi Code",
    short: "KMI",
    category: "local",
    brandColor: "#3B82F6",
    isBalance: false,
    hint: "读取 ~/.kimi/credentials/kimi-code.json",
  },
  kiro: {
    id: "kiro",
    name: "Kiro",
    short: "KRO",
    category: "local",
    brandColor: "#8B5CF6",
    isBalance: false,
    hint: "读取 ~/.aws/sso/cache/kiro-auth-token.json",
  },
  antigravity: {
    id: "antigravity",
    name: "Antigravity",
    short: "AGY",
    category: "local",
    brandColor: "#0EA5E9",
    isBalance: false,
    hint: "调用本机 agy.exe CLI 获取额度与 Credits",
  },
  deepseek: {
    id: "deepseek",
    name: "DeepSeek",
    short: "DS",
    category: "api",
    brandColor: "#4D6BFE",
    isBalance: true,
    hint: "使用 DeepSeek API Key 查询可用余额",
  },
  opencode_go: {
    id: "opencode_go",
    name: "OpenCode Go",
    short: "OCG",
    category: "api",
    brandColor: "#6366F1",
    isBalance: false,
    hint: "使用 OpenCode Go API Key 查询滚动/周/月额度",
  },
  minimax: {
    id: "minimax",
    name: "MiniMax",
    short: "MMX",
    category: "api",
    brandColor: "#F97316",
    isBalance: false,
    hint: "MiniMax Coding Plan (支持国内 / Global)",
  },
  glm: {
    id: "glm",
    name: "GLM",
    short: "GLM",
    category: "api",
    brandColor: "#2563EB",
    isBalance: false,
    hint: "智谱 GLM Coding Plan (支持国内 / Z.AI Global)",
  },
  gemini: {
    id: "gemini",
    name: "Gemini",
    short: "GEM",
    category: "cookie",
    brandColor: "#4285F4",
    isBalance: false,
    hint: "粘贴 gemini.google.com/usage Cookie 与邮箱",
  },
  doubao: {
    id: "doubao",
    name: "豆包",
    short: "DB",
    category: "cookie",
    brandColor: "#06B6D4",
    isBalance: false,
    hint: "一键从本地豆包客户端导入或粘贴 Cookie",
  },
  workbuddy: {
    id: "workbuddy",
    name: "WorkBuddy",
    short: "WB",
    category: "oauth",
    brandColor: "#EC4899",
    isBalance: true,
    hint: "识别本地 CodeBuddy 或浏览器一键 OAuth 登录",
  },
  grok_bot: {
    id: "grok_bot",
    name: "Grok Bot",
    short: "GRK",
    category: "oauth",
    brandColor: "#14B8A6",
    isBalance: false,
    hint: "识别本地 Grok Bot 或浏览器 PKCE 登录",
  },
  new_api: {
    id: "new_api",
    name: "New API",
    short: "NEW",
    category: "relay",
    brandColor: "#0EA5E9",
    isBalance: true,
    hint: "支持 API Key 或 Access Token + User ID",
  },
  one_api: {
    id: "one_api",
    name: "One API",
    short: "ONE",
    category: "relay",
    brandColor: "#6366F1",
    isBalance: true,
    hint: "标准 OpenAI / One API 账单接口",
  },
  sub2api: {
    id: "sub2api",
    name: "Sub2API",
    short: "SUB",
    category: "relay",
    brandColor: "#8B5CF6",
    isBalance: true,
    hint: "Sub2API 订阅限流与余额接口",
  },
  relay_general: {
    id: "relay_general",
    name: "通用中转",
    short: "RLY",
    category: "relay",
    brandColor: "#64748B",
    isBalance: true,
    hint: "兼容 /user/balance 通用中转站",
  },
  relay_custom: {
    id: "relay_custom",
    name: "自定义中转",
    short: "CST",
    category: "relay",
    brandColor: "#F59E0B",
    isBalance: true,
    hint: "自定义请求与 JSON 路径提取（支持本地环回 HTTP）",
  },
};

export function getAiProviderMeta(provider: string): AiProviderMeta {
  return (
    AI_PROVIDER_META[provider] ?? {
      id: provider,
      name: provider.toUpperCase(),
      short: provider.slice(0, 3).toUpperCase(),
      category: "api",
      brandColor: "#32667B",
      isBalance: false,
      hint: "",
    }
  );
}

export function aiAccentColor(provider: string, accent?: string): string {
  if (accent && accent !== "brand") {
    const found = AI_ACCENTS.find((a) => a.id === accent);
    if (found && found.color) return found.color;
  }
  return getAiProviderMeta(provider).brandColor;
}

const RELAY_ICON_PATHS: Record<AiRelayIconId, string> = {
  key: `<circle cx="7.5" cy="15.5" r="4"/><path d="M10.8 12.2L20 3M16 7l3 3M18.5 4.5l2 2"/>`,
  layers: `<polygon points="12 3 21 8 12 13 3 8 12 3"/><polyline points="3 13 12 18 21 13"/><polyline points="3 17.5 12 22 21 17.5"/>`,
  plane: `<path d="M21 3L10 14"/><polygon points="21 3 14 21 10 14 3 10 21 3"/>`,
  bolt: `<polygon points="13 2 4 14 11 14 10 22 20 10 13 10 13 2"/>`,
  link: `<path d="M10 13a5 5 0 0 0 7.5.5l2.5-2.5a5 5 0 0 0-7.1-7.1L11.5 5.3"/><path d="M14 11a5 5 0 0 0-7.5-.5L4 13a5 5 0 0 0 7.1 7.1l1.4-1.4"/>`,
  arrows: `<path d="M16 3l4 4-4 4"/><path d="M20 7H5"/><path d="M8 21l-4-4 4-4"/><path d="M4 17h15"/>`,
  box: `<path d="M21 8l-9-5-9 5v8l9 5 9-5V8z"/><path d="M3 8l9 5 9-5M12 13v9"/>`,
  blossom: `<circle cx="12" cy="12" r="2.5"/><path d="M12 4a3 3 0 0 1 0 5.5A3 3 0 0 1 12 4zM12 14.5a3 3 0 0 1 0 5.5 3 3 0 0 1 0-5.5zM4 12a3 3 0 0 1 5.5 0A3 3 0 0 1 4 12zM14.5 12a3 3 0 0 1 5.5 0 3 3 0 0 1-5.5 0z"/>`,
};

const PROVIDER_PATHS: Record<string, string> = {
  codex: `<path d="M12 3l7.5 4.3v9.4L12 21l-7.5-4.3V7.3L12 3z"/><path d="M9.5 10l2.5 2-2.5 2M13 14h2.5"/>`,
  claude: `<path d="M12 2.5v19M4.8 6.2l14.4 11.6M19.2 6.2L4.8 17.8M2.5 12h19"/>`,
  kimi: `<circle cx="12" cy="12" r="8.5"/><path d="M9 8v8M15 8l-5 4 5 4"/>`,
  kiro: `<path d="M12 3C7.5 3 4.5 6.3 4.5 11v7.5l2.5-2 2.5 2 2.5-2 2.5 2 2.5-2 2.5 2V11c0-4.7-3-8-7.5-8z"/><circle cx="9.5" cy="10.5" r="1" fill="currentColor" stroke="none"/><circle cx="14.5" cy="10.5" r="1" fill="currentColor" stroke="none"/>`,
  antigravity: `<path d="M4.5 19L12 4l7.5 15"/><path d="M7.5 14.5h9"/>`,
  deepseek: `<path d="M3 13c2.2-4.8 7-7 12-5.5 2.5.8 4.2 2.4 6 2-1 2.5-2.5 4-4.5 4.8C13.5 18 7.5 18 3 13z"/><circle cx="13.5" cy="10.5" r="1" fill="currentColor" stroke="none"/>`,
  opencode_go: `<rect x="3.5" y="5" width="17" height="14" rx="2.5"/><path d="M8.5 9.5L6 12l2.5 2.5M15.5 9.5L18 12l-2.5 2.5M13 9l-2 6"/>`,
  minimax: `<path d="M3 16c2.5-6.5 5-8 9-8s6.5 1.5 9 8"/><path d="M6.5 16c1.8-4 3.5-5 5.5-5s3.7 1 5.5 5"/>`,
  glm: `<path d="M5 7h14l-14 10h14"/>`,
  gemini: `<path d="M12 2.5c1.2 5.2 4.3 8.3 9.5 9.5-5.2 1.2-8.3 4.3-9.5 9.5-1.2-5.2-4.3-8.3-9.5-9.5 5.2-1.2 8.3-4.3 9.5-9.5z"/>`,
  doubao: `<circle cx="12" cy="12" r="8.5"/><circle cx="9.2" cy="10.5" r="1.2" fill="currentColor" stroke="none"/><circle cx="14.8" cy="10.5" r="1.2" fill="currentColor" stroke="none"/><path d="M9 14.5c1 1.3 5 1.3 6 0"/>`,
  workbuddy: `<rect x="4" y="6" width="16" height="12" rx="3"/><path d="M9 11v2M15 11v2M10 15h4M12 3v3"/>`,
  grok_bot: `<circle cx="12" cy="12" r="8.5"/><path d="M7.5 16.5L16.5 7.5"/>`,
};

export function aiProviderIcon(provider: string, relayIcon = "layers", size = 14): string {
  const isRelay =
    provider === "new_api" ||
    provider === "one_api" ||
    provider === "sub2api" ||
    provider === "relay_general" ||
    provider === "relay_custom";
  const path = isRelay
    ? RELAY_ICON_PATHS[(relayIcon as AiRelayIconId) || "layers"] ?? RELAY_ICON_PATHS.layers
    : PROVIDER_PATHS[provider] ?? RELAY_ICON_PATHS.layers;
  return `<svg class="np-icon ai-provider-ic" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${path}</svg>`;
}

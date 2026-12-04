import { PALETTES, type PaletteId, type UiTheme } from "./types";

const THEME_STORAGE_KEY = "hanbao.ui_theme";
const THEME_CHANNEL_NAME = "hanbao-ui-theme";

interface BurgerSkinTokens {
  lightAccent: string;
  lightAccent2: string;
  lightSoft: string;
  lightBorder: string;
  darkAccent: string;
  darkAccent2: string;
  darkSoft: string;
  darkBorder: string;
  ribbon: [string, string, string];
}

const SKIN_TOKENS: Record<PaletteId, BurgerSkinTokens> = {
  teal: {
    lightAccent: "#2D6670",
    lightAccent2: "#588C54",
    lightSoft: "rgba(45, 102, 112, 0.10)",
    lightBorder: "rgba(45, 102, 112, 0.45)",
    darkAccent: "#8CBA67",
    darkAccent2: "#5EB5A6",
    darkSoft: "rgba(140, 186, 103, 0.14)",
    darkBorder: "rgba(140, 186, 103, 0.55)",
    ribbon: ["#8CBA67", "#529B7B", "#32667B"],
  },
  butter: {
    lightAccent: "#566642",
    lightAccent2: "#7B8246",
    lightSoft: "rgba(86, 102, 66, 0.10)",
    lightBorder: "rgba(86, 102, 66, 0.45)",
    darkAccent: "#D8C872",
    darkAccent2: "#9EAE66",
    darkSoft: "rgba(216, 200, 114, 0.14)",
    darkBorder: "rgba(216, 200, 114, 0.55)",
    ribbon: ["#E5CF84", "#909654", "#576974"],
  },
  pink: {
    lightAccent: "#A84459",
    lightAccent2: "#6F8A6A",
    lightSoft: "rgba(168, 68, 89, 0.10)",
    lightBorder: "rgba(168, 68, 89, 0.45)",
    darkAccent: "#E88B9D",
    darkAccent2: "#9DC096",
    darkSoft: "rgba(232, 139, 157, 0.14)",
    darkBorder: "rgba(232, 139, 157, 0.55)",
    ribbon: ["#F4B2BC", "#C95A71", "#8AA484"],
  },
  dusk: {
    lightAccent: "#6E4A59",
    lightAccent2: "#B2644D",
    lightSoft: "rgba(110, 74, 89, 0.10)",
    lightBorder: "rgba(110, 74, 89, 0.45)",
    darkAccent: "#EE9578",
    darkAccent2: "#C28A9E",
    darkSoft: "rgba(238, 149, 120, 0.14)",
    darkBorder: "rgba(238, 149, 120, 0.55)",
    ribbon: ["#EE9578", "#9D6164", "#513D47"],
  },
  lilac: {
    lightAccent: "#694B8E",
    lightAccent2: "#8B69AC",
    lightSoft: "rgba(105, 75, 142, 0.10)",
    lightBorder: "rgba(105, 75, 142, 0.45)",
    darkAccent: "#B796DF",
    darkAccent2: "#9472B5",
    darkSoft: "rgba(183, 150, 223, 0.14)",
    darkBorder: "rgba(183, 150, 223, 0.55)",
    ribbon: ["#C5ACE6", "#9472B5", "#74549A"],
  },
  slate: {
    lightAccent: "#3C4D58",
    lightAccent2: "#8B6926",
    lightSoft: "rgba(60, 77, 88, 0.10)",
    lightBorder: "rgba(60, 77, 88, 0.45)",
    darkAccent: "#F0C068",
    darkAccent2: "#8BA6B5",
    darkSoft: "rgba(240, 192, 104, 0.14)",
    darkBorder: "rgba(240, 192, 104, 0.55)",
    ribbon: ["#3C4D58", "#8D855E", "#DCA347"],
  },
  black: {
    lightAccent: "#6A4728",
    lightAccent2: "#946438",
    lightSoft: "rgba(106, 71, 40, 0.10)",
    lightBorder: "rgba(106, 71, 40, 0.45)",
    darkAccent: "#D8A16B",
    darkAccent2: "#B08458",
    darkSoft: "rgba(216, 161, 107, 0.14)",
    darkBorder: "rgba(216, 161, 107, 0.55)",
    ribbon: ["#4E4237", "#946840", "#CD965D"],
  },
  blue: {
    lightAccent: "#2E4A7F",
    lightAccent2: "#44649D",
    lightSoft: "rgba(46, 74, 127, 0.10)",
    lightBorder: "rgba(46, 74, 127, 0.45)",
    darkAccent: "#7CA2DF",
    darkAccent2: "#A5C0EE",
    darkSoft: "rgba(124, 162, 223, 0.14)",
    darkBorder: "rgba(124, 162, 223, 0.55)",
    ribbon: ["#8BAEE6", "#44649D", "#2E4A7F"],
  },
};

function normalizeTheme(raw: string | null | undefined): UiTheme {
  return raw === "console" ? "console" : "light";
}

export function getUiTheme(): UiTheme {
  try {
    return normalizeTheme(window.localStorage.getItem(THEME_STORAGE_KEY));
  } catch {
    return "light";
  }
}

export function applyUiTheme(theme: UiTheme): void {
  const root = document.documentElement;
  root.dataset.npTheme = theme;
  root.classList.toggle("np-console", theme === "console");
}

let broadcastChannel: BroadcastChannel | null = null;
function getChannel(): BroadcastChannel | null {
  if (typeof BroadcastChannel === "undefined") return null;
  if (!broadcastChannel) {
    try {
      broadcastChannel = new BroadcastChannel(THEME_CHANNEL_NAME);
    } catch {
      return null;
    }
  }
  return broadcastChannel;
}

export function setUiTheme(theme: UiTheme): void {
  const next = normalizeTheme(theme);
  applyUiTheme(next);
  try {
    window.localStorage.setItem(THEME_STORAGE_KEY, next);
  } catch {
    // ignore storage restriction
  }
  try {
    getChannel()?.postMessage({ theme: next });
  } catch {
    // ignore channel error
  }
}

export function subscribeUiTheme(onChange: (theme: UiTheme) => void): () => void {
  let current = getUiTheme();
  applyUiTheme(current);
  onChange(current);

  const notifyIfChanged = (candidate: UiTheme) => {
    if (candidate !== current) {
      current = candidate;
      applyUiTheme(candidate);
      onChange(candidate);
    }
  };

  const onStorage = (e: StorageEvent) => {
    if (e.key === THEME_STORAGE_KEY) {
      notifyIfChanged(normalizeTheme(e.newValue));
    }
  };
  window.addEventListener("storage", onStorage);

  const ch = getChannel();
  const onMsg = (e: MessageEvent<{ theme?: string }>) => {
    if (e.data && typeof e.data.theme === "string") {
      notifyIfChanged(normalizeTheme(e.data.theme));
    }
  };
  ch?.addEventListener("message", onMsg);

  const onFocusOrVisible = () => {
    notifyIfChanged(getUiTheme());
  };
  window.addEventListener("focus", onFocusOrVisible);
  document.addEventListener("visibilitychange", onFocusOrVisible);

  return () => {
    window.removeEventListener("storage", onStorage);
    ch?.removeEventListener("message", onMsg);
    window.removeEventListener("focus", onFocusOrVisible);
    document.removeEventListener("visibilitychange", onFocusOrVisible);
  };
}

/**
 * Applies the selected burger skin's calibrated NASA-Punk tokens onto :root
 * so both Light Print and Dark Console modes stay unified and legible.
 */
export function applyBurgerTheme(paletteId: PaletteId): void {
  const pal = PALETTES.find((p) => p.id === paletteId) || PALETTES[0];
  const skin = SKIN_TOKENS[pal.id] || SKIN_TOKENS.teal;
  const root = document.documentElement.style;

  root.setProperty("--burger-bun", pal.bun);
  root.setProperty("--burger-lettuce", pal.lettuce);
  root.setProperty("--burger-accent", pal.accent);
  root.setProperty("--burger-grad-0", skin.ribbon[0]);
  root.setProperty("--burger-grad-1", skin.ribbon[1]);
  root.setProperty("--burger-grad-2", skin.ribbon[2]);
  root.setProperty(
    "--burger-arc-gradient",
    `linear-gradient(90deg, ${skin.ribbon[0]} 0%, ${skin.ribbon[1]} 52%, ${skin.ribbon[2]} 100%)`
  );

  root.setProperty("--skin-light-accent", skin.lightAccent);
  root.setProperty("--skin-light-accent-2", skin.lightAccent2);
  root.setProperty("--skin-light-soft", skin.lightSoft);
  root.setProperty("--skin-light-border", skin.lightBorder);

  root.setProperty("--skin-dark-accent", skin.darkAccent);
  root.setProperty("--skin-dark-accent-2", skin.darkAccent2);
  root.setProperty("--skin-dark-soft", skin.darkSoft);
  root.setProperty("--skin-dark-border", skin.darkBorder);
}

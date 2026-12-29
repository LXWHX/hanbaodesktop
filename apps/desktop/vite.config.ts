import fs from "node:fs";
import path from "node:path";
import { defineConfig, type Plugin } from "vite";

function copyDirFiltered(
  src: string,
  dest: string,
  allowedExts: Set<string>,
) {
  if (!fs.existsSync(src)) return;
  fs.mkdirSync(dest, { recursive: true });
  for (const entry of fs.readdirSync(src, { withFileTypes: true })) {
    const srcPath = path.join(src, entry.name);
    const destPath = path.join(dest, entry.name);
    if (entry.isDirectory()) {
      copyDirFiltered(srcPath, destPath, allowedExts);
    } else if (entry.isFile()) {
      const ext = path.extname(entry.name).toLowerCase();
      if (allowedExts.has(ext)) {
        fs.copyFileSync(srcPath, destPath);
      }
    }
  }
}

const MIME_MAP: Record<string, string> = {
  ".js": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".webp": "image/webp",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".json": "application/json; charset=utf-8",
  ".woff2": "font/woff2",
};

/**
 * Serves `assets/burger-motion/*` under `/burger-motion/src/*` during `vite dev`
 * and copies `.js` files into `dist/burger-motion/src/` during `vite build`.
 */
function burgerMotionPlugin(): Plugin {
  const motionRoot = path.resolve(__dirname, "assets/burger-motion");
  return {
    name: "hanbao-burger-motion",
    configureServer(server) {
      server.middlewares.use("/burger-motion/src", (req, res, next) => {
        const cleanUrl = (req.url || "").split("?")[0].replace(/^\/+/, "");
        const target = path.resolve(motionRoot, cleanUrl);
        if (
          !target.startsWith(motionRoot) ||
          !fs.existsSync(target) ||
          fs.statSync(target).isDirectory()
        ) {
          next();
          return;
        }
        const ext = path.extname(target).toLowerCase();
        res.setHeader("Content-Type", MIME_MAP[ext] ?? "application/octet-stream");
        res.setHeader("Cache-Control", "no-store");
        fs.createReadStream(target).pipe(res);
      });
    },
    writeBundle(options) {
      const outDir = options.dir ? path.resolve(options.dir) : path.resolve(__dirname, "dist");
      if (!fs.existsSync(motionRoot)) return;
      copyDirFiltered(motionRoot, path.join(outDir, "burger-motion/src"), new Set([".js"]));
    },
  };
}

/**
 * Serves `${proDir}/assets/*` under `/pro-assets/*` during `vite dev`
 * and copies it into `dist/pro-assets/` during `vite build`.
 */
function proAssetsPlugin(proDir: string): Plugin {
  const assetsRoot = path.resolve(proDir, "assets");
  return {
    name: "hanbao-pro-assets",
    configureServer(server) {
      server.middlewares.use("/pro-assets", (req, res, next) => {
        const cleanUrl = (req.url || "").split("?")[0].replace(/^\/+/, "");
        const target = path.resolve(assetsRoot, cleanUrl);
        if (
          !target.startsWith(assetsRoot) ||
          !fs.existsSync(target) ||
          fs.statSync(target).isDirectory()
        ) {
          next();
          return;
        }
        const ext = path.extname(target).toLowerCase();
        res.setHeader("Content-Type", MIME_MAP[ext] ?? "application/octet-stream");
        res.setHeader("Cache-Control", "no-store");
        fs.createReadStream(target).pipe(res);
      });
    },
    writeBundle(options) {
      const outDir = options.dir ? path.resolve(options.dir) : path.resolve(__dirname, "dist");
      if (!fs.existsSync(assetsRoot)) return;
      const proAssetsOut = path.join(outDir, "pro-assets");
      for (const entry of fs.readdirSync(assetsRoot, { withFileTypes: true })) {
        if (!entry.isDirectory() || entry.name === "palettes") continue;
        const allowedExts =
          entry.name === "skins-webp"
            ? new Set([".webp", ".json"])
            : entry.name === "game-ui"
              ? new Set([".webp", ".jpg", ".jpeg", ".png", ".woff2"])
              : new Set([".js"]);
        copyDirFiltered(
          path.join(assetsRoot, entry.name),
          path.join(proAssetsOut, entry.name),
          allowedExts,
        );
      }
    },
  };
}

export default defineConfig(() => {
  const proDir = process.env.HANBAO_PRO_DIR
    ? path.resolve(process.env.HANBAO_PRO_DIR)
    : null;

  const variant = proDir ? "pro" : "community";

  const rendererAlias = proDir
    ? path.resolve(proDir, "frontend-pro/pet-renderer/index.ts")
    : path.resolve(__dirname, "src/pet/basic-renderer.ts");

  const menuExtAlias = proDir
    ? path.resolve(proDir, "frontend-pro/pet-menu-ext/index.ts")
    : path.resolve(__dirname, "src/pet-menu/noop-extension.ts");

  const islandEntryAlias = proDir
    ? path.resolve(proDir, "frontend-pro/pet-renderer/island-entry.ts")
    : path.resolve(__dirname, "src/island/noop-island-entry.ts");

  const inputs = {
    island: path.resolve(__dirname, "src/island/index.html"),
    onboarding: path.resolve(__dirname, "src/onboarding/index.html"),
    "taskbar-battery": path.resolve(__dirname, "src/taskbar-battery/index.html"),
    pet: path.resolve(__dirname, "src/pet/index.html"),
    "pet-menu": path.resolve(__dirname, "src/pet-menu/index.html"),
    "lyrics-overlay": path.resolve(__dirname, "src/lyrics/index.html"),
    updater: path.resolve(__dirname, "src/updater/index.html"),
  };

  const fsAllow = [__dirname, fs.realpathSync(__dirname)];
  if (proDir) {
    fsAllow.push(proDir);
  }

  return {
    root: __dirname,
    clearScreen: false,
    define: {
      __HANBAO_VARIANT__: JSON.stringify(variant),
    },
    server: {
      port: 1420,
      strictPort: true,
      fs: {
        allow: fsAllow,
      },
    },
    resolve: {
      alias: {
        "@hanbao-pro/pet-renderer": rendererAlias,
        "@hanbao-pro/pet-menu-ext": menuExtAlias,
        "@hanbao-pro/island-entry": islandEntryAlias,
        "@hanbao-shared": path.resolve(__dirname, "src/shared"),
        "@tauri-apps/api": path.resolve(__dirname, "node_modules/@tauri-apps/api"),
      },
    },
    plugins: [
      burgerMotionPlugin(),
      ...(proDir ? [proAssetsPlugin(proDir)] : []),
    ],
    build: {
      target: "es2022",
      outDir: "dist",
      emptyOutDir: true,
      sourcemap: variant === "pro" ? false : undefined,
      rollupOptions: {
        input: inputs,
      },
    },
  };
});

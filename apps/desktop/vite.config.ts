import fs from "node:fs";
import path from "node:path";
import { defineConfig, type Plugin } from "vite";

const BURGER_MOTION_SRC = path.resolve("E:/个人网站/personal_icon/burger-motion/src");

function copyDirRecursive(src: string, dest: string) {
  fs.mkdirSync(dest, { recursive: true });
  for (const entry of fs.readdirSync(src, { withFileTypes: true })) {
    const srcPath = path.join(src, entry.name);
    const destPath = path.join(dest, entry.name);
    if (entry.isDirectory()) {
      copyDirRecursive(srcPath, destPath);
    } else if (entry.isFile() && entry.name.endsWith(".js")) {
      fs.copyFileSync(srcPath, destPath);
    }
  }
}

/**
 * Serves `E:\个人网站\personal_icon\burger-motion\src` directly during `vite dev`
 * and bundles its 20 vanilla JS files into `dist/burger-motion/src` during `vite build`.
 */
function burgerMotionPlugin(): Plugin {
  return {
    name: "hanbao-burger-motion-ssot",
    configureServer(server) {
      server.middlewares.use("/burger-motion/src", (req, res, next) => {
        const cleanUrl = (req.url || "").split("?")[0].replace(/^\/+/, "");
        const target = path.resolve(BURGER_MOTION_SRC, cleanUrl);
        if (!target.startsWith(BURGER_MOTION_SRC) || !fs.existsSync(target) || fs.statSync(target).isDirectory()) {
          next();
          return;
        }
        res.setHeader("Content-Type", "application/javascript; charset=utf-8");
        res.setHeader("Cache-Control", "no-store");
        fs.createReadStream(target).pipe(res);
      });
    },
    writeBundle(options) {
      const outDir = options.dir ? path.resolve(options.dir) : path.resolve(__dirname, "dist");
      if (fs.existsSync(BURGER_MOTION_SRC)) {
        copyDirRecursive(BURGER_MOTION_SRC, path.join(outDir, "burger-motion", "src"));
      }
    },
  };
}

export default defineConfig(({ mode }) => {
  const variant =
    process.env.HANBAO_VARIANT === "lite" || mode === "lite" ? "lite" : "full";
  const isLite = variant === "lite";

  const baseInputs = {
    island: path.resolve(__dirname, "src/island/index.html"),
    onboarding: path.resolve(__dirname, "src/onboarding/index.html"),
    "taskbar-battery": path.resolve(__dirname, "src/taskbar-battery/index.html"),
  };

  const fullInputs = {
    ...baseInputs,
    pet: path.resolve(__dirname, "src/pet/index.html"),
    "pet-menu": path.resolve(__dirname, "src/pet-menu/index.html"),
  };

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
        allow: isLite ? [__dirname] : [__dirname, BURGER_MOTION_SRC],
      },
    },
    resolve: isLite
      ? undefined
      : {
          alias: {
            "@burger-motion": BURGER_MOTION_SRC,
          },
        },
    plugins: isLite ? [] : [burgerMotionPlugin()],
    build: {
      target: "es2022",
      outDir: "dist",
      emptyOutDir: true,
      rollupOptions: {
        input: isLite ? baseInputs : fullInputs,
      },
    },
  };
});

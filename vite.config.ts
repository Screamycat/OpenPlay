import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
// @ts-expect-error type error without @types/node package
import process from "node:process";
import path from "node:path";
const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(() => ({
  base: "./",
  build: {
    cssTarget: "chrome100",
  },
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      "@tauri-apps/api/core": path.resolve(import.meta.dirname || process.cwd(), "src/utils/ipc.ts"),
      "@tauri-apps/api/event": path.resolve(import.meta.dirname || process.cwd(), "src/utils/ipc.ts"),
      "@tauri-apps/api/window": path.resolve(import.meta.dirname || process.cwd(), "src/utils/ipc.ts"),
      "@tauri-apps/api/app": path.resolve(import.meta.dirname || process.cwd(), "src/utils/ipc.ts"),
      "@tauri-apps/plugin-opener": path.resolve(import.meta.dirname || process.cwd(), "src/utils/ipc.ts"),
    },
  },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`, build outputs, and documentation files
      ignored: [
        "**/src-tauri/**",
        "**/android/**",
        "**/target/**",
        "**/dist/**",
        "**/dist-electron/**",
        "**/node_modules/**",
        "**/.git/**",
        "**/ROADMAP.md",
      ],
    },
  },
}));

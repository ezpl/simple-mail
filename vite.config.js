import { defineConfig } from "vite";
import { sveltekit } from "@sveltejs/kit/vite";
import adapter from "@sveltejs/adapter-static";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";

// @ts-expect-error process is a nodejs global
const host = process.env.TAURI_DEV_HOST;

// https://vitejs.dev/config/
export default defineConfig(async () => ({
  // Tauri has no Node.js server for SSR, so adapter-static prerenders the app (SSG).
  plugins: [sveltekit({ adapter: adapter(), preprocess: vitePreprocess(), alias: { $lib: "src/lib" } })],

  // Desktop app: bundle loads from disk, so the default 500 kB web-oriented
  // warning threshold doesn't apply. Raise it to silence the noise.
  build: {
    chunkSizeWarningLimit: 1000,
  },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 2040,
    strictPort: true,
    // The checkout lives under C:\~Data; Vite's file-serving check rejects that path.
    fs: { strict: false },
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 2041,
        }
      : undefined,
    watch: {
      // 3. tell vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));

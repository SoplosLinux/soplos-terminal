import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// Tauri expects a fixed port and ignores the src-tauri directory for HMR.
export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  build: { chunkSizeWarningLimit: 2000 },
  server: {
    port: 1431,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
});

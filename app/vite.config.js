import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [svelte()],
  // La política de seguridad no admite fuentes incrustadas como data:.
  build: { assetsInlineLimit: 0 },
  // Tauri indica aquí para qué sistema compila.
  envPrefix: ["VITE_", "TAURI_ENV_PLATFORM"],
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
});

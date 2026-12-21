import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, loadEnv } from "vite";

const DEV_PORT = 1430;
const DEFAULT_DEV_DEPOT = "https://127.0.0.1:8787";

// The Depot serves this app at /admin/ (PATINA_DEPOT_ADMIN_DIR). In `pnpm dev`,
// API calls go to a local Depot (PATINA_DEPOT_DEV_URL), whose certificate is self-signed.
export default defineConfig(({ mode }) => {
  const depotUrl =
    loadEnv(mode, ".", "PATINA_DEPOT_DEV_").PATINA_DEPOT_DEV_URL ?? DEFAULT_DEV_DEPOT;
  return {
    base: "/admin/",
    plugins: [react(), tailwindcss()],
    clearScreen: false,
    server: {
      port: DEV_PORT,
      strictPort: true,
      proxy: { "/api": { target: depotUrl, secure: false } },
    },
  };
});

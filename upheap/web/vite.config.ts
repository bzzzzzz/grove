import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

import { keptTheme, mermaidFrame } from "../../web/shared/vite.ts";

// In development the API server runs separately, and the dev server forwards API calls to it.
const apiTarget = process.env.API_PROXY_TARGET ?? "http://localhost:8137";

export default defineConfig({
  plugins: [react(), tailwindcss(), keptTheme("upheap.theme"), mermaidFrame(import.meta.dirname)],
  server: { proxy: { "/api": { target: apiTarget, changeOrigin: true } } },
});

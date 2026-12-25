import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

import { buildWithMermaidFrame, mermaidFrameInDev } from "../../../web/shared/vite.ts";

// In development `grove browse serve` runs separately, at the port `[browse]` names (4871 by default); the dev server
// forwards API calls to it. `changeOrigin` sends the server's own address as the `Host`, which its guard asks for.
const apiTarget = process.env.API_PROXY_TARGET ?? "http://127.0.0.1:4871";

export default defineConfig({
  plugins: [react(), tailwindcss(), mermaidFrameInDev()],
  build: buildWithMermaidFrame(import.meta.dirname),
  server: {
    proxy: {
      "/api": { target: apiTarget, changeOrigin: true },
      "/sign-in": { target: apiTarget, changeOrigin: true },
    },
  },
});

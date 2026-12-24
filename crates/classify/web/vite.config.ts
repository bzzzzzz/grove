import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

import { buildWithMermaidFrame, mermaidFrameInDev } from "../../../web/shared/vite.ts";

// In development `grove classify serve` runs separately, at the port `[classify]` names (4872 by default); the dev
// server forwards API calls to it, and the link that signs in: open the path and code of `grove classify url` on the
// dev server at 127.0.0.1. The server's guard asks for its own address as the `Host` and the `Origin`.
const apiTarget = process.env.API_PROXY_TARGET ?? "http://127.0.0.1:4872";
const api = { target: apiTarget, changeOrigin: true, headers: { origin: apiTarget } };

export default defineConfig({
  plugins: [react(), tailwindcss(), mermaidFrameInDev()],
  build: buildWithMermaidFrame(import.meta.dirname),
  server: {
    host: "127.0.0.1",
    proxy: { "/api": api, "/sign-in": api },
  },
});

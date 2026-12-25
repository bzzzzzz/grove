import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// In development `grove home serve` runs separately, at the port `[home]` names (4874 by default); the dev server
// forwards API calls to it, and the link that lets a browser in. The pages refuse to be framed by the dev server's
// address, so to see them in it, build the app and run `grove home serve`.
const apiTarget = process.env.API_PROXY_TARGET ?? "http://127.0.0.1:4874";
const api = { target: apiTarget, changeOrigin: true, headers: { origin: apiTarget } };

export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: { host: "127.0.0.1", proxy: { "/api": api, "/sign-in": api } },
});

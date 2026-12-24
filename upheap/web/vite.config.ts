import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, type ProxyOptions } from "vite";

import { buildWithMermaidFrame, mermaidFrameInDev } from "../../web/shared/vite.ts";

// In development the API server runs separately; the dev server forwards API calls to it. `API_PROXY_TARGET` may name
// a deployed server (`https://…`), to try local web changes against its data.
const apiTarget = process.env.API_PROXY_TARGET ?? "http://localhost:8137";

const api: ProxyOptions = {
  target: apiTarget,
  // A deployed server sits behind a proxy that routes by host name, so the request names the target's host.
  changeOrigin: true,
  // An https server marks its cookies `Secure`, which not every browser keeps for http://localhost, and names them
  // `__Host-…`, which a browser refuses without `Secure`. So the browser gets them unprefixed and without `Secure`,
  // and the server gets its names back.
  configure: (proxy) => {
    proxy.on("proxyRes", (response) => {
      const cookies = response.headers["set-cookie"];
      if (cookies) {
        response.headers["set-cookie"] = cookies.map((cookie) =>
          cookie.replace(/^__Host-/, "").replace(/; Secure/i, ""),
        );
      }
    });
    if (apiTarget.startsWith("https://")) {
      proxy.on("proxyReq", (request) => {
        const cookie = request.getHeader("cookie");
        if (typeof cookie === "string") {
          request.setHeader("cookie", cookie.replace(/(^|; )(heap_session|upheap_oidc)=/g, "$1__Host-$2="));
        }
      });
    }
  },
};

export default defineConfig({
  plugins: [react(), tailwindcss(), mermaidFrameInDev()],
  build: buildWithMermaidFrame(import.meta.dirname),
  server: {
    proxy: { "/api": api, "/healthz": api, "/readyz": api },
  },
});

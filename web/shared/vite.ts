// What the Vite configurations of the apps share. Imported by its path, so that Vite bundles it.
import { join } from "node:path";
import type { Plugin, ServerOptions } from "vite";

/**
 * Applies the theme that the app keeps under `key` (src/theme.ts) before the first paint, so a dark choice on a light
 * device doesn't flash light while the app loads. The server allows this script by its hash
 * (crates/local/src/web_app.rs), so it stays inline, and any change to it is picked up by the next build.
 */
export function keptTheme(key: string): Plugin {
  const script = `
      try {
        const theme = localStorage.getItem(${JSON.stringify(key)});
        if (theme === "light" || theme === "dark") {
          document.documentElement.dataset.theme = theme;
          document.documentElement.style.colorScheme = theme;
        }
      } catch {
        // Storage is blocked or unavailable: System, which theme.css follows on its own.
      }
    `;
  return {
    name: "kept-theme",
    transformIndexHtml: {
      // Before Vite adds the app's CSS, which a script after it would wait for.
      order: "pre",
      handler: (_, { path }) => (path === FRAME_PAGE ? [] : [{ tag: "script", children: script, injectTo: "head" }]),
    },
  };
}

const FRAME_PAGE = "/mermaid-frame.html";

/** The page Mermaid draws in, which loads the module `script`: the app shows it in a hidden, sandboxed frame. */
const framePage = (script: string) => `<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <script type="module">import ${JSON.stringify(script)};</script>
  </head>
  <body></body>
</html>
`;

/**
 * Serves and builds `mermaid-frame.html`, the page Mermaid draws in (src/mermaidFrame.ts), beside the `index.html` of the
 * app in the folder `app`. It is an entry of its own, so Mermaid stays out of the app's code. The server gives it a
 * policy of its own (crates/local/src/web_app.rs).
 */
export function mermaidFrame(app: string): Plugin {
  const page = join(app, FRAME_PAGE);
  const script = join(import.meta.dirname, "src/mermaidFrame.ts");
  return {
    name: "mermaid-frame",
    enforce: "pre",
    config: () => ({
      build: {
        rollupOptions: {
          input: { main: join(app, "index.html"), mermaid: page },
          // Longer hashes than Vite's 8, so no script has a name an earlier build served: those were cached for a year
          // without `Access-Control-Allow-Origin`, and Chromium would answer the frame's CORS request from that copy
          // and block it.
          output: {
            entryFileNames: "assets/[name]-[hash:12].js",
            chunkFileNames: "assets/[name]-[hash:12].js",
          },
        },
      },
    }),
    resolveId: (id) => (id === page ? page : undefined),
    load: (id) => (id === page ? framePage(script) : undefined),
    // The frame has an opaque origin, so it loads its scripts with CORS and `Origin: null`, which the dev server
    // refuses. Allowing `null` outright would let a sandboxed frame on any site read the dev server while it runs, so
    // this allows it only when the `Referer` is the dev server itself, a header no other site can set. Chromium sends
    // no `Referer` for a frame page's `<script src>`, but does for a module it imports, hence the inline module.
    // Vite's client isn't in the page: it would be refused the same way, and the frame has nothing to reload.
    configureServer(server) {
      server.middlewares.use((request, response, next) => {
        const { origin, referer, host } = request.headers;
        if (origin === "null" && referer !== undefined && URL.parse(referer)?.host === host) {
          response.setHeader("Access-Control-Allow-Origin", "null");
        }
        if (request.url !== FRAME_PAGE) return next();
        response.setHeader("Content-Type", "text/html");
        response.end(framePage(`/@fs${script}`));
      });
    },
  };
}

/**
 * In development, the forwarding of API calls, and of the link that signs in, to the server that `grove <page> serve`
 * runs separately at `port`, which its configuration may change, or at API_PROXY_TARGET: open the path and code of
 * `grove <page> url` on the dev server at 127.0.0.1. The server's guard asks for its own address as the `Host` and the
 * `Origin`.
 */
export function localServer(port: number): ServerOptions {
  const target = process.env.API_PROXY_TARGET ?? `http://127.0.0.1:${port}`;
  const api = { target, changeOrigin: true, headers: { origin: target } };
  return { host: "127.0.0.1", proxy: { "/api": api, "/sign-in": api } };
}

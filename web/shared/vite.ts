// What the Vite configurations of the apps share. Imported by its path, so that Vite bundles it.
import { join } from "node:path";
import type { HtmlTagDescriptor, Plugin, ServerOptions } from "vite";

/**
 * Applies the theme that the app keeps under `key` (src/theme.ts) before the first paint, so a dark choice on a light
 * device doesn't flash light while the app loads. The server allows this script by its hash
 * (crates/local/src/web_app.rs), so it stays inline, and any change to it is picked up by the next build.
 */
const keptTheme = (key: string) => `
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

/**
 * What the heads of the apps' `index.html` share. `name` is what a phone's home screen calls the app, `themeKey` is
 * where it keeps its theme, and `viewport` is what it adds to the viewport's settings.
 */
export function appHead({ name, themeKey, viewport = "" }: AppHead): Plugin {
  const meta = (attrs: Record<string, string>): HtmlTagDescriptor => ({ tag: "meta", attrs, injectTo: "head-prepend" });
  const link = (attrs: Record<string, string>): HtmlTagDescriptor => ({ tag: "link", attrs, injectTo: "head-prepend" });
  const tags: HtmlTagDescriptor[] = [
    meta({ charset: "UTF-8" }),
    meta({ name: "viewport", content: `width=device-width, initial-scale=1.0, viewport-fit=cover${viewport}` }),
    meta({ name: "color-scheme", content: "light dark" }),
    link({ rel: "icon", href: "/favicon.svg", type: "image/svg+xml" }),
    // For a phone's home screen: iOS ignores the icons and the title of a manifest.
    link({ rel: "apple-touch-icon", href: "/apple-touch-icon.png" }),
    meta({ name: "apple-mobile-web-app-title", content: name }),
    // The browser's bar, and an installed app's status bar, take the canvas colour (--canvas in src/theme.css) of the
    // device's theme.
    meta({ name: "theme-color", media: "(prefers-color-scheme: light)", content: "#fafaf9" }),
    meta({ name: "theme-color", media: "(prefers-color-scheme: dark)", content: "#0c0a09" }),
    { tag: "script", children: keptTheme(themeKey), injectTo: "head" },
  ];
  return {
    name: "app-head",
    transformIndexHtml: {
      // Before Vite adds the app's CSS, which a script after it would wait for.
      order: "pre",
      handler: (_, { path }) => (path === FRAME_PAGE ? [] : tags),
    },
  };
}

interface AppHead {
  name: string;
  themeKey: string;
  viewport?: string;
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
 * In development, the forwarding of `paths`, API calls and the link that signs in, to the server that
 * `grove <page> serve` runs separately at `port`, which its configuration may change, or at API_PROXY_TARGET: open the
 * path and code of `grove <page> url` on the dev server at 127.0.0.1. The server's guard asks for its own address as
 * the `Host` and the `Origin`.
 */
export function localServer(port: number, paths = ["/api", "/sign-in"]): ServerOptions {
  const target = process.env.API_PROXY_TARGET ?? `http://127.0.0.1:${port}`;
  const forwarded = { target, changeOrigin: true, headers: { origin: target } };
  return { host: "127.0.0.1", proxy: Object.fromEntries(paths.map((path) => [path, forwarded])) };
}

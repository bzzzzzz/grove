// What the Vite configurations of the apps that draw diagrams share. Imported by its path, so that Vite bundles it.
import { join } from "node:path";
import type { BuildOptions, Plugin } from "vite";

const frameScript = '<script type="module" src="/src/mermaidFrame.ts"></script>';

// The page Mermaid draws in is a sandboxed frame with an opaque origin, so it loads its scripts with CORS and
// `Origin: null`, which the dev server refuses. Allowing `null` outright would let a sandboxed frame on any site read
// the dev server while it runs, so this allows it only when the `Referer` is the dev server itself, a header no other
// site can set. Chromium sends no `Referer` for a frame page's `<script src>`, but does for a module it imports, so in
// development the page imports its script from an inline module. Vite's client goes from it too: it would be refused
// the same way, and the frame has nothing to reload. A built app serves the page as it is.
export function mermaidFrameInDev(): Plugin {
  return {
    name: "mermaid-frame-in-dev",
    apply: "serve",
    configureServer(server) {
      server.middlewares.use((request, response, next) => {
        const { origin, referer, host } = request.headers;
        if (origin === "null" && referer !== undefined && URL.parse(referer)?.host === host) {
          response.setHeader("Access-Control-Allow-Origin", "null");
        }
        next();
      });
    },
    transformIndexHtml: {
      // After Vite has added its client to the page.
      order: "post",
      handler(html, { path }) {
        if (path !== "/mermaid-frame.html") return html;
        if (!html.includes(frameScript)) throw new Error("mermaid-frame.html no longer loads its script as expected");
        return html
          .replace(frameScript, '<script type="module">import "/src/mermaidFrame.ts";</script>')
          .replace('<script type="module" src="/@vite/client"></script>', "");
      },
    },
  };
}

/** The build of the app in the folder `app`: its `index.html`, and beside it the page Mermaid draws in. */
export function buildWithMermaidFrame(app: string): BuildOptions {
  return {
    // The page Mermaid draws in is an entry of its own, so Mermaid stays out of the app's code.
    rollupOptions: {
      input: {
        main: join(app, "index.html"),
        mermaid: join(app, "mermaid-frame.html"),
      },
      // Longer hashes than Vite's 8, so no script has a name an earlier build served: those were cached for a year
      // without `Access-Control-Allow-Origin`, and Chromium would answer the frame's CORS request from that copy and
      // block it.
      output: {
        entryFileNames: "assets/[name]-[hash:12].js",
        chunkFileNames: "assets/[name]-[hash:12].js",
      },
    },
  };
}

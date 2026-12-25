// What the tests share: for each worker a home of its own, with two graphs made by `grove init` and a configuration
// naming them, and `grove browse serve` on a free port, which every page of the worker's tests is opened from. The
// reader only reads, so the tests of one worker can share it; one that changes a file has a record of its own.
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test as base } from "@playwright/test";

const repository = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");
const serverBinary = process.env.E2E_SERVER_BINARY ?? join(repository, "target/debug/grove-browse");
const groveBinary = process.env.GROVE_BIN ?? join(repository, "target/debug/grove");

/** A 1×1 PNG, so the image has a size once loaded. */
const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
  "base64",
);

/** The files of the graphs, by path from the home. */
const FILES: Record<string, string | Buffer> = {
  "Notes/Projects/Alpha/Alpha.md": [
    "# Alpha",
    "",
    "See [the beta note](../Beta.md), [[Gamma]], [[Projects/Beta|beta by path]] and [[Nobody here]].",
    "",
    "![a picture](pic.png)",
    "",
    "![a remote picture](https://example.com/x.png)",
    "",
    "Out: [the web](https://example.com/). Bought: [the sofa](/Purchases/Sofa%20from%20Ikea.md), [odd ones](../../Purchases/C%23%20and%20100%25.md).",
    "",
  ].join("\n"),
  "Notes/Projects/Alpha/pic.png": PNG,
  "Notes/Projects/Beta.md": '+++\nstatus = "draft"\n+++\nThe beta text.\n',
  "Notes/Projects/settings.toml": "answer = 42\n",
  "Notes/Gamma.md": "Gamma's own text.\n",
  "Notes/Purchases/Sofa from Ikea.md": "A grey one.\n",
  "Notes/Purchases/C# and 100%.md": "Odd characters.\n",
  "Other/Hello.md": "Hello from the other graph.\n",
  "Other/Live.md": "As it was.\n",
  // Two graphs whose folders have one name.
  "Work/Plans/Today.md": "Planned at work.\n",
  "Home/Plans/Today.md": "Planned at home.\n",
  // Links written from the graph's root, as Obsidian's "absolute path in vault" writes them, and wikilinks with an
  // extension.
  "Notes/A/Note.md": [
    "[health](Areas/Health.md) and [[report.pdf]].",
    "",
    "![from the root](Projects/Alpha/pic.png)",
    "",
    "![[pic.png]]",
    "",
  ].join("\n"),
  "Notes/Areas/Health.md": "Health's own text.\n",
  "Notes/Projects/report.pdf": "%PDF-1.4\n",
  "Notes/Projects/Zebra.md": "Notes about the striped xylophone.\n",
  "Notes/Scripted.md": [
    "```html",
    '<pre id="r">static</pre>',
    `<img src="data:," onerror="document.getElementById('r').textContent='ran'">`,
    `<script>document.getElementById("r").textContent = "ran";</script>`,
    "```",
    "",
  ].join("\n"),
  "Notes/Diagrams.md": [
    "# Diagrams",
    "",
    "```mermaid",
    "graph TD; Start-->Finish",
    "```",
    "",
    // A fence inside a longer one is code, and isn't counted.
    "````md",
    "```html",
    "<p>Not a block</p>",
    "```",
    "````",
    "",
    "```html",
    "<title>Widget</title>",
    '<p style="height: 300px">Live widget</p>',
    "```",
    "",
    "   ```html",
    "   <title>Probe</title><p>Probe</p>",
    "   ```",
    "",
  ].join("\n"),
};

/** A port nothing listens on at the moment it is asked, picked by the OS. */
function freePort(): Promise<number> {
  return new Promise((resolvePort, reject) => {
    const probe = createServer();
    probe.once("error", reject);
    probe.listen(0, "127.0.0.1", () => {
      const address = probe.address();
      const port = typeof address === "object" && address ? address.port : 0;
      probe.close(() => resolvePort(port));
    });
  });
}

async function waitUntilReady(baseURL: string) {
  for (let attempt = 0; attempt < 300; attempt++) {
    try {
      if ((await fetch(`${baseURL}/api/graphs`)).ok) return;
    } catch {
      // Not answering yet.
    }
    await new Promise((done) => setTimeout(done, 100));
  }
  throw new Error(`the reader at ${baseURL} wasn't ready after 30 s`);
}

export const test = base.extend<{ cspViolations: string[] }, { server: { baseURL: string; home: string } }>({
  /** The page's console errors about the reader's Content-Security-Policy: the policy is part of the app, so a test
   * fails if it blocked anything. */
  cspViolations: [
    async ({ page }, use) => {
      const violations: string[] = [];
      page.on("console", (message) => {
        if (message.type() === "error" && message.text().includes("Content Security Policy")) {
          violations.push(message.text());
        }
      });
      await use(violations);
      expect(violations).toEqual([]);
    },
    { auto: true },
  ],
  server: [
    // eslint-disable-next-line no-empty-pattern -- Playwright reads the fixtures a function uses from its first parameter.
    async ({}, use) => {
      const home = mkdtempSync(join(tmpdir(), "grove-browse-e2e-"));
      for (const [path, contents] of Object.entries(FILES)) {
        mkdirSync(dirname(join(home, path)), { recursive: true });
        writeFileSync(join(home, path), contents);
      }
      const graphs = ["Notes", "Other", "Work/Plans", "Home/Plans"];
      for (const graph of graphs) execFileSync(groveBinary, ["init", join(home, graph)]);
      const port = await freePort();
      mkdirSync(join(home, ".config/typed-graph"), { recursive: true });
      writeFileSync(
        join(home, ".config/typed-graph/config.toml"),
        graphs.map((graph) => `[[graphs]]\nroot = "~/${graph}"\n`).join("") + `[browse]\nport = ${port}\n`,
      );
      const child = spawn(serverBinary, ["serve"], {
        stdio: ["ignore", "ignore", "inherit"],
        env: { ...process.env, HOME: home, GROVE_BIN: groveBinary },
      });
      const baseURL = `http://127.0.0.1:${port}`;
      try {
        await waitUntilReady(baseURL);
        await use({ baseURL, home });
      } finally {
        const exited = new Promise((done) => child.once("exit", done));
        child.kill("SIGTERM");
        await exited;
        rmSync(home, { recursive: true, force: true });
      }
    },
    { scope: "worker", timeout: 60_000 },
  ],
  baseURL: async ({ server }, use) => {
    await use(server.baseURL);
  },
});

export { expect };

// What the tests share: for each a home of its own with a graph, and `grove home`, `browse`, `classify` and `share`
// served over it on free ports. Nothing here reaches the Keychain, a model or another computer.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { createServer as createHttpServer, request } from "node:http";
import type { Socket } from "node:net";
import { join } from "node:path";
import { createSecureContext, TLSSocket } from "node:tls";
import { test as base, type FrameLocator, type Page } from "@playwright/test";

import { freePorts, Site } from "../../../../web/shared/e2e/site";

class Home extends Site<"home" | "browse" | "classify" | "share"> {
  protected prepare() {
    this.write("Life/graph.toml", 'format = "0.1"\n');
    this.write("Life/People/Ann.md", "# Ann\n\nA friend, who knows [Bob](Bob.md).\n");
    this.write("Life/People/Bob.md", `# Bob\n\n${"A long story.\n\n".repeat(200)}`);
    this.write("Life/Inbox/.keep", "");
    const { home, browse, classify, share } = this.ports;
    this.write(
      ".config/typed-graph/config.toml",
      `[home]\nport = ${home}\n[browse]\nport = ${browse}\n[classify]\nport = ${classify}\n[share]\nport = ${share}\n` +
        `[[graphs]]\nroot = "~/Life"\nextensions = ["classify"]\nclassify.agent = ["false"]\n`,
    );
  }

  /** A link that lets the browser in and lands on `path`. */
  link(path = "/"): string {
    return this.pageLink("home", path);
  }
}

/**
 * What stands in front of `grove share` for a phone, such as `tailscale serve`: HTTPS for `home.test`, on every port. The
 * browser reaches it as a proxy, so no name and no port of this computer is taken.
 */
export async function serveOutside(site: Home): Promise<{ proxy: string; close: () => void }> {
  const [key, cert] = [join(site.home, "key.pem"), join(site.home, "cert.pem")];
  execFileSync(
    "openssl",
    ["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=home.test"].concat(
      "-keyout",
      key,
      "-out",
      cert,
    ),
    { stdio: "ignore" },
  );
  const context = createSecureContext({ key: readFileSync(key), cert: readFileSync(cert) });
  const inside = createHttpServer((asked, answer) => {
    const passed = request(
      { host: "127.0.0.1", port: site.ports.share, method: asked.method, path: asked.url, headers: asked.headers },
      (got) => {
        answer.writeHead(got.statusCode ?? 502, got.rawHeaders);
        got.pipe(answer);
      },
    );
    passed.on("error", () => answer.destroy());
    asked.pipe(passed);
  });
  const outside = createHttpServer((_, answer) => answer.writeHead(502).end());
  outside.on("connect", (asked, socket: Socket) => {
    socket.on("error", () => undefined);
    if (!asked.url?.startsWith("home.test:")) {
      socket.end("HTTP/1.1 502 Not here\r\n\r\n");
      return;
    }
    socket.write("HTTP/1.1 200 OK\r\n\r\n");
    const secure = new TLSSocket(socket, { isServer: true, secureContext: context });
    secure.on("error", () => undefined);
    inside.emit("connection", secure);
  });
  await new Promise<void>((ready) => outside.listen(0, "127.0.0.1", ready));
  const address = outside.address();
  const port = typeof address === "object" && address ? address.port : 0;
  return {
    proxy: `http://127.0.0.1:${port}`,
    close: () => {
      outside.close();
      outside.closeAllConnections();
      inside.closeAllConnections();
    },
  };
}

/** The frame of a page, by its title in the bar. */
export const frameOf = (page: Page, title: string): FrameLocator => page.frameLocator(`iframe[title="${title}"]`);

export const test = base.extend<{ site: Home }>({
  // eslint-disable-next-line no-empty-pattern -- Playwright reads the fixtures a function uses from its first parameter.
  site: async ({}, use) => new Home(await freePorts("home", "browse", "classify", "share")).serve(use),
});

export { expect } from "@playwright/test";

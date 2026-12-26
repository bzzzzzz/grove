// What the tests share: for each a home of its own with a graph, and `grove home`, `browse`, `classify` and `share`
// served over it on free ports. Nothing here reaches the Keychain, a model or another computer.
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer as createHttpServer, request } from "node:http";
import { createServer, type Socket } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { createSecureContext, TLSSocket } from "node:tls";
import { fileURLToPath } from "node:url";
import { expect, test as base, type FrameLocator, type Page } from "@playwright/test";

const repository = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");
/** It finds the extensions beside itself. */
// Where globalSetup.ts leaves them.
const programs = join(repository, "bazel-bin/crates/home/web/e2e_programs");
const groveBinary = process.env.E2E_SERVER_BINARY ?? join(programs, "grove");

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

const SERVED = ["home", "browse", "classify", "share"] as const;
type Served = (typeof SERVED)[number];

export class Site {
  readonly home = mkdtempSync(join(tmpdir(), "grove-home-e2e-"));
  private running = new Map<Served, ChildProcess>();

  constructor(readonly ports: Record<Served, number>) {}

  write(path: string, content: string) {
    mkdirSync(dirname(join(this.home, path)), { recursive: true });
    writeFileSync(join(this.home, path), content);
  }

  read(path: string): string {
    return readFileSync(join(this.home, path), "utf8");
  }

  private get env() {
    return { ...process.env, HOME: this.home, GROVE_SECURITY: "files" };
  }

  grove(args: string[]): string {
    return execFileSync(groveBinary, args, {
      cwd: this.home,
      env: this.env,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
    }).trim();
  }

  prepare() {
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

  async start(name: Served) {
    const child = spawn(groveBinary, [name, "serve"], {
      cwd: this.home,
      env: this.env,
      stdio: ["ignore", "pipe", "inherit"],
    });
    this.running.set(name, child);
    await new Promise<void>((ready, failed) => {
      child.stdout.on("data", (line) => String(line).includes("serving") && ready());
      child.once("exit", () => {
        // There is nothing left to stop.
        if (this.running.get(name) === child) this.running.delete(name);
        failed(new Error(`${name} ended`));
      });
    });
  }

  async stop(name: Served) {
    const child = this.running.get(name);
    if (!child) return;
    this.running.delete(name);
    const exited = new Promise((done) => child.once("exit", done));
    child.kill("SIGTERM");
    await exited;
  }

  async end() {
    await Promise.all([...this.running.keys()].map((name) => this.stop(name)));
    rmSync(this.home, { recursive: true, force: true });
  }

  /** A link that lets the browser in and lands on `path`. */
  link(path = "/"): string {
    return this.grove(["home", "url", "--path", path]);
  }
}

/**
 * What stands in front of `grove share` for a phone, such as `tailscale serve`: HTTPS for `home.test`, on every port. The
 * browser reaches it as a proxy, so no name and no port of this computer is taken.
 */
export async function serveOutside(site: Site): Promise<{ proxy: string; close: () => void }> {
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

export const test = base.extend<{ site: Site }>({
  // eslint-disable-next-line no-empty-pattern -- Playwright reads the fixtures a function uses from its first parameter.
  site: async ({}, use) => {
    const ports = await Promise.all(SERVED.map(freePort));
    const site = new Site(Object.fromEntries(SERVED.map((name, at) => [name, ports[at]])) as Record<Served, number>);
    try {
      site.prepare();
      await Promise.all(SERVED.map((name) => site.start(name)));
      await use(site);
    } finally {
      await site.end();
    }
  },
});

export { expect };

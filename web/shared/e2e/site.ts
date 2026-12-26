// A home of a test's own, with graphs and a configuration, and the pages of `grove` served over it on free ports.
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

/** A 1×1 PNG, so the image has a size once loaded. */
export const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
  "base64",
);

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

/** A free port for each of `names`, extensions that serve a page. */
export async function freePorts<Name extends string>(...names: Name[]): Promise<Record<Name, number>> {
  const ports = await Promise.all(names.map(async (name) => [name, await freePort()] as const));
  return Object.fromEntries(ports) as Record<Name, number>;
}

/**
 * As macOS's `security`, which keeps the secrets, with a file for each in the test's home. `grove` finds it there first,
 * so the person's own Keychain is left alone.
 */
const SECURITY = `#!/bin/sh
if [ "$1" = -i ]; then read -r command; set -- $command
  printf %s "$8" | perl -ne 'print pack(q(H*), $_)' > "$HOME/$4.$6"; exit; fi
[ -e "$HOME/$3.$5" ] || exit 44
[ "$6" = -w ] && cat "$HOME/$3.$5" && echo; exit 0
`;

/** `Name` is the extensions it serves. */
export abstract class Site<Name extends string> {
  readonly home = mkdtempSync(join(tmpdir(), "grove-e2e-"));
  private running = new Map<Name, ChildProcess>();

  constructor(readonly ports: Record<Name, number>) {
    this.standIn("security", SECURITY);
  }

  /** Writes the graphs, and the configuration with the ports. */
  protected abstract prepare(): void;

  /** What the programs run with. */
  protected get env(): NodeJS.ProcessEnv {
    return { ...process.env, HOME: this.home, PATH: `${join(this.home, "stand-ins")}:${process.env.PATH ?? ""}` };
  }

  /** Has the programs run this in place of the system's program called `name`. */
  standIn(name: string, script: string) {
    this.write(`stand-ins/${name}`, script, 0o755);
  }

  write(path: string, content: string | Buffer, mode = 0o644) {
    mkdirSync(dirname(join(this.home, path)), { recursive: true });
    writeFileSync(join(this.home, path), content, { mode });
  }

  read(path: string): string {
    return readFileSync(join(this.home, path), "utf8");
  }

  grove(args: string[], input = ""): string {
    const run = { cwd: this.home, env: this.env, encoding: "utf8", input, stdio: "pipe" } as const;
    return execFileSync(process.env.E2E_GROVE ?? "", args, run).trim();
  }

  baseURL(name: Name): string {
    return `http://127.0.0.1:${this.ports[name]}`;
  }

  /** A link that signs in and lands on the page at `path`. */
  protected pageLink(name: Name, path: string): string {
    return this.grove([name, "url", "--path", path]);
  }

  /** Serves a page, and waits until it answers. */
  async start(name: Name) {
    const child = spawn(process.env.E2E_GROVE ?? "", [name, "serve"], {
      cwd: this.home,
      env: this.env,
      stdio: ["ignore", "ignore", "inherit"],
    });
    this.running.set(name, child);
    for (let attempt = 0; attempt < 600; attempt++) {
      if (child.exitCode !== null || child.signalCode !== null) {
        // There is nothing left to stop.
        this.running.delete(name);
        throw new Error(`grove ${name} serve ended`);
      }
      try {
        await fetch(this.baseURL(name));
        return;
      } catch {
        // Not answering yet.
      }
      await new Promise((done) => setTimeout(done, 50));
    }
    throw new Error(`grove ${name} serve didn't answer in 30 s`);
  }

  async stop(name: Name) {
    const child = this.running.get(name);
    if (!child) return;
    this.running.delete(name);
    const exited = new Promise((done) => child.once("exit", done));
    child.kill("SIGTERM");
    await exited;
  }

  /** Runs `use` with every page served, and leaves nothing behind. */
  async serve(use: (site: this) => Promise<void>) {
    try {
      this.prepare();
      await Promise.all((Object.keys(this.ports) as Name[]).map((name) => this.start(name)));
      await use(this);
    } finally {
      await Promise.all([...this.running.keys()].map((name) => this.stop(name)));
      rmSync(this.home, { recursive: true, force: true });
    }
  }
}

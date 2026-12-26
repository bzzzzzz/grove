// What the tests share: for each test a home of its own, with a graph whose captures a script has classified, and
// `grove classify serve` over it on a free port. Nothing here reaches the Keychain, Quick Look or a model: each is a
// script.
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test as base } from "@playwright/test";

const repository = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");
/** It finds `grove-classify` beside itself. */
// Where globalSetup.ts leaves them.
const programs = join(repository, "bazel-bin/crates/classify/web/e2e_programs");
const groveBinary = process.env.E2E_SERVER_BINARY ?? join(programs, "grove");

const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
  "base64",
);

/** As `security`, with an item in a file: its name is `<service>.<account>`. */
const SECURITY = `#!/bin/sh
if [ "$1" = -i ]; then read -r command; set -- $command
  printf %s "$8" | perl -ne 'print pack(q(H*), $_)' > "$HOME/$4.$6"; exit; fi
[ -e "$HOME/$3.$5" ] || exit 44
[ "$6" = -w ] && cat "$HOME/$3.$5" && echo; exit 0
`;

/** As `qlmanage -t -s <size> -o <folder> <file>`, which draws every file as a dot. */
const QLMANAGE = `#!/bin/sh
cp "$HOME/dot.png" "$5/file.png"
`;

const answer = (place: string, name: string, more: object = {}) =>
  JSON.stringify({
    place,
    type: "template",
    name,
    fields: { material: "leather", count: null },
    why: `It is about ${name}.`,
    sure: true,
    ...more,
  });

/** The agent, which knows a capture by its file: `ls` lists only that one. */
const agent = (lamp: string) => `#!/bin/sh
case $(ls) in
  apron*) cat <<'END'
${answer("Crafts", "Apron pattern")}
END
  ;;
  bag*) cat <<'END'
${answer("Crafts", "Bag note")}
END
  ;;
  chart*) cat <<'END'
${answer("Books", "Knitting chart", { sure: false, type: null, fields: {} })}
END
  ;;
  drawing*) cat <<'END'
${answer("Crafts", "Drawing of a clasp")}
END
  ;;
  *) ${lamp}
  ;;
esac
`;

const BAG = [
  "# Bag",
  "",
  "See [[Crafts]] and [the shop](https://example.com/).",
  "",
  "```html",
  "<p>Live widget</p>",
  "```",
  "",
].join("\n");

/** The captures, in the order they are gone over once classified: those filed, and then the rest. */
const CAPTURES: Record<string, string | Buffer> = {
  "apron.txt": "An apron with two pockets",
  "bag.md": BAG,
  "drawing.pdf": "%PDF-1.4\n",
  "chart.png": PNG,
  "lamp.txt": "A lamp",
};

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

export class Site {
  readonly home = mkdtempSync(join(tmpdir(), "grove-classify-e2e-"));
  readonly graph = join(this.home, "Life");

  constructor(readonly port: number) {}

  write(path: string, content: string | Buffer, mode = 0o644) {
    mkdirSync(dirname(join(this.home, path)), { recursive: true });
    writeFileSync(join(this.home, path), content, { mode });
  }

  read(path: string): string {
    return readFileSync(join(this.home, path), "utf8");
  }

  get env() {
    const scripts = { GROVE_SECURITY: join(this.home, "security"), GROVE_QLMANAGE: join(this.home, "qlmanage") };
    return { ...process.env, HOME: this.home, ...scripts };
  }

  grove(args: string[], input = ""): string {
    return execFileSync(groveBinary, args, { cwd: this.home, env: this.env, encoding: "utf8", input }).trim();
  }

  /** Changes the graph, as the person does elsewhere. */
  apply(...edits: object[]) {
    this.grove(["--graph", this.graph, "apply", "--as", "person"], JSON.stringify(edits));
  }

  /** The lamp's answer from now on: a shell command. */
  answerForTheLamp(command: string) {
    this.write("agent", agent(command), 0o755);
  }

  /** A link that signs in and lands on the page at `path`. */
  link(path = "/g/Life"): string {
    return this.grove(["classify", "url", "--path", path]);
  }

  /** The graph, set up and with its captures classified. */
  prepare() {
    this.write("dot.png", PNG);
    this.write("security", SECURITY, 0o755);
    this.write("qlmanage", QLMANAGE, 0o755);
    this.write("Life/graph.toml", 'format = "0.1"\n');
    this.write(
      "Life/Crafts/.tree.toml",
      '[type.template]\ndescription = "A pattern"\n[type.template.fields]\nmaterial = { kind = "text" }\ncount = { kind = "number" }\n',
    );
    this.write("Life/Books/Meyer.txt", "Meyer");
    this.write("Life/Inbox/.keep", "");
    // No such place is there, so the lamp fails without ending the run.
    this.answerForTheLamp(`cat <<'END'\n${answer("Taxes", "Lamp")}\nEND`);
    this.write(
      ".config/typed-graph/config.toml",
      `[classify]\nagent = ["${join(this.home, "agent")}"]\nport = ${this.port}\n[[graphs]]\nroot = "~/Life"\nextensions = ["classify"]\n`,
    );
    this.write("Life/Inbox/apron.txt", "An apron with two pockets");
    this.grove(["--graph", this.graph, "classify", "on"]);
    for (const [name, content] of Object.entries(CAPTURES)) this.write(`Life/Inbox/${name}`, content);
    this.grove(["--graph", this.graph, "classify", "run"]);
  }
}

export const test = base.extend<{ site: Site; cspViolations: string[] }>({
  /** The page's console errors about its Content-Security-Policy, of which there are none. */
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
  // eslint-disable-next-line no-empty-pattern -- Playwright reads the fixtures a function uses from its first parameter.
  site: async ({}, use) => {
    const site = new Site(await freePort());
    site.prepare();
    const child = spawn(groveBinary, ["classify", "serve"], {
      cwd: site.home,
      env: site.env,
      stdio: ["ignore", "pipe", "inherit"],
    });
    const exited = new Promise((done) => child.once("exit", done));
    try {
      await new Promise<void>((ready, failed) => {
        child.stdout.on("data", (line) => String(line).includes("serving") && ready());
        child.once("exit", () => failed(new Error("the server ended")));
      });
      await use(site);
    } finally {
      child.kill("SIGTERM");
      await exited;
      rmSync(site.home, { recursive: true, force: true });
    }
  },
});

export { expect };

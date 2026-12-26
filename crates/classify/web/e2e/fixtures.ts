// What the tests share: for each test a home of its own, with a graph whose captures a script has classified, and
// `grove classify serve` over it on a free port. Nothing here reaches the Keychain, Quick Look or a model: each is a
// script.
import { existsSync } from "node:fs";
import { join } from "node:path";

import { test as base } from "../../../../web/shared/e2e/csp";
import { freePorts, PNG, Site } from "../../../../web/shared/e2e/site";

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

/** The captures. What is suggested for them is gone over in this order. */
const CAPTURES: Record<string, string | Buffer> = {
  "apron.txt": "An apron with two pockets",
  "bag.md": BAG,
  "drawing.pdf": "%PDF-1.4\n",
  "chart.png": PNG,
  "lamp.txt": "A lamp",
};

class Review extends Site<"classify"> {
  readonly graph = join(this.home, "Life");

  /** Changes the graph, as the person does elsewhere. */
  apply(...edits: object[]) {
    this.grove(["--graph", this.graph, "apply", "--as", "person"], JSON.stringify(edits));
  }

  /** The lamp's answer from now on: a shell command. */
  answerForTheLamp(command: string) {
    this.write("agent", agent(command), 0o755);
  }

  /** Suggests something, as another agent does. */
  suggest(draft: object) {
    this.grove(["--graph", this.graph, "suggest", "--by", "Claude"], JSON.stringify(draft));
  }

  /** What `grove serve` does once something was dropped or commented on. */
  run() {
    this.grove(["--graph", this.graph, "classify", "changed"]);
  }

  has(path: string): boolean {
    return existsSync(join(this.home, path));
  }

  /** A link that signs in and lands on the page at `path`. */
  link(path = "/g/Life"): string {
    return this.pageLink("classify", path);
  }

  /** The graph, set up and with its captures classified. */
  protected prepare() {
    this.write("dot.png", PNG);
    this.standIn("qlmanage", QLMANAGE);
    this.write("Life/graph.toml", 'format = "0.1"\n');
    this.write("Life/.tree.toml", '[fields]\ndescription = { kind = "text" }\n');
    this.write(
      "Life/Crafts/.tree.toml",
      '[type.template]\ndescription = "A pattern"\n[type.template.fields]\nmaterial = { kind = "text" }\ncount = { kind = "number" }\nstate = { kind = "choice", choices = ["new", "worn"] }\n',
    );
    this.write("Life/Books/Meyer.txt", "Meyer");
    this.write("Life/Inbox/.keep", "");
    // No such place is there, so the lamp fails without ending the run.
    this.answerForTheLamp(`cat <<'END'\n${answer("Taxes", "Lamp")}\nEND`);
    this.write(
      ".config/typed-graph/config.toml",
      `[classify]\nagent = ["${join(this.home, "agent")}"]\nport = ${this.ports.classify}\n[[graphs]]\nroot = "~/Life"\nextensions = ["classify"]\n`,
    );
    this.write("Life/Inbox/apron.txt", "An apron with two pockets");
    this.grove(["--graph", this.graph, "classify", "on"]);
    for (const [name, content] of Object.entries(CAPTURES)) this.write(`Life/Inbox/${name}`, content);
    this.grove(["--graph", this.graph, "classify", "run"]);
  }
}

export const test = base.extend<{ site: Review }>({
  // eslint-disable-next-line no-empty-pattern -- Playwright reads the fixtures a function uses from its first parameter.
  site: async ({}, use) => new Review(await freePorts("classify")).serve(use),
});

export { expect } from "@playwright/test";

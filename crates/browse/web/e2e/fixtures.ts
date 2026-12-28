// What the tests share: for each worker a home of its own, with two graphs made by `grove init` and a configuration
// naming them, and `grove browse serve` on a free port, which every page of the worker's tests is opened from. The
// tests of one worker share it, so one that changes a file has a record of its own.
import { test as base } from "../../../../web/shared/e2e/csp";
import { freePorts, PNG, Site } from "../../../../web/shared/e2e/site";

/** A PDF of one page, which says "Hello". */
const PDF = [
  "%PDF-1.4",
  "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj",
  "2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj",
  "3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 200]/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>>>endobj",
  "4 0 obj<</Length 36>>stream\nBT /F 24 Tf 100 100 Td (Hello) Tj ET\nendstream endobj",
  "5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>endobj",
  "trailer<</Root 1 0 R>>",
  "%%EOF",
  "",
].join("\n");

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
  "Notes/Shelf/.tree.toml": [
    "[type.book]",
    "",
    "[type.book.fields]",
    'author = { kind = "text" }',
    'catalogue_key = { kind = "text", internal = true }',
    "",
  ].join("\n"),
  "Notes/Shelf/Dune.md": '+++\ntype = "book"\nauthor = "Herbert"\ncatalogue_key = "k-17"\n+++\nA book.\n',
  "Notes/Purchases/Sofa from Ikea.md": "A grey one.\n",
  "Notes/Purchases/C# and 100%.md": "Odd characters.\n",
  "Other/Hello.md": "Hello from the other graph.\n",
  "Other/Live.md": "As it was.\n",
  // Each edited by one test.
  "Other/Shelf/.tree.toml": [
    "[type.film]",
    "",
    "[type.film.fields]",
    'director = { kind = "text" }',
    'seen = { kind = "choice", choices = ["no", "yes"] }',
    'watched = { kind = "datetime" }',
    'catalogue_key = { kind = "text", internal = true }',
    "",
    "[type.book]",
    "",
    "[type.book.fields]",
    'isbn = { kind = "text" }',
    'tags = { kind = "text", many = true }',
    "",
  ].join("\n"),
  "Other/Shelf/Dune.md": '+++\ntype = "book"\nisbn = 9780441013593\n+++\nA book.\n',
  "Other/Shelf/Mirror.md": '+++\ntype = "film"\ndirector = "Tarkovsky"\nseen = "no"\n+++\nOne more.\n',
  "Other/Shelf/Solaris.md":
    '+++\ntype = "film"\ndirector = "Tarkovsky"\nseen = "no"\ncatalogue_key = "k-72"\n+++\nA film.\n',
  "Other/Shelf/Stalker.md": '+++\ntype = "film"\ndirector = "Tarkovsky"\nseen = "no"\n+++\nAnother.\n',
  "Other/Draft.md": '+++\nstatus = "draft"\n+++\n# Draft\n\nFirst.\n',
  "Other/settings.toml": "answer = 42\r\nquestion = 1\r\n",
  "Other/Both.md": "Theirs and mine.\n",
  "Other/Kept.md": "Kept.\n",
  // What an agent wrote, in a graph of its own, as the number of such records shows on every page.
  "Agent/Shelf/Emma.md": [
    "+++",
    "rating = 4",
    "aliases = []",
    'sources = [{ kind = "web", at = "https://example.com/emma", what = "The novel" }]',
    'origin = { by = "agent", unconfirmed = ["aliases", "content", "rating", "sources"] }',
    "+++",
    "A novel.",
    "",
  ].join("\n"),
  "Agent/Sanditon.md": "Unfinished.\n",
  "Agent/cover.png": PNG,
  "Agent/Persuasion.md": '+++\nrating = 5\norigin = { by = "agent", unconfirmed = ["rating"] }\n+++\nAnother.\n',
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
  "Notes/Projects/report.pdf": PDF,
  "Notes/Tables/costs.csv": 'Item;Price;Note\nSofa;1.200,50;"grey; from a shop"\nLamp;35,00;\n',
  "Notes/Tables/parts.tsv": "Part\tCount\nBolt, M4\t12\n",
  "Notes/Tables/long.csv": "n,square\n" + Array.from({ length: 1200 }, (_, n) => `${n},${n * n}\n`).join(""),
  "Notes/Tables/broken.csv": 'a,b\n"never closed,1\n',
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

class Reader extends Site<"browse"> {
  protected prepare() {
    for (const [path, contents] of Object.entries(FILES)) this.write(path, contents);
    const graphs = ["Notes", "Other", "Agent", "Work/Plans", "Home/Plans"];
    for (const graph of graphs) this.grove(["init", graph]);
    const rating = { set: { path: "" }, field: "declares.fields.rating", value: { kind: "number", default: 3 } };
    this.grove(["apply", "--graph", "Agent", "--as", "agent"], JSON.stringify([rating]));
    this.write(
      ".config/typed-graph/config.toml",
      graphs.map((graph) => `[[graphs]]\nroot = "~/${graph}"\n`).join("") + `[browse]\nport = ${this.ports.browse}\n`,
    );
  }

  /** A link that signs in and lands on the page at `path`. */
  link(path: string): string {
    return this.pageLink("browse", path);
  }
}

export const test = base.extend<object, { server: Reader }>({
  server: [
    // eslint-disable-next-line no-empty-pattern -- Playwright reads the fixtures a function uses from its first parameter.
    async ({}, use) => new Reader(await freePorts("browse")).serve(use),
    { scope: "worker", timeout: 60_000 },
  ],
  baseURL: async ({ server }, use) => {
    await use(server.baseURL("browse"));
  },
});

export { expect } from "@playwright/test";

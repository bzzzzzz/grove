// What is asked of the real `grove`, the one Bazel built, or `cargo build`, on a graph in a temporary folder.

import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, dirname, join, resolve } from "node:path";
import { after, test } from "node:test";
import { findFile } from "../src/place.ts";
import { describeField, listTypes } from "../src/types.ts";
import { readValue } from "../src/value.ts";

const programs = resolve(process.env.GROVE_TEST_PROGRAMS ?? join(import.meta.dirname, "../../target/debug"));
process.env.PATH = [programs, process.env.PATH].join(delimiter);
// Read after the PATH is set, as it is when the app starts.
const { describe, findRoot, get, query } = await import("../src/tg.ts");

const root = mkdtempSync(join(tmpdir(), "typed-graph-"));
after(() => {
  rmSync(root, { recursive: true });
});

const files = {
  "graph.toml": 'format = "0.1"\n',
  ".tree.toml": `
[type.template.fields]
material = { kind = "text" }
project = { kind = "link", inverse = "templates" }
[type.page]
under = ["book"]
[type.book]
children = { blob = "page" }
`,
  "Crafts/Bag/Bag.md": "# Bag\n",
  "Crafts/Bag/handle.pdf": "x",
  "Crafts/Bag/handle.pdf.toml": `
type = "template"
material = "leather"
project = "Crafts/Bag"
colour = "brown"
origin = { unconfirmed = ["material"] }
`,
  "Crafts/clip.stl": "a",
  "Crafts/clip.3mf": "b",
  ".hidden/note.md": "x",
};
for (const [path, content] of Object.entries(files)) {
  mkdirSync(dirname(join(root, path)), { recursive: true });
  writeFileSync(join(root, path), content);
}

test("a graph is found from a folder in it", () => {
  assert.equal(findRoot(join(root, "Crafts/Bag")), root);
  assert.equal(findRoot(root), root);
  assert.equal(findRoot(dirname(root)), undefined);
});

test("a record is found by its file's path, with what an agent wrote", async () => {
  const handle = await get(root, "Crafts/Bag/handle.pdf");

  assert.equal(handle.resolved.name, "template");
  assert.deepEqual(handle.origin?.unconfirmed, ["material"]);
  assert.deepEqual(readValue(handle.fields.colour), { kind: "text", text: "brown" });
  assert.deepEqual(readValue(handle.fields.project), {
    kind: "link",
    ref: "Crafts/Bag",
    label: "Bag",
    note: undefined,
  });
});

test("a folder is found by its own file's path, with the links to it", async () => {
  const bag = await get(root, "Crafts/Bag/Bag.md");

  assert.equal(bag.path, "Crafts/Bag");
  assert.deepEqual(
    bag.inverses.templates?.map((link) => link.from.path),
    ["Crafts/Bag/handle"],
  );
});

test("a record's file is found, of two with one name as well", async () => {
  const list = (folder: string) =>
    Object.keys(files)
      .filter((path) => (dirname(path) === "." ? "" : dirname(path)) === folder)
      .map((path) => path.split("/").at(-1) ?? "");
  const find = async (ref: string) => findFile(await get(root, ref), list);

  assert.equal(await find("Crafts/Bag/handle"), "Crafts/Bag/handle.pdf");
  assert.equal(await find("Crafts/Bag"), "Crafts/Bag/Bag.md");
  assert.equal(await find("Crafts/clip.stl"), "Crafts/clip.stl");
  assert.equal(await find("Crafts"), undefined);
});

test("a query finds records, over several lines too", async () => {
  const found = await query(root, "where type = template\norder by title\n");

  assert.deepEqual(
    found.map((record) => record.title),
    ["handle"],
  );
});

test("a refusal says why, with its code", async () => {
  await assert.rejects(get(root, ".hidden/note.md"), { code: "not_found" });
  await assert.rejects(query(root, "where type ="), { code: "invalid_query", message: /expected a value/ });
  await assert.rejects(get(join(root, "Crafts"), "x"), { code: undefined, message: /no graph\.toml/ });
});

test("an edit of the text alone doesn't change the answer", async () => {
  const before = await get(root, "Crafts/Bag");

  writeFileSync(join(root, "Crafts/Bag/Bag.md"), "# Bag\n\nMore of it.\n");

  assert.deepEqual(await get(root, "Crafts/Bag"), before);
});

test("the types to use in a folder are those that may sit there", async () => {
  const types = listTypes(await describe(root, "Crafts"), "container");

  assert.deepEqual(
    types.map(([name]) => name),
    ["template", "book"],
  );
  assert.equal(types[0]?.[1].fields?.material?.kind, "text");
});

test("a field is described by what it holds", () => {
  assert.equal(describeField({ kind: "text", many: true }), "text, several");
  assert.equal(describeField({ kind: "choice", choices: ["a", "b"] }), "one of a, b");
  assert.equal(describeField({ kind: "link", to: ["project"] }), "link to project");
});

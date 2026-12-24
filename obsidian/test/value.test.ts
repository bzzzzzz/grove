import assert from "node:assert/strict";
import { test } from "node:test";
import type { RecordView } from "../src/tg.ts";
import { listColumns, readValue } from "../src/value.ts";

test("kept values are read as the values they keep, at any depth", () => {
  const kept = {
    kept: "many",
    value: [
      { kept: "text", value: "a" },
      { kept: "number", value: 1.5 },
    ],
  };

  assert.deepEqual(readValue(kept), {
    kind: "list",
    items: [
      { kind: "text", text: "a" },
      { kind: "text", text: "1.5" },
    ],
  });
});

test("only a web address becomes one to open", () => {
  assert.equal(readValue("https://example.com/a").kind, "url");
  assert.equal(readValue("javascript:alert(1)").kind, "text");
  assert.equal(readValue("see https://example.com").kind, "text");
});

test("a link is read by path or id, and one into another graph leads nowhere here", () => {
  const read = (to: unknown) => readValue({ to, note: "why" });

  assert.deepEqual(read({ path: "A/B" }), { kind: "link", ref: "A/B", label: "B", note: "why" });
  assert.deepEqual(read({ id: "x" }), { kind: "link", ref: "id:x", label: "x", note: "why" });
  assert.equal((read({ graph: "work", ref: { path: "A" } }) as { ref?: string }).ref, undefined);
});

test("a table has a column for each field but groups", () => {
  const record = (fields: Record<string, unknown>) => ({ fields }) as RecordView;

  assert.deepEqual(
    listColumns([record({ size: 1, classify: { state: "filed" } }), record({ material: "x", size: 2 })]),
    ["size", "material"],
  );
});

test("a source is read as one, not as a group", () => {
  const source = { at: "https://example.com/x", kind: "repo", what: "The code" };

  assert.deepEqual(readValue(source), {
    kind: "source",
    at: { kind: "url", url: "https://example.com/x" },
    what: "The code",
  });
  assert.equal(readValue({ at: "home", kind: "x", size: 2 }).kind, "group");

  const keep = (value: unknown, kept = "text") => ({ kept, value });
  const undeclared = keep({ at: keep(source.at), kind: keep("repo"), what: keep("The code") }, "group");
  assert.deepEqual(readValue(undeclared), readValue(source));
});

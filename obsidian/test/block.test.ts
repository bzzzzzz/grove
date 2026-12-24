import assert from "node:assert/strict";
import { test } from "node:test";
import { findBlock } from "../src/block.ts";

test("the block is what is between the two lines, with where it ends", () => {
  assert.deepEqual(findBlock('+++\ntype = "a"\n\n# b\n+++\nText\n+++\n'), {
    text: 'type = "a"\n\n# b\n',
    lastLine: 4,
    end: 23,
  });
  assert.deepEqual(findBlock("+++\n+++"), { text: "", lastLine: 1, end: 7 });
  assert.equal(findBlock("+++\r\na = 1\r\n+++\r\nText")?.lastLine, 2);
});

test("a note has no block when a line is something else, or the block isn't closed or first", () => {
  for (const note of ["", "Text", "+++\na = 1\n", "++++\na = 1\n+++\n", "+++\na = 1\n++++\n", "\n+++\na = 1\n+++\n"]) {
    assert.equal(findBlock(note), undefined, JSON.stringify(note));
  }
});

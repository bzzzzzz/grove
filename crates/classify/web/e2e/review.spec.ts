import { rmSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures";

const record = (page: Page, name: string) => page.getByRole("article", { name });
const listed = (page: Page) => page.getByRole("complementary", { name: "To go over" }).getByRole("listitem");

/** Waits until a step can be taken on the record, and presses the key. */
async function press(page: Page, name: string, key: string) {
  await expect(record(page, name)).toBeVisible();
  await expect(page.getByRole("button", { name: "Skip" })).toBeEnabled();
  await page.keyboard.press(key);
}

/** Opens the correction of "Apron pattern", and returns its field with the text it starts from. */
async function correctApron(page: Page) {
  await press(page, "Apron pattern", "c");
  const text = page.getByRole("textbox", { name: "Correction" });
  await expect(text).toBeFocused();
  return { text, draft: await text.inputValue() };
}

test("a link signs in, once, and the graphs are listed with what waits", async ({ page, site }) => {
  const link = site.link("/");
  await page.goto(link);
  await page.getByRole("link", { name: /Life/ }).click();
  await expect(page).toHaveURL(/\/g\/Life$/);
  await expect(listed(page)).toHaveCount(5);

  await page.context().clearCookies();
  // The session has ended while the page was open: it loads again, and the server says how to get in.
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(page.getByText("You are signed out")).toBeVisible();
  await page.goto(link);
  await expect(page.getByRole("article")).toHaveCount(0);
  await expect(page.getByText("grove classify open")).toBeVisible();
});

test("a graph is gone over by keys, and what was skipped stays in the list", async ({ page, site }) => {
  await page.goto(site.link());
  const apron = record(page, "Apron pattern");
  await expect(apron).toContainText("Filed in Crafts");
  await expect(apron).toContainText("came as apron");
  await expect(apron).toContainText("template");
  await expect(apron).toContainText("leather");
  await expect(apron).toContainText("It is about Apron pattern.");
  await expect(apron).toContainText("An apron with two pockets");

  // There and back, with nothing done.
  await press(page, "Apron pattern", "j");
  await press(page, "Bag note", "ArrowUp");

  await press(page, "Apron pattern", "a");
  await press(page, "Bag note", "b");
  await press(page, "Drawing of a clasp", "s");
  // Not sure where it goes, so it stays in the inbox; skipped with the arrow.
  await press(page, "Knitting chart", "ArrowRight");
  await press(page, "Lamp", "s");

  await expect(page.getByText("Nothing more to go over in Life.")).toBeVisible();
  await expect(listed(page).filter({ hasText: "Apron pattern" })).toHaveCount(0);
  await expect(listed(page).filter({ hasText: "Drawing of a clasp" })).toHaveCount(1);
  // The one sent back is in the inbox, and doesn't come up again by itself.
  expect(site.read("Life/Inbox/bag.md")).toContain("# Bag");
  await listed(page).filter({ hasText: "Bag note" }).click();
  await expect(record(page, "Bag note")).toContainText("In the inbox; might go in Crafts");
});

test("a picture, a thumbnail and a text are shown as what they are", async ({ page, site }) => {
  await page.goto(site.link("/g/Life/Crafts/Bag%20note"));
  const bag = record(page, "Bag note");
  await expect(bag.getByRole("heading", { name: "Bag", exact: true })).toBeVisible();
  await expect(bag.getByRole("link", { name: "the shop" })).toHaveAttribute("target", "_blank");
  await expect(bag.getByTitle("A link to another record")).toHaveText("Crafts");
  await expect(bag.locator("iframe").contentFrame().getByText("Live widget")).toBeVisible();

  await press(page, "Bag note", "j");
  const drawing = record(page, "Drawing of a clasp").getByRole("img", { name: "Drawing of a clasp.pdf" });
  await expect(drawing).toHaveJSProperty("naturalWidth", 1);
  await press(page, "Drawing of a clasp", "j");
  const chart = record(page, "Knitting chart").getByRole("img", { name: "chart.png" });
  await expect(chart).toHaveJSProperty("naturalWidth", 1);
});

test("a file that nothing draws shows its name and size", async ({ page, site }) => {
  site.standIn("qlmanage", "#!/bin/sh\nexit 0\n");
  await page.goto(site.link("/g/Life/Crafts/Drawing%20of%20a%20clasp"));
  await expect(record(page, "Drawing of a clasp")).toContainText("Drawing of a clasp.pdf 9 B");
});

test("a correction that is refused keeps its text, and one that is right settles the record", async ({
  page,
  site,
}) => {
  await page.goto(site.link());
  const { text, draft } = await correctApron(page);

  await text.press("Escape");
  await expect(text).toHaveCount(0);
  await press(page, "Apron pattern", "c");
  await text.press("ControlOrMeta+Enter");
  await expect(page.getByRole("alert")).toHaveText("Nothing was changed.");

  await press(page, "Apron pattern", "c");
  const wrong = draft.replace('"Crafts"', '"Nowhere"');
  await text.fill(wrong);
  await text.press("ControlOrMeta+Enter");
  await expect(page.getByRole("alert")).toContainText("Nowhere");
  await expect(text).toHaveValue(wrong);

  await text.fill(draft.replace('"Crafts"', '"Books"'));
  await text.press("ControlOrMeta+Enter");
  await expect(record(page, "Bag note")).toBeVisible();
  await expect(listed(page)).toHaveCount(4);
  expect(site.read("Life/Books/Apron pattern.txt")).toBe("An apron with two pockets");
});

for (const [what, slip] of [
  ["right", '"Apron"'],
  ["with a slip in it", '"Apron'],
] as const) {
  test(`a correction ${what} never writes over a change made elsewhere`, async ({ page, site }) => {
    await page.goto(site.link());
    const { text, draft } = await correctApron(page);
    site.apply({ set: { path: "Crafts/Apron pattern" }, field: "material", value: "felt" });

    await text.fill(draft.replace('"Apron pattern"', slip));
    await text.press("ControlOrMeta+Enter");
    await expect(page.getByRole("alert")).toContainText("has changed since this text was made");

    const right = draft.replace('"Apron pattern"', '"Apron"');
    await text.fill(right);
    const answer = page.waitForResponse((response) => response.request().method() === "POST");
    await text.press("ControlOrMeta+Enter");
    expect((await answer).status()).toBe(409);
    await expect(page.getByRole("button", { name: "Save" })).toBeEnabled();
    await expect(page.getByRole("alert")).toContainText("has changed since this text was made");
    await expect(text).toHaveValue(right);

    // From the start again, with what was changed in it.
    await text.press("Escape");
    await press(page, "Apron pattern", "c");
    await expect(text).toHaveValue(/material = "felt"/);
  });
}

test("a record that changed meanwhile is said so and read again", async ({ page, site }) => {
  await page.goto(site.link());
  await expect(record(page, "Apron pattern")).toContainText("leather");
  site.apply({ set: { path: "Crafts/Apron pattern" }, field: "material", value: "felt" });

  await press(page, "Apron pattern", "a");

  await expect(page.getByRole("alert")).toContainText("has changed since");
  await expect(record(page, "Apron pattern")).toContainText("felt");
  await press(page, "Apron pattern", "a");
  await expect(record(page, "Bag note")).toBeVisible();
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("asking again shows that it is being asked, and follows the record to where it went", async ({ page, site }) => {
  await page.goto(site.link("/g/Life/Inbox/lamp"));
  await expect(record(page, "Lamp")).toBeVisible();
  site.answerForTheLamp(`while [ ! -e "$HOME/go" ]; do sleep 0.05; done; cat <<'END'
{"place":"Crafts","type":null,"name":"Desk lamp","fields":{},"why":"It is a lamp.","sure":true}
END`);

  await press(page, "Lamp", "r");
  await expect(page.getByRole("status")).toHaveText("The agent is being asked again…");
  await expect(page.getByRole("button", { name: "Try again" })).toBeDisabled();
  site.write("go", "");

  await expect(record(page, "Desk lamp")).toContainText("Filed in Crafts");
  await expect(page).toHaveURL(/\/g\/Life\/Crafts\/Desk%20lamp/);
});

test("why the agent gave no answer is told on the record", async ({ page, site }) => {
  await page.goto(site.link("/g/Life/Inbox/lamp"));
  await expect(record(page, "Lamp")).toBeVisible();
  site.answerForTheLamp("echo 'Not logged in' >&2; exit 1");
  await press(page, "Lamp", "r");
  await expect(page.getByRole("alert")).toContainText("Not logged in");
  await expect(page.getByRole("button", { name: "Try again" })).toBeEnabled();
});

test("the page opens at a record, and one that is no longer there offers the rest", async ({ page, site }) => {
  await page.goto(site.link("/g/Life/Inbox/chart"));
  await expect(record(page, "Knitting chart")).toBeVisible();

  await page.goto(site.link("/g/Life/Crafts/Gone"));
  await expect(page.getByText("Crafts/Gone is no longer there to go over.")).toBeVisible();
  await page.getByRole("link", { name: "Go over the rest (5)" }).click();
  await expect(record(page, "Apron pattern")).toBeVisible();
});

test("the list is read again when the window comes to the front, down to nothing", async ({ page, site }) => {
  await page.goto(site.link());
  await expect(listed(page)).toHaveCount(5);
  const items = JSON.parse(site.grove(["--graph", site.graph, "classify", "list"])) as { path: string }[];
  for (const { path } of items) rmSync(join(site.graph, path));
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(page.getByText("Nothing to go over in Life.")).toBeVisible();
});

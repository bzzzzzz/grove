import { rmSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures";

const about = (page: Page, path: string) => page.getByRole("article", { name: path });
const listed = (page: Page) => page.getByRole("complementary", { name: "To go over" }).getByRole("listitem");
const step = (page: Page, name: string) =>
  page.getByRole("group", { name: "Steps" }).getByRole("button", { name, exact: false });

/** Waits until a step can be taken on what is about `path`, and presses the key. */
async function press(page: Page, path: string, key: string) {
  await expect(about(page, path)).toBeVisible();
  await expect(step(page, "Skip")).toBeEnabled();
  await page.keyboard.press(key);
}

/** Drops files on the page, as from the Finder. */
async function drop(page: Page, files: { name: string; text: string }[]) {
  const data = await page.evaluateHandle((given) => {
    const transfer = new DataTransfer();
    for (const { name, text } of given) transfer.items.add(new File([text], name));
    return transfer;
  }, files);
  await page.dispatchEvent("main", "dragover", { dataTransfer: data });
  await page.dispatchEvent("main", "drop", { dataTransfer: data });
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
  const apron = about(page, "Inbox/apron.txt");
  await expect(apron.getByLabel("Goes in")).toHaveValue("Crafts");
  await expect(apron.getByLabel("Name")).toHaveValue("Apron pattern");
  await expect(apron.getByLabel("Type")).toHaveValue("template");
  await expect(apron.getByLabel("material", { exact: true })).toHaveValue("leather");
  await expect(apron).toContainText("It is about Apron pattern.");
  await expect(apron).toContainText("An apron with two pockets");
  expect(site.has("Life/Inbox/apron.txt")).toBe(true);

  // There and back, with nothing done.
  await press(page, "Inbox/apron.txt", "j");
  await press(page, "Inbox/bag.md", "ArrowUp");

  await press(page, "Inbox/apron.txt", "a");
  await press(page, "Inbox/bag.md", "s");
  await expect(about(page, "Inbox/chart.png")).toContainText("Not sure");
  await press(page, "Inbox/chart.png", "ArrowRight");
  await press(page, "Inbox/drawing.pdf", "a");
  // There was no answer for it, so there is nothing to accept.
  await expect(about(page, "Inbox/lamp.txt")).toContainText("No answer to go by");
  await expect(step(page, "Accept")).toHaveCount(0);
  await press(page, "Inbox/lamp.txt", "s");

  await expect(page.getByText("Nothing more to go over in Life.")).toBeVisible();
  await expect(listed(page)).toHaveCount(3);
  expect(site.read("Life/Crafts/Apron pattern.txt")).toBe("An apron with two pockets");
  expect(site.has("Life/Crafts/Drawing of a clasp.pdf")).toBe(true);
});

test("a picture, a thumbnail and a text are shown as what they are", async ({ page, site }) => {
  await page.goto(site.link("/g/Life/Inbox/bag.md"));
  const bag = about(page, "Inbox/bag.md");
  await expect(bag.getByRole("heading", { name: "Bag", exact: true })).toBeVisible();
  await expect(bag.getByRole("link", { name: "the shop" })).toHaveAttribute("target", "_blank");
  await expect(bag.getByTitle("A link to another record")).toHaveText("Crafts");
  await expect(bag.locator("iframe").contentFrame().getByText("Live widget")).toBeVisible();

  await press(page, "Inbox/bag.md", "j");
  const chart = about(page, "Inbox/chart.png").getByRole("img", { name: "chart.png" });
  await expect(chart).toHaveJSProperty("naturalWidth", 1);
  await press(page, "Inbox/chart.png", "j");
  const drawing = about(page, "Inbox/drawing.pdf").getByRole("img", { name: "drawing.pdf" });
  await expect(drawing).toHaveJSProperty("naturalWidth", 1);
});

test("a file that nothing draws shows its name and size", async ({ page, site }) => {
  site.standIn("qlmanage", "#!/bin/sh\nexit 0\n");
  await page.goto(site.link("/g/Life/Inbox/drawing"));
  await expect(about(page, "Inbox/drawing.pdf")).toContainText("drawing.pdf 9 B");
});

test("everything of a filing is edited in place, and saved by accepting it", async ({ page, site }) => {
  await page.goto(site.link());
  const apron = about(page, "Inbox/apron.txt");
  await apron.getByLabel("Goes in").fill("Crafts/Aprons");
  await expect(apron).toContainText("Adds the folder Crafts/Aprons");
  await apron.getByLabel("What Crafts/Aprons is for").fill("To wear");
  await apron.getByLabel("Name").fill("Apron");
  await apron.getByLabel("Description").fill("With two pockets");
  await apron.getByLabel("material", { exact: true }).fill("canvas");
  await apron.getByLabel("Add a field").selectOption("count");
  await apron.getByLabel("count", { exact: true }).fill("2");
  await apron.getByLabel("Add a field").selectOption("state");
  await apron.getByLabel("state", { exact: true }).selectOption("new");
  await apron.getByRole("button", { name: "Add a link" }).click();
  await apron.getByLabel("Linked from 1").fill("Books/Meyer.txt");
  await apron.getByLabel("Why 1").fill("shown in it");

  // Looking at another one loses nothing.
  await listed(page).filter({ hasText: "Bag note" }).click();
  await expect(about(page, "Inbox/bag.md")).toBeVisible();
  await listed(page).first().click();
  await expect(apron.getByLabel("Name")).toHaveValue("Apron");
  await step(page, "Accept").click();

  await expect(about(page, "Inbox/bag.md")).toBeVisible();
  await expect(listed(page)).toHaveCount(4);
  const filed = JSON.parse(site.grove(["--graph", site.graph, "get", "Crafts/Aprons/Apron"])) as object;
  expect(filed).toMatchObject({
    type: "template",
    fields: { description: "With two pockets", material: "canvas", count: 2, state: "new" },
  });
  const folder = JSON.parse(site.grove(["--graph", site.graph, "get", "Crafts/Aprons"])) as object;
  expect(folder).toMatchObject({ fields: { description: "To wear" } });
  const book = JSON.parse(site.grove(["--graph", site.graph, "get", "Books/Meyer"])) as object;
  expect(book).toMatchObject({ related: [{ note: "shown in it" }] });
});

test("a place can be written once the places are read", async ({ page, site }) => {
  let read = () => {};
  const isRead = new Promise<void>((resolve) => (read = resolve));
  await page.route("**/choices", async (route) => {
    await isRead;
    await route.continue();
  });
  await page.goto(site.link("/g/Life/Inbox/apron"));
  const place = about(page, "Inbox/apron.txt").getByLabel("Goes in");
  await expect(place).toBeDisabled();
  read();
  await place.fill("Crafts/Aprons");
  await expect(about(page, "Inbox/apron.txt")).toContainText("Adds the folder Crafts/Aprons");
});

test("a change that is refused keeps what was written, and one can be saved for later or undone", async ({
  page,
  site,
}) => {
  await page.goto(site.link());
  const apron = about(page, "Inbox/apron.txt");
  await apron.getByRole("button", { name: "Add a link" }).click();
  await apron.getByLabel("Linked from 1").fill("Nowhere");
  await step(page, "Accept").click();
  await expect(page.getByRole("alert")).toContainText("Nowhere");
  await expect(apron.getByLabel("Linked from 1")).toHaveValue("Nowhere");

  await apron.getByRole("button", { name: "Undo my changes" }).click();
  await expect(apron.getByLabel("Linked from 1")).toHaveCount(0);
  await apron.getByLabel("Name").fill("Apron");
  await apron.getByRole("button", { name: "Save for later" }).click();
  await expect(apron.getByRole("button", { name: "Save for later" })).toHaveCount(0);
  await page.reload();
  await expect(apron.getByLabel("Name")).toHaveValue("Apron");
  expect(site.has("Life/Inbox/apron.txt")).toBe(true);
});

test("one that failed is filed by the person", async ({ page, site }) => {
  await page.goto(site.link("/g/Life/Inbox/lamp.txt"));
  const lamp = about(page, "Inbox/lamp.txt");
  await lamp.getByLabel("Goes in").fill("Books");
  await step(page, "Accept").click();
  await expect(listed(page)).toHaveCount(4);
  expect(site.read("Life/Books/lamp.txt")).toBe("A lamp");
});

test("rejecting asks first, and deletes the capture", async ({ page, site }) => {
  await page.goto(site.link());
  await press(page, "Inbox/apron.txt", "r");
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toContainText("Delete Inbox/apron.txt and its suggestion? This can't be undone.");
  // The one that changes nothing has the focus.
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);
  expect(site.has("Life/Inbox/apron.txt")).toBe(true);

  await press(page, "Inbox/apron.txt", "r");
  await dialog.getByRole("button", { name: "Delete" }).click();
  await expect(about(page, "Inbox/bag.md")).toBeVisible();
  await expect(listed(page)).toHaveCount(4);
  expect(site.has("Life/Inbox/apron.txt")).toBe(false);
});

test("a comment has it asked again, and the answer comes up by itself", async ({ page, site }) => {
  await page.goto(site.link("/g/Life/Inbox/lamp.txt"));
  await press(page, "Inbox/lamp.txt", "t");
  const text = page.getByLabel("Comment for the agent");
  await expect(text).toBeFocused();
  await text.press("Escape");
  await expect(text).toHaveCount(0);
  await press(page, "Inbox/lamp.txt", "t");
  await text.fill("It is for my desk");
  await text.press("ControlOrMeta+Enter");

  // On to the next one, while this one is asked about.
  await expect(about(page, "Inbox/apron.txt")).toBeVisible();
  const lamp = listed(page).filter({ hasText: "lamp" });
  await expect(lamp).toContainText("Being asked again…");
  site.answerForTheLamp(`cat <<'END'
{"place":"Crafts","type":null,"name":"Desk lamp","fields":{},"why":"It is a lamp.","sure":true}
END`);
  site.run();

  await listed(page).filter({ hasText: "Desk lamp" }).click();
  await expect(about(page, "Inbox/lamp.txt").getByLabel("Goes in")).toHaveValue("Crafts");
  await expect(about(page, "Inbox/lamp.txt").getByLabel("Your comments")).toHaveText("It is for my desk");
});

test("what changed meanwhile is said so, and nothing is written over it", async ({ page, site }) => {
  await page.goto(site.link());
  const apron = about(page, "Inbox/apron.txt");
  await expect(apron.getByLabel("Name")).toHaveValue("Apron pattern");
  site.write("Life/Inbox/apron.txt", "An apron without pockets");
  await press(page, "Inbox/apron.txt", "a");
  await expect(page.getByRole("alert")).toContainText("look at it again");
  await expect(apron).toContainText("Inbox/apron.txt has changed since this was suggested.");
  await expect(apron).toContainText("An apron without pockets");

  await apron.getByLabel("Name").fill("Apron");
  site.write("Life/Inbox/apron.txt", "An apron");
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(apron).toContainText("has changed since you started to edit it");
  await expect(step(page, "Accept")).toHaveCount(0);
  await apron.getByRole("button", { name: "Undo my changes" }).click();
  await step(page, "Accept").click();
  await expect(about(page, "Inbox/bag.md")).toBeVisible();
  expect(site.read("Life/Crafts/Apron pattern.txt")).toBe("An apron");
});

test("another agent's suggestion shows each change, to edit or to leave out", async ({ page, site }) => {
  site.write("Life/Books/Meyer.txt", "One\nTwo\nThree\n");
  site.suggest({
    title: "Meyer in full",
    why: "The title page says so.",
    edits: [
      { patch: { path: "Books/Meyer" }, diff: "@@ -2 +2 @@\n-Two\n+2\n" },
      { set: { path: "Books/Meyer" }, field: "description", value: "On fencing" },
      { create: { under: { path: "Books" }, name: "Fencing" } },
    ],
  });
  await page.goto(site.link());
  await listed(page).filter({ hasText: "Meyer in full" }).click();
  const meyer = about(page, "Meyer in full");
  await expect(meyer).toContainText("Suggested by Claude");
  await expect(step(page, "Tell it")).toHaveCount(0);
  const changes = meyer.getByLabel("Changes").getByRole("listitem");
  await expect(changes).toHaveCount(3);
  await expect(changes.first()).toContainText("− Two");
  await expect(changes.first()).toContainText("+ 2");
  await expect(changes.nth(2)).toContainText("Adds the folder Books/Fencing");

  await changes.nth(1).getByRole("button", { name: "Edit" }).click();
  await meyer.getByLabel("New text").fill("On the longsword");
  await meyer.getByRole("button", { name: "Save" }).click();
  await expect(changes.nth(1)).toContainText("On the longsword");
  await changes.nth(2).getByRole("button", { name: "Leave out" }).click();
  await expect(changes).toHaveCount(2);
  await step(page, "Accept").click();

  await expect(listed(page)).toHaveCount(5);
  expect(site.read("Life/Books/Meyer.txt")).toBe("One\n2\nThree\n");
  expect(site.has("Life/Books/Fencing")).toBe(false);
});

test("files dropped with a comment land in the inbox, and are suggested for", async ({ page, site }) => {
  await page.goto(site.link());
  const box = page.getByRole("form", { name: "Add to Life" });
  await expect(box).toContainText("goes to agent");
  await expect(box.getByRole("button", { name: "Add", exact: true })).toBeDisabled();
  await drop(page, [
    { name: "straps & belts.txt", text: "straps" },
    { name: "not this.txt", text: "x" },
    { name: "lamp two.txt", text: "lamp" },
  ]);
  await box.getByRole("button", { name: "Leave out not this.txt" }).click();
  await box.getByLabel("Comment").fill("für die Tasche\nor the bag");
  await box.getByRole("button", { name: "Add", exact: true }).click();

  await expect(box.getByRole("status")).toContainText("2 files are in the inbox.");
  expect(site.read("Life/Inbox/straps & belts.txt")).toBe("straps");
  expect(site.has("Life/Inbox/not this.txt")).toBe(false);
  const added = JSON.parse(site.grove(["--graph", site.graph, "get", "Inbox/lamp two"])) as object;
  expect(added).toMatchObject({ fields: { description: "für die Tasche\nor the bag" } });
  await expect(page.getByText("2 in the inbox, not looked at yet")).toBeVisible();

  await box.getByLabel("Note").fill("Buy thread");
  await box.getByLabel("Note").press("ControlOrMeta+Enter");
  await expect(box.getByRole("status")).toContainText("The note is in the inbox.");
  expect(site.read("Life/Inbox/Buy thread.md")).toContain("Buy thread");
  site.run();
  await expect(listed(page)).toHaveCount(8);
});

test("the page opens at a record, and one that is no longer there offers the rest", async ({ page, site }) => {
  await page.goto(site.link("/g/Life/Inbox/chart"));
  await expect(about(page, "Inbox/chart.png")).toBeVisible();

  await page.goto(site.link("/g/Life/Inbox/gone.txt"));
  await expect(page.getByText("There is nothing to go over about Inbox/gone.txt any more.")).toBeVisible();
  await page.getByRole("link", { name: "Go over the rest (5)" }).click();
  await expect(about(page, "Inbox/apron.txt")).toBeVisible();
});

test("the list is read again when the window comes to the front, down to nothing", async ({ page, site }) => {
  await page.goto(site.link());
  await expect(listed(page)).toHaveCount(5);
  rmSync(join(site.graph, "Inbox/Suggestions"), { recursive: true });
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(page.getByText("Nothing to go over in Life.")).toBeVisible();
});

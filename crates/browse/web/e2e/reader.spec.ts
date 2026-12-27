// The reader's golden paths: the tree, a record, links between records, an image, the graph switcher and the guard.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { expect, test } from "./fixtures";

/** The tree on screen: the sidebar on a wide screen, the drawer on a phone, which this opens. */
async function tree(page: import("@playwright/test").Page) {
  const menu = page.getByRole("button", { name: "Open the tree" });
  const drawer = page.getByRole("dialog", { name: "Graph and tree" });
  if ((await menu.isVisible()) && !(await drawer.isVisible())) await menu.click();
  return page.getByRole("navigation", { name: "Records" }).filter({ visible: true });
}

test("the start page opens the first graph, and a record opens from the tree", async ({ page }) => {
  await page.goto("/");
  await expect(page).toHaveURL(/\/g\/Notes\/?$/);
  await expect(page.getByRole("heading", { level: 1, name: "Notes" })).toBeVisible();

  await (await tree(page)).getByRole("button", { name: "Open Projects" }).click();
  await (await tree(page)).getByRole("link", { name: "Alpha" }).click();

  await expect(page).toHaveURL(/\/g\/Notes\/Projects\/Alpha$/);
  await expect(page.getByRole("heading", { level: 1, name: "Alpha" })).toBeVisible();
  await expect((await tree(page)).getByRole("link", { name: "Alpha" })).toHaveAttribute("aria-current", "page");
});

test("a record's address opens it with the records above it open in the tree", async ({ page }) => {
  await page.goto("/g/Notes/Projects/Beta");

  await expect(page.getByRole("heading", { level: 1, name: "Beta" })).toBeVisible();
  await expect(page.getByText("The beta text.")).toBeVisible();
  await expect(page.getByRole("definition").filter({ hasText: "draft" })).toBeVisible();
  await expect((await tree(page)).getByRole("link", { name: "Beta" })).toHaveAttribute("aria-current", "page");
});

test("a field that a program keeps is folded away under More", async ({ page }) => {
  await page.goto("/g/Notes/Shelf/Dune");

  await expect(page.getByRole("definition").filter({ hasText: "Herbert" })).toBeVisible();
  await expect(page.getByText("k-17")).toBeHidden();

  await page.getByText("More", { exact: true }).click();

  await expect(page.getByText("k-17")).toBeVisible();
});

test("a record lists the folders under it with how many records each holds, then the files with their extensions", async ({
  page,
}) => {
  await page.goto("/g/Notes");

  const children = page.getByRole("region", { name: "Children" });
  await expect(children.getByRole("link", { name: "Gamma.md" })).toBeVisible();
  await expect((await tree(page)).getByRole("link", { name: "Gamma.md" })).toBeVisible();
  await page.goto("/g/Notes");
  // Alpha, its picture, Beta, report, settings and Zebra.
  await children.getByRole("link", { name: "Projects 5 records · 6 in all" }).click();
  await expect(page).toHaveURL(/\/g\/Notes\/Projects$/);
  // Alpha has a text of its own, and a picture under it.
  await expect(children.getByRole("link")).toHaveText([
    "Alpha1 record",
    "Beta.md",
    "report.pdf",
    "settings.toml",
    "Zebra.md",
  ]);
  // The tree lists them in the same order: Projects and the other folders, then the files.
  const top = (await tree(page)).getByRole("link");
  await expect(top.nth(1)).toHaveText("A");
  await expect(top.last()).toHaveText("Scripted.md");
});

test("a relative link in the text opens its record in place", async ({ page }) => {
  await page.goto("/g/Notes/Projects/Alpha");

  await page.getByRole("link", { name: "the beta note" }).click();

  // Written as ../Beta.md, shown at the record's own address.
  await expect(page).toHaveURL(/\/g\/Notes\/Projects\/Beta$/);
  await expect(page.getByRole("heading", { level: 1, name: "Beta" })).toBeVisible();
});

test("a wikilink opens its record by name or by path", async ({ page }) => {
  await page.goto("/g/Notes/Projects/Alpha");

  const text = page.getByRole("article");
  await text.getByRole("link", { name: "Gamma" }).click();
  await expect(page).toHaveURL(/\/g\/Notes\/Gamma$/);
  await expect(page.getByText("Gamma's own text.")).toBeVisible();

  await page.goBack();
  await text.getByRole("link", { name: "beta by path" }).click();
  await expect(page).toHaveURL(/\/g\/Notes\/Projects\/Beta$/);

  await page.goBack();
  // A name no record has is no link.
  await expect(page.getByText("Nobody here")).toBeVisible();
  await expect(page.getByRole("link", { name: "Nobody here" })).toHaveCount(0);
});

test("a link written from the graph's root finds its record, and a wikilink its file by extension", async ({
  page,
}) => {
  await page.goto("/g/Notes/A/Note");

  const text = page.getByRole("article");
  await text.getByRole("link", { name: "health" }).click();
  // Nothing is at A/Areas/Health, so it is read from the root, and shown at the record's own address.
  await expect(page).toHaveURL(/\/g\/Notes\/Areas\/Health$/);
  await expect(page.getByText("Health's own text.")).toBeVisible();

  await page.goBack();
  await text.getByRole("link", { name: "report.pdf" }).click();
  await expect(page).toHaveURL(/\/g\/Notes\/Projects\/report$/);
});

test("an image written from the root, and an embed of an image by name, load", async ({ page }) => {
  await page.goto("/g/Notes/A/Note");

  for (const name of ["from the root", "pic.png"]) {
    const picture = page.getByRole("img", { name });
    await expect(picture).toBeVisible();
    await expect.poll(() => picture.evaluate((image: HTMLImageElement) => image.naturalWidth)).toBe(1);
  }
});

test("a name with a space, a # or a % keeps its address, and a reload finds it again", async ({ page }) => {
  await page.goto("/g/Notes/Projects/Alpha");
  const text = page.getByRole("article");

  await text.getByRole("link", { name: "the sofa" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Sofa from Ikea" })).toBeVisible();
  await page.reload();
  await expect(page.getByText("A grey one.")).toBeVisible();

  await page.goBack();
  await text.getByRole("link", { name: "odd ones" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "C# and 100%" })).toBeVisible();
  await page.reload();
  await expect(page.getByText("Odd characters.")).toBeVisible();
  await expect((await tree(page)).getByRole("link", { name: "C# and 100%" })).toHaveAttribute("aria-current", "page");
});

test("an image of the graph loads, and a remote one doesn't", async ({ page }) => {
  await page.goto("/g/Notes/Projects/Alpha");

  const picture = page.getByRole("img", { name: "a picture" });
  await expect(picture).toBeVisible();
  await expect.poll(() => picture.evaluate((image: HTMLImageElement) => image.naturalWidth)).toBe(1);
  await expect(page.getByRole("img", { name: "a remote picture" })).toHaveCount(0);
  await expect(page.getByRole("link", { name: "a remote picture" })).toHaveAttribute("target", "_blank");
  await expect(page.getByRole("link", { name: "the web" })).toHaveAttribute("target", "_blank");
});

test("text that isn't Markdown shows as code, and an image record as its image", async ({ page }) => {
  await page.goto("/g/Notes/Projects/settings");
  await expect(page.locator("pre code")).toHaveText("answer = 42\n");

  await page.goto("/g/Notes/Projects/Alpha/pic");
  await expect(page.getByRole("img", { name: "pic" })).toBeVisible();
});

test("the switcher opens another graph", async ({ page }) => {
  await page.goto("/g/Notes/Projects/Alpha");

  await (await tree(page)).getByRole("combobox", { name: "Graph" }).selectOption("Other");

  await expect(page).toHaveURL(/\/g\/Other\/?$/);
  await (await tree(page)).getByRole("link", { name: "Hello" }).click();
  await expect(page.getByText("Hello from the other graph.")).toBeVisible();
});

test("a record that isn't there says so", async ({ page }) => {
  await page.goto("/g/Notes/No/Such/Thing");

  await expect(page.getByText("No such record")).toBeVisible();
  await page.getByRole("link", { name: "Go to Notes" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Notes" })).toBeVisible();
});

test("a request from another site is refused", async ({ request }) => {
  const crossSite = await request.get("/api/graphs", { headers: { "Sec-Fetch-Site": "cross-site" } });
  expect(crossSite.status()).toBe(403);
  expect(crossSite.headers()["access-control-allow-origin"]).toBeUndefined();

  const sameOrigin = await request.get("/api/graphs", { headers: { "Sec-Fetch-Site": "same-origin" } });
  expect(sameOrigin.status()).toBe(200);
});

test("of two graphs with one folder name, each opens from the switcher and by its address", async ({ page }) => {
  await page.goto("/g/Notes");
  await tree(page);
  const switcher = page.getByLabel("Graph", { exact: true }).filter({ visible: true });

  await switcher.selectOption("Plans (Home)");
  await (await tree(page)).getByRole("link", { name: "Today" }).click();
  await expect(page.getByText("Planned at home.")).toBeVisible();
  await page.reload();
  await expect(page.getByText("Planned at home.")).toBeVisible();

  await page.goto("/g/Plans%20(Work)/Today");
  await expect(page.getByText("Planned at work.")).toBeVisible();
});

test("a record on screen follows its file", async ({ page, server }) => {
  const watching = page.waitForResponse((response) => response.url().endsWith("/changes"));
  await page.goto("/g/Other/Live");
  await expect(page.getByText("As it was.")).toBeVisible();
  await watching;

  writeFileSync(join(server.home, "Other/Live.md"), "As it is now.\n");

  await expect(page.getByText("As it is now.")).toBeVisible();
  writeFileSync(join(server.home, "Other/Live.md"), "As it was.\n");
});

test("the record on screen stays until the next one is there", async ({ page }) => {
  await page.goto("/g/Notes/Projects/Beta");
  await expect(page.getByText("The beta text.")).toBeVisible();
  let answer = () => {};
  const held = new Promise<void>((resolve) => (answer = resolve));
  await page.route("**/records/Gamma", async (route) => {
    await held;
    await route.continue();
  });

  await (await tree(page)).getByRole("link", { name: "Gamma" }).click();

  await expect(page).toHaveURL(/\/g\/Notes\/Gamma$/);
  await expect(page.getByText("The beta text.")).toBeVisible();
  answer();
  await expect(page.getByText("Gamma's own text.")).toBeVisible();
  await expect(page.getByText("The beta text.")).toHaveCount(0);
});

test("what describes a record is beside it on a wide screen, and around its text on a narrower one", async ({
  page,
  isMobile,
}) => {
  test.skip(isMobile, "a phone has one width");
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/g/Other/Draft");
  const about = page.getByRole("complementary", { name: "About this record" });
  await expect(about.getByText("status", { exact: true })).toBeVisible();
  await expect(about.getByText(/text\/markdown · \d+ B/)).toBeVisible();
  // What is typed outlives a change of the width.
  await page.getByRole("button", { name: "Edit" }).click();
  await page.getByRole("textbox", { name: "Text" }).fill("Typed.");

  await page.setViewportSize({ width: 1100, height: 900 });

  await expect(about).toHaveCount(0);
  await expect(page.getByRole("article").getByText("status", { exact: true })).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Text" })).toHaveText("Typed.");
});

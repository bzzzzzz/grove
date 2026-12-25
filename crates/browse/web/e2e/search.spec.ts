// Search over the open graph: ⌘K or Ctrl+K, or the Search button, opens the palette; Enter opens a record in place.
import { expect, test } from "./fixtures";

test("⌘K finds a record by a word of its text and opens it", async ({ page }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "A phone has no keyboard shortcut; the next test opens the button.");
  await page.goto("/g/Notes/Projects/Alpha");
  await expect(page.getByRole("heading", { level: 1, name: "Alpha" })).toBeVisible();

  await page.keyboard.press("ControlOrMeta+k");
  const palette = page.getByRole("dialog", { name: "Search" });
  await expect(palette).toBeVisible();
  await expect(palette.getByRole("combobox", { name: "Search" })).toBeFocused();
  await page.keyboard.type("xylophone");
  await expect(palette.getByRole("option", { name: /Zebra/ })).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");

  await expect(page).toHaveURL(/\/g\/Notes\/Projects\/Zebra$/);
  await expect(page.getByRole("heading", { level: 1, name: "Zebra" })).toBeVisible();
  await expect(palette).toHaveCount(0);
});

test("the search button opens the palette, which says when nothing matches and closes on Escape", async ({ page }) => {
  await page.goto("/g/Notes");

  await page.getByRole("button", { name: "Search" }).filter({ visible: true }).click();
  const palette = page.getByRole("dialog", { name: "Search" });
  await expect(
    palette.getByText("Find a record by words of its title, fields or text, documents included."),
  ).toBeVisible();
  await palette.getByRole("combobox", { name: "Search" }).fill("nothing-has-this");
  await expect(palette.getByText("Nothing matches “nothing-has-this”.")).toBeVisible();
  await palette.getByRole("combobox", { name: "Search" }).fill("text");
  // Beta's text and Alpha's links both have the word; arrows move between them.
  const options = palette.getByRole("option");
  await expect.poll(() => options.count()).toBeGreaterThan(1);
  await expect(options.first()).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("ArrowDown");
  await expect(options.nth(1)).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("ArrowUp");
  await expect(options.first()).toHaveAttribute("aria-selected", "true");

  await page.keyboard.press("Escape");
  await expect(palette).toHaveCount(0);
  await expect(page).toHaveURL(/\/g\/Notes\/?$/);
});

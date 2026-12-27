// Editing a text: saved when asked, signed in, and never over a change made elsewhere.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { expect, test } from "./fixtures";

const save = process.platform === "darwin" ? "Meta+s" : "Control+s";

test("a note is edited and saved, by the button and by the keyboard, and its fields stay", async ({ page, server }) => {
  const file = join(server.home, "Other/Draft.md");
  await page.goto(server.link("/g/Other/Draft"));
  await page.getByRole("button", { name: "Edit" }).click();
  const field = page.getByRole("textbox", { name: "Text" });
  // The fields are the record's, not its text's.
  await expect(field).toHaveText("# DraftFirst.");
  // Styled as it is typed, with its marks still there.
  await expect(field.getByText("Draft")).toHaveCSS("font-weight", "600");
  await expect(page.getByRole("button", { name: "Save" })).toBeDisabled();

  await field.fill("# Draft\n\nSecond.\n");
  await expect(page.getByRole("status")).toHaveText("Not saved");
  expect(readFileSync(file, "utf8")).toContain("First.");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("status")).toHaveText("Saved");
  expect(readFileSync(file, "utf8")).toBe('+++\nstatus = "draft"\n+++\n# Draft\n\nSecond.\n');

  // Again, at the revision the first one made.
  await field.fill("# Draft\n\nThird.\n");
  await page.keyboard.press(save);
  await expect(page.getByRole("status")).toHaveText("Saved");
  expect(readFileSync(file, "utf8")).toContain("Third.");

  await page.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("article").getByText("Third.")).toBeVisible();
});

test("a file with CRLF line ends keeps them", async ({ page, server }) => {
  await page.goto(server.link("/g/Other/settings"));
  await page.getByRole("button", { name: "Edit" }).click();
  await page.getByRole("textbox", { name: "Text" }).fill("answer = 43\nquestion = 1\n");
  await page.getByRole("button", { name: "Save" }).click();

  await expect(page.getByRole("status")).toHaveText("Saved");
  expect(readFileSync(join(server.home, "Other/settings.toml"), "utf8")).toBe("answer = 43\r\nquestion = 1\r\n");
});

test("a change made elsewhere isn't written over unless the person says so", async ({ page, server }) => {
  const file = join(server.home, "Other/Both.md");
  await page.goto(server.link("/g/Other/Both"));
  await page.getByRole("button", { name: "Edit" }).click();
  const field = page.getByRole("textbox", { name: "Text" });
  await field.fill("Mine.\n");

  writeFileSync(file, "Theirs.\n");

  await expect(page.getByText("This file was changed elsewhere")).toBeVisible();
  await expect(page.getByRole("button", { name: "Save", exact: true })).toBeDisabled();
  await page.keyboard.press(save);
  await expect(field).toHaveText("Mine.");
  expect(readFileSync(file, "utf8")).toBe("Theirs.\n");

  await page.getByRole("button", { name: "Save mine over it" }).click();
  await expect(page.getByRole("status")).toHaveText("Saved");
  await expect(page.getByText("This file was changed elsewhere")).toHaveCount(0);
  expect(readFileSync(file, "utf8")).toBe("Mine.\n");

  // With nothing typed, the field follows the file.
  writeFileSync(file, "Theirs again.\n");
  await expect(field).toHaveText("Theirs again.");
});

test("without signing in nothing is saved, and what was typed stays until it can be", async ({ page, server }) => {
  const file = join(server.home, "Other/Kept.md");
  await page.goto("/g/Other/Kept");
  await page.getByRole("button", { name: "Edit" }).click();
  const field = page.getByRole("textbox", { name: "Text" });
  await field.fill("Typed.\n");
  await expect(page.getByText("To save, sign in")).toBeVisible();
  await expect(page.getByRole("button", { name: "Save" })).toBeDisabled();

  // Leaving asks first, and staying keeps the text.
  page.once("dialog", (dialog) => void dialog.dismiss());
  await page.getByRole("navigation", { name: "Path" }).getByRole("link", { name: "Other" }).click();
  await expect(field).toHaveText("Typed.");

  const other = await page.context().newPage();
  await other.goto(server.link("/"));
  await other.close();
  // As the browser says when the person comes back to the tab.
  await page.evaluate(() => window.dispatchEvent(new Event("visibilitychange")));
  await expect(page.getByText("To save, sign in")).toHaveCount(0);
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("status")).toHaveText("Saved");
  expect(readFileSync(file, "utf8")).toBe("Typed.\n");
});

test("a field is changed where it is, and saved only when asked", async ({ page, server }) => {
  const file = join(server.home, "Other/Shelf/Solaris.md");
  const read = () => readFileSync(file, "utf8");
  const field = (name: string) => page.getByRole("textbox", { name, exact: true });
  const change = (name: string) => page.getByRole("button", { name: `Change ${name}` });
  await page.goto(server.link("/g/Other/Shelf/Solaris"));

  await change("director").click();
  await expect(field("director")).toBeFocused();
  await field("director").fill("Soderbergh");
  await field("director").press("Escape");
  await expect(page.getByRole("definition").filter({ hasText: "Tarkovsky" })).toBeVisible();
  expect(read()).toContain("Tarkovsky");

  await change("director").click();
  await field("director").fill("Andrei Tarkovsky");
  await field("director").press("Enter");
  await expect(page.getByRole("definition").filter({ hasText: "Andrei Tarkovsky" })).toBeVisible();
  await expect(change("director")).toBeFocused();
  expect(read()).toContain('director = "Andrei Tarkovsky"');

  await change("seen").click();
  await page.getByRole("combobox", { name: "seen" }).selectOption("yes");
  expect(read()).toContain('seen = "no"');
  await page.getByRole("button", { name: "Save" }).click();
  await expect(change("seen")).toBeVisible();
  expect(read()).toContain('seen = "yes"');

  // The type declares it and the record lacks it.
  await expect(page.getByRole("definition").filter({ hasText: "—" })).toBeVisible();
  await change("watched").click();
  await field("watched").fill("soon");
  await field("watched").press("Enter");
  await expect(page.getByRole("alert")).toContainText("Not saved.");
  await expect(field("watched")).toHaveValue("soon");
  await field("watched").fill("2026-01-31T18:00:00+01:00");
  await field("watched").press("Enter");
  await expect(change("watched")).toBeVisible();
  expect(read()).toContain("watched = 2026-01-31T18:00:00+01:00");

  await change("director").click();
  await field("director").fill("");
  await field("director").press("Enter");
  await expect(change("director")).toBeVisible();
  expect(read()).not.toContain("director");

  await page.getByText("More", { exact: true }).click();
  await expect(page.getByText("k-72")).toBeVisible();
  await expect(change("catalogue_key")).toHaveCount(0);
});

test("a field isn't saved over a change made elsewhere until the person has seen it", async ({ page, server }) => {
  const file = join(server.home, "Other/Shelf/Stalker.md");
  const field = page.getByRole("textbox", { name: "director", exact: true });
  await page.goto(server.link("/g/Other/Shelf/Stalker"));
  await page.getByRole("button", { name: "Change director" }).click();
  await field.fill("Mine");

  writeFileSync(file, '+++\ntype = "film"\ndirector = "Theirs"\nseen = "yes"\n+++\nAnother.\n');
  await expect(page.getByRole("definition").filter({ hasText: "yes" })).toBeVisible();

  await field.press("Enter");
  await expect(page.getByRole("alert")).toContainText("This record was changed elsewhere");
  await expect(field).toHaveValue("Mine");
  expect(readFileSync(file, "utf8")).toContain("Theirs");

  await field.press("Enter");
  await expect(page.getByRole("button", { name: "Change director" })).toBeVisible();
  expect(readFileSync(file, "utf8")).toContain('director = "Mine"');
});

// What an agent wrote: listed for the graph, shown on the record, and confirmed there by a person who is signed in.
import { appendFileSync } from "node:fs";
import { join } from "node:path";

import { PNG } from "../../../../web/shared/e2e/site";
import { expect, test } from "./fixtures";

test("what an agent wrote is found from the sidebar and confirmed on the record", async ({ page, server }) => {
  await page.goto(server.link("/g/Agent/"));
  // Declarations show nowhere else on the page.
  const written = page.getByRole("region", { name: "Written by an agent" });
  await expect(written.getByText("field rating")).toBeVisible();
  await expect(written.getByRole("button", { name: "Confirm all" })).toHaveCount(0);

  await page.getByRole("link", { name: /^To confirm \d+$/ }).click();
  await expect(page).toHaveURL(/\/confirm\/Agent$/);
  const row = page.getByRole("list", { name: "Records to confirm" }).getByRole("link", { name: /Emma/ });
  await expect(row).toContainText("in Shelf");
  await expect(row).toContainText("aliases · text or file · rating · sources");
  await row.click();

  await expect(written.getByText("https://example.com/emma")).toBeVisible();
  // The agent's part with nothing in it.
  await expect(written.getByRole("listitem").filter({ hasText: "aliases" })).toContainText("Taken out");
  await written.getByRole("button", { name: "Confirm sources" }).click();
  await expect(written.getByText("sources")).toHaveCount(0);
  await expect(written).toBeFocused();
  expect(server.read("Agent/Shelf/Emma.md")).toContain("https://example.com/emma");
  expect(server.read("Agent/Shelf/Emma.md")).toContain('unconfirmed = ["aliases", "content", "rating"]');

  await written.getByRole("button", { name: "Confirm all" }).click();
  await expect(written).toHaveCount(0);
  expect(server.read("Agent/Shelf/Emma.md")).not.toContain("unconfirmed");
  await page.goto("/confirm/Agent");
  await expect(page.getByRole("link", { name: /Persuasion/ }).last()).toBeVisible();
  await expect(page.getByRole("main").getByRole("link", { name: /Emma/ })).toHaveCount(0);
});

test("confirming needs signing in, and says so", async ({ page, server }) => {
  await page.goto("/g/Agent/Persuasion");
  await page.getByRole("button", { name: "Confirm rating" }).click();
  await expect(page.getByRole("alert")).toContainText("To confirm, sign in");
  expect(server.read("Agent/Persuasion.md")).toContain("unconfirmed");
});

test("what changed since it was shown isn't confirmed", async ({ page, server }) => {
  await page.goto(server.link("/g/Agent/Persuasion"));
  const confirm = page.getByRole("button", { name: "Confirm rating" });
  await expect(confirm).toBeVisible();
  // The page doesn't hear of the change before the press.
  await page.route("**/confirmed/**", async (route) => {
    appendFileSync(join(server.home, "Agent/Persuasion.md"), "And more.\n");
    await route.continue();
  });
  await confirm.click();
  await expect(page.getByRole("alert")).toHaveText(
    "This record was changed elsewhere. Look at it again, then confirm.",
  );
  await expect(page.getByText("And more.")).toBeVisible();
  expect(server.read("Agent/Persuasion.md")).toContain("unconfirmed");
});

test("an agent's text that arrives over a draft can't be confirmed unseen", async ({ page, server }) => {
  await page.goto(server.link("/g/Agent/Sanditon"));
  await page.getByRole("button", { name: "Edit" }).click();
  await page.getByRole("textbox", { name: "Text" }).fill("Mine.\n");
  const blob = { mediaType: "text/markdown", extension: "md", bytes: Buffer.from("Theirs.\n").toString("base64") };
  const edits = [
    { content: { path: "Sanditon" }, blob },
    { unset: { path: "Sanditon" }, field: "rating" },
  ];
  server.grove(["apply", "--graph", "Agent", "--as", "agent"], JSON.stringify(edits));

  await expect(page.getByText("This file was changed elsewhere")).toBeVisible();
  await expect(page.getByRole("button", { name: /^Confirm/ })).toHaveCount(0);

  page.on("dialog", (dialog) => void dialog.accept());
  await page.getByRole("button", { name: "Discard" }).click();
  await expect(page.getByText("Theirs.")).toBeVisible();
  await page.getByRole("button", { name: "Confirm text or file" }).click();
  await expect(page.getByRole("region", { name: "Written by an agent" })).toHaveCount(0);
});

test("a field that was taken out and a picture that was replaced show as they are now", async ({ page, server }) => {
  const agent = (edits: object[]) =>
    server.grove(["apply", "--graph", "Agent", "--as", "agent"], JSON.stringify(edits));
  await page.goto(server.link("/g/Agent/cover"));
  const picture = page.getByRole("img", { name: "cover" });
  const before = await picture.getAttribute("src");
  agent([{ set: { path: "cover" }, field: "rating", value: 5 }]);
  agent([{ unset: { path: "cover" }, field: "rating" }]);
  const written = page.getByRole("region", { name: "Written by an agent" });
  await expect(written).toContainText("Taken out, so it is the default: 3");

  const bytes = Buffer.concat([PNG, Buffer.from("more")]).toString("base64");
  agent([{ content: { path: "cover" }, blob: { mediaType: "image/png", extension: "png", bytes } }]);
  await expect(written).toContainText("The file on this page");
  await expect(picture).not.toHaveAttribute("src", before ?? "");
});

test("a graph with nothing to confirm has no such link, and its page says so", async ({ page }) => {
  await page.goto("/g/Other/Hello");
  await expect(page.getByRole("link", { name: "Hello" })).toBeVisible();
  await expect(page.getByRole("link", { name: /To confirm/ })).toHaveCount(0);
  await page.goto("/confirm/Other");
  await expect(page.getByText("Nothing to confirm.")).toBeVisible();
});

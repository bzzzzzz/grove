// What an agent wrote: listed for the graph, shown on the record, and confirmed there by a person who is signed in.
import { appendFileSync } from "node:fs";
import { join } from "node:path";

import { expect, test } from "./fixtures";

test("what an agent wrote is found from the sidebar and confirmed on the record", async ({ page, server }) => {
  await page.goto(server.link("/g/Agent/"));
  // Declarations show nowhere else on the page.
  const written = page.getByRole("region", { name: "Written by an agent" });
  await expect(written.getByText("field rating")).toBeVisible();
  await expect(written.getByRole("button", { name: "Confirm all" })).toHaveCount(0);

  await page.getByRole("link", { name: "To confirm 3" }).click();
  await expect(page).toHaveURL(/\/confirm\/Agent$/);
  const row = page.getByRole("list", { name: "Records to confirm" }).getByRole("link", { name: /Emma/ });
  await expect(row).toContainText("in Shelf");
  await expect(row).toContainText("aliases · text or file · rating · sources");
  await row.click();

  await expect(written.getByRole("link", { name: "https://example.com/emma" })).toBeVisible();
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
  await expect(page.getByRole("link", { name: "To confirm 2" })).toBeVisible();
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

test("a graph with nothing to confirm has no such link, and its page says so", async ({ page }) => {
  await page.goto("/g/Other/Hello");
  await expect(page.getByRole("link", { name: "Hello" })).toBeVisible();
  await expect(page.getByRole("link", { name: /To confirm/ })).toHaveCount(0);
  await page.goto("/confirm/Other");
  await expect(page.getByText("Nothing to confirm.")).toBeVisible();
});

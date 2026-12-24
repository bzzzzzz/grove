// The Teams and Team pages (ux.md, Teams and Team): making a team and managing its heaps.
import type { Page } from "@playwright/test";

import { addItem, createTeam, expect, expectFitsWidth, test } from "./fixtures";

const heaps = (page: Page) => page.getByRole("region", { name: "Heaps" });

test("a team is created with or without a link name, and a taken one is said under its field", async ({ page }) => {
  const linkName = `t-${crypto.randomUUID().slice(0, 8)}`;

  // Without a link name the server makes one from the name, and the note doesn't guess it.
  await page.goto("/teams");
  await page.getByRole("button", { name: "+ Create team" }).click();
  const form = page.getByRole("form", { name: "Create a team" });
  await page.getByLabel("Name", { exact: true }).fill("Garden Club");
  await page.getByRole("button", { name: "Create", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Garden Club", level: 1 })).toBeVisible();
  await expect(page).toHaveURL(/\/teams\/garden-club(-\d+)?$/);
  await expect(page.getByRole("main").getByRole("link", { name: "Teams", exact: true })).toBeVisible();

  // With one, the note shows the link.
  await page.goto("/teams");
  await page.getByRole("button", { name: "+ Create team" }).click();
  await page.getByLabel("Name", { exact: true }).fill("Acme");
  await page.getByLabel("Link name").fill(linkName);
  await expect(form.getByText(`/teams/${linkName}`)).toBeVisible();
  await page.getByRole("button", { name: "Create", exact: true }).click();
  await expect(page).toHaveURL(new RegExp(`/teams/${linkName}$`));

  // The same link name again is taken: the error is under Link name, which gets focus, and typing clears it.
  await page.goto("/teams");
  await page.getByRole("button", { name: "+ Create team" }).click();
  await page.getByLabel("Name", { exact: true }).fill("Acme again");
  const link = page.getByLabel("Link name");
  await link.fill(linkName);
  await page.getByRole("button", { name: "Create", exact: true }).click();
  await expect(link).toHaveAttribute("aria-invalid", "true");
  await expect(link).toHaveAccessibleDescription("That's taken. Pick another.");
  await expect(link).toBeFocused();
  await link.press("End");
  await link.pressSequentially("-2");
  await expect(link).not.toHaveAttribute("aria-invalid");

  // Escape closes the form, and focus goes back to Create team.
  await link.press("Escape");
  await expect(form).toHaveCount(0);
  await expect(page.getByRole("button", { name: "+ Create team" })).toBeFocused();

  // The rows say the heaps, and a personal team that it is only yours.
  const acme = page.getByRole("listitem").filter({ has: page.getByRole("link", { name: "Open Acme" }) });
  await expect(acme).toContainText("1 heap");
  const personal = page.getByRole("listitem").filter({ hasText: "Only you" });
  await expect(personal).toContainText("Only you · 2 heaps");
});

test("a heap is added with or without a link name, and a taken one is said under its field", async ({ page }) => {
  await createTeam(page, "Gardeners");
  const teamPath = new URL(page.url()).pathname;
  const form = page.getByRole("form", { name: "New heap" });

  // Without a link name the server makes one from the name, and no link shows.
  await page.getByRole("button", { name: "+ New heap" }).click();
  await page.getByLabel("New heap name").fill("Seed Swap");
  await expect(form.getByText("New link:")).toHaveCount(0);
  await page.getByRole("button", { name: "Add heap" }).click();
  await expect(heaps(page).getByRole("link", { name: /Seed Swap/ })).toHaveAttribute(
    "href",
    `${teamPath}/heaps/seed-swap`,
  );

  // With one, the form shows the new link, and the heap gets it.
  await page.getByRole("button", { name: "+ New heap" }).click();
  await page.getByLabel("New heap name").fill("Compost");
  await page.getByLabel("Link name").fill("rot");
  await expect(form.getByText(`${teamPath}/heaps/rot`)).toBeVisible();
  await page.getByRole("button", { name: "Add heap" }).click();
  await expect(heaps(page).getByRole("link", { name: /Compost/ })).toHaveAttribute("href", `${teamPath}/heaps/rot`);

  // The same link name again is taken: the error is under Link name, which gets focus, and typing clears it.
  await page.getByRole("button", { name: "+ New heap" }).click();
  await page.getByLabel("New heap name").fill("Compost again");
  const link = page.getByLabel("Link name");
  await link.fill("rot");
  await page.getByRole("button", { name: "Add heap" }).click();
  await expect(link).toHaveAttribute("aria-invalid", "true");
  await expect(link).toHaveAccessibleDescription("That's taken. Pick another.");
  await expect(link).toBeFocused();
  await link.press("End");
  await link.pressSequentially("-2");
  await expect(link).not.toHaveAttribute("aria-invalid");
});

test("the counts come from the server: open items per heap, heaps per team", async ({ page }) => {
  await createTeam(page, "Counting");
  await page.getByRole("button", { name: "+ New heap" }).click();
  await page.getByLabel("New heap name").fill("Ledger");
  await page.getByRole("button", { name: "Add heap" }).click();
  await expect(heaps(page).getByText("0 open")).toBeVisible();

  // Two items in the new heap; the team's page counts them.
  const teamPath = new URL(page.url()).pathname;
  await heaps(page)
    .getByRole("link", { name: /Ledger/ })
    .click();
  await addItem(page, "Balance the books");
  await addItem(page, "File the receipts");
  await page.goto(teamPath);
  await expect(heaps(page).getByText("2 open")).toBeVisible();

  await page.goto("/teams");
  const row = page.getByRole("listitem").filter({ has: page.getByRole("link", { name: "Open Counting" }) });
  await expect(row).toContainText("2 heaps");
});

test("a heap's ⋯ renames it, archives and unarchives it, and shows its history", async ({ page, heapPath }) => {
  // The team's page.
  await page.goto(heapPath.replace(/\/heaps\/[^/]+$/, ""));
  await page.getByRole("button", { name: "+ New heap" }).click();
  await page.getByLabel("New heap name").fill("Garden");
  await page.getByRole("button", { name: "Add heap" }).click();

  const choose = async (heap: string, action: string) => {
    await heaps(page)
      .getByRole("button", { name: `Actions for ${heap}` })
      .click();
    // A menu: a popover on a wider screen, a sheet from the bottom on a phone.
    await page.getByRole("menuitem", { name: action, exact: true }).click();
  };

  await choose("Garden", "Rename");
  const name = page.getByLabel("Name of heap Garden");
  await expect(name).toBeFocused();
  await name.fill("Allotment");
  await name.press("Enter");
  await expect(heaps(page).getByText("Allotment", { exact: true })).toBeVisible();
  // Focus goes back to the ⋯ the editor came from, after Save and after Escape.
  await expect(heaps(page).getByRole("button", { name: "Actions for Allotment" })).toBeFocused();
  await choose("Allotment", "Link name");
  const link = page.getByLabel("Link name of heap Allotment");
  await expect(link).toBeFocused();
  await link.press("Escape");
  await expect(link).toHaveCount(0);
  await expect(heaps(page).getByRole("button", { name: "Actions for Allotment" })).toBeFocused();

  // Archiving offers Undo in the toast.
  await choose("Allotment", "Archive");
  await expect(heaps(page).getByText("Archived", { exact: true })).toBeVisible();
  const toast = page.getByRole("status").filter({ hasText: "“Allotment” is archived." });
  await expect(toast).toBeVisible();
  await toast.getByRole("button", { name: "Undo" }).click();
  await expect(heaps(page).getByText("Archived", { exact: true })).toHaveCount(0);
  await choose("Allotment", "Archive");
  await expect(heaps(page).getByText("Archived", { exact: true })).toBeVisible();
  await choose("Allotment", "Unarchive");
  await expect(heaps(page).getByText("Archived", { exact: true })).toHaveCount(0);

  await choose("Allotment", "History");
  // The rename, with the name before it struck through.
  await expect(heaps(page).getByRole("deletion").filter({ hasText: "Garden" })).toBeVisible();
});

test("the team's ⋯ renames it, changes its link name and opens its activity", async ({ page }) => {
  const linkName = `t-${crypto.randomUUID().slice(0, 8)}`;
  await createTeam(page, "Orchard");
  const more = page.getByRole("button", { name: /^More for / });

  await more.click();
  await page.getByRole("menuitem", { name: "Rename" }).click();
  const name = page.getByLabel("Team name");
  await expect(name).toBeFocused();
  await name.fill("Orchard Co");
  await name.press("Enter");
  await expect(page.getByRole("heading", { name: "Orchard Co", level: 1 })).toBeVisible();
  await expect(more).toBeFocused();

  await more.click();
  await page.getByRole("menuitem", { name: "Link name" }).click();
  const link = page.getByLabel("Team link name");
  await expect(link).toBeFocused();
  // Escape leaves it as it was.
  await link.press("Escape");
  await expect(link).toHaveCount(0);
  await expect(more).toBeFocused();
  // So does Enter with nothing changed.
  await more.click();
  await page.getByRole("menuitem", { name: "Link name" }).click();
  await expect(link).toBeFocused();
  await link.press("Enter");
  await expect(link).toHaveCount(0);
  await expect(more).toBeFocused();
  await more.click();
  await page.getByRole("menuitem", { name: "Link name" }).click();
  await link.fill(linkName);
  await link.press("Enter");
  await expect(page).toHaveURL(new RegExp(`/teams/${linkName}$`));

  await more.click();
  await page.getByRole("menuitem", { name: "Activity" }).click();
  await expect(page).toHaveURL(new RegExp(`/teams/${linkName}/activity$`));
});

test("the team's activity fits the screen with a long team name", async ({ page }) => {
  const name = "Q".repeat(100);
  await createTeam(page, name);
  await page.getByRole("button", { name: /^More for / }).click();
  await page.getByRole("menuitem", { name: "Activity" }).click();
  await expect(page.getByRole("heading", { name: "Team activity", level: 1 })).toBeVisible();
  await expect(page.getByRole("main").getByText(name).first()).toBeVisible();
  await expectFitsWidth(page, "The team's activity");
});

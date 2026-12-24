import { expect, signInAsOwner, test } from "./fixtures";

test("a page with no session says how to sign in, and reloading it signed in goes to the app", async ({ page }) => {
  await signInAsOwner(page);
  await page.context().clearCookies();
  await page.goto("/waiting");
  await expect(page.getByRole("status")).toContainText("You're signed out.");
  await expect(page).toHaveURL(/\/signed-out$/);

  await signInAsOwner(page);
  await page.reload();

  await expect(page).not.toHaveURL(/\/signed-out$/);
  await expect(page.getByRole("link", { name: /^Waiting/ })).toBeVisible();
});

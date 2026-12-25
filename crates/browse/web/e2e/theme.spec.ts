// The theme, picked under the tree and kept in the browser.
import { expect, test } from "./fixtures";

test("the theme picked holds over a reload and in other tabs, and System follows the device", async ({ page }) => {
  const html = page.locator("html");
  const light = "rgb(250, 250, 249)";
  const dark = "rgb(12, 10, 9)";
  // On a phone the setting is in the drawer.
  const pick = async (name: string) => {
    const menu = page.getByRole("button", { name: "Open the tree" });
    if ((await menu.isVisible()) && !(await page.getByRole("dialog").isVisible())) await menu.click();
    const theme = page.getByRole("radiogroup", { name: "Theme" }).filter({ visible: true });
    await theme.getByText(name).click();
    await expect(theme.getByRole("radio", { name })).toBeChecked();
  };
  await page.emulateMedia({ colorScheme: "light" });
  await page.goto("/g/Notes/Gamma");
  await expect(page.getByText("Gamma's own text.")).toBeVisible();
  await expect(html).not.toHaveAttribute("data-theme");
  await expect(page.locator("body")).toHaveCSS("background-color", light);
  const other = await page.context().newPage();
  await other.goto(page.url());

  await pick("Dark");
  await expect(page.locator("body")).toHaveCSS("background-color", dark);
  await expect(other.locator("html")).toHaveAttribute("data-theme", "dark");

  // Dark before the app runs, so a reload doesn't flash light first.
  await page.route("**/assets/*.js", (route) => route.abort());
  await page.reload();
  await expect(html).toHaveCSS("color-scheme", "dark");
  await expect(page.locator("body")).toHaveCSS("background-color", dark);
  await page.unrouteAll();
  await page.reload();

  // Light holds on a dark device, and System follows the device again.
  await page.emulateMedia({ colorScheme: "dark" });
  await pick("Light");
  await expect(page.locator("body")).toHaveCSS("background-color", light);
  await pick("System");
  await expect(html).not.toHaveAttribute("data-theme");
  await expect(page.locator("body")).toHaveCSS("background-color", dark);
});

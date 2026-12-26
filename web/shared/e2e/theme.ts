// The theme a person picks, which every app keeps in the browser the same way.
import { expect, type Locator, type Page } from "@playwright/test";

const LIGHT = "rgb(250, 250, 249)";
const DARK = "rgb(12, 10, 9)";

/**
 * Expects the theme picked on the open page to hold over a reload and in other tabs, and System to follow the device.
 * `setting` shows the choices, should something cover them, and returns their radio group.
 */
export async function expectThemeKept(page: Page, setting: () => Promise<Locator>) {
  const html = page.locator("html");
  const body = page.locator("body");
  const pick = async (name: string) => {
    const theme = await setting();
    await theme.getByText(name).click();
    await expect(theme.getByRole("radio", { name })).toBeChecked();
  };
  await page.emulateMedia({ colorScheme: "light" });
  await expect((await setting()).getByRole("radio", { name: "System" })).toBeChecked();
  await expect(html).not.toHaveAttribute("data-theme");
  await expect(body).toHaveCSS("background-color", LIGHT);
  const other = await page.context().newPage();
  await other.emulateMedia({ colorScheme: "light" });
  await other.goto(page.url());

  await pick("Dark");
  await expect(html).toHaveAttribute("data-theme", "dark");
  await expect(html).toHaveCSS("color-scheme", "dark");
  await expect(body).toHaveCSS("background-color", DARK);
  // Pressing the picked theme again keeps it: there's always one.
  await pick("Dark");
  await expect(html).toHaveAttribute("data-theme", "dark");
  await expect(other.locator("html")).toHaveAttribute("data-theme", "dark");
  await other.close();

  // Dark before the app runs, so a reload doesn't flash light first.
  await page.route("**/assets/*.js", (route) => route.abort());
  await page.reload();
  await expect(html).toHaveAttribute("data-theme", "dark");
  // On <html> itself too, so the browser's own canvas is dark before the CSS loads.
  await expect(html).toHaveCSS("color-scheme", "dark");
  expect(await page.evaluate(() => document.documentElement.style.colorScheme)).toBe("dark");
  await expect(body).toHaveCSS("background-color", DARK);
  await page.unrouteAll();
  await page.reload();
  await expect((await setting()).getByRole("radio", { name: "Dark" })).toBeChecked();

  // Light holds on a dark device, and System follows the device again.
  await page.emulateMedia({ colorScheme: "dark" });
  await pick("Light");
  await expect(html).toHaveAttribute("data-theme", "light");
  await expect(body).toHaveCSS("background-color", LIGHT);
  await pick("System");
  await expect(html).not.toHaveAttribute("data-theme");
  await expect(html).not.toHaveAttribute("style", /color-scheme/);
  await expect(body).toHaveCSS("background-color", DARK);
  await page.emulateMedia({ colorScheme: "light" });
  await expect(body).toHaveCSS("background-color", LIGHT);
}

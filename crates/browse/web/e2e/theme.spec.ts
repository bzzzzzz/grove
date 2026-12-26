// The theme, picked under the tree and kept in the browser.
import { expectThemeKept } from "../../../../web/shared/e2e/theme";
import { expect, test } from "./fixtures";

test("the theme picked holds over a reload and in other tabs, and System follows the device", async ({ page }) => {
  await page.goto("/g/Notes/Gamma");
  await expect(page.getByText("Gamma's own text.")).toBeVisible();
  await expectThemeKept(page, async () => {
    // On a phone the setting is in the drawer.
    await expect(page.getByText("Gamma's own text.")).toBeAttached();
    const menu = page.getByRole("button", { name: "Open the tree" });
    if ((await menu.isVisible()) && !(await page.getByRole("dialog").isVisible())) await menu.click();
    return page.getByRole("radiogroup", { name: "Theme" }).filter({ visible: true });
  });
});

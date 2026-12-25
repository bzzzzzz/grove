// Files with a view of their own: a CSV or TSV file as a table, and a PDF in the browser's viewer.
import { expect, test } from "./fixtures";

test("a CSV file shows as a table, whatever separates its cells", async ({ page }) => {
  await page.goto("/g/Notes/Tables/costs");
  await expect(page.getByRole("columnheader")).toHaveText(["Item", "Price", "Note"]);
  await expect(page.getByRole("row").nth(1).getByRole("cell")).toHaveText(["Sofa", "1.200,50", "grey; from a shop"]);
  // Numbers line up at the right.
  await expect(page.getByRole("cell", { name: "35,00" })).toHaveCSS("text-align", "right");
  await expect(page.getByText("2 rows")).toBeVisible();

  await page.goto("/g/Notes/Tables/parts");
  await expect(page.getByRole("row").nth(1).getByRole("cell")).toHaveText(["Bolt, M4", "12"]);
});

test("a long table shows more rows when asked, and a broken one shows as text", async ({ page }) => {
  await page.goto("/g/Notes/Tables/long");
  await expect(page.getByRole("row")).toHaveCount(501);
  await expect(page.getByText("500 of 1,200 rows")).toBeVisible();
  await page.getByRole("button", { name: "Show 500 more" }).click();
  await page.getByRole("button", { name: "Show 200 more" }).click();
  await expect(page.getByRole("row")).toHaveCount(1201);
  await expect(page.getByRole("button", { name: /more/ })).toHaveCount(0);

  await page.goto("/g/Notes/Tables/broken");
  await expect(page.getByText('"never closed,1')).toBeVisible();
  await expect(page.getByRole("table")).toHaveCount(0);
});

for (const hasViewer of [true, false]) {
  test(`a PDF ${hasViewer ? "shows in a frame" : "is only linked to in a browser that shows none"}`, async ({
    page,
  }) => {
    // The tests' browser has no viewer of its own.
    await page.addInitScript((has) => {
      Object.defineProperty(Navigator.prototype, "pdfViewerEnabled", { get: () => has });
    }, hasViewer);
    // A browser without a viewer downloads what the frame loads; the server's own tests cover the answer.
    await page.route("**/pdf/**", (route) => route.fulfill({ contentType: "text/plain", body: "the PDF" }));
    await page.goto("/g/Notes/Projects/report");

    await expect(page.getByRole("link", { name: "Download report.pdf" })).toBeVisible();
    await expect(page.getByRole("link", { name: "Open in a new tab" })).toHaveAttribute(
      "href",
      "/api/graphs/Notes/pdf/Projects/report",
    );
    const frame = page.locator("iframe");
    if (hasViewer) await expect(frame.contentFrame().getByText("the PDF")).toBeVisible();
    else await expect(frame).toHaveCount(0);
  });
}

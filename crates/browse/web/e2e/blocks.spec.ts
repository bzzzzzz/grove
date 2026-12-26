// A record's `mermaid` fences drawn as diagrams, and its `html` fences live in sandboxed frames that can't reach the
// reader, as Upheap's documents show them (upheap/web/e2e/documents.spec.ts).
import { expectSandboxed } from "../../../../web/shared/e2e/sandbox";
import { expect, test } from "./fixtures";

test("a Mermaid fence draws as a diagram, in a frame of its own", async ({ page }) => {
  // Mermaid is the frame's: the app's own page never asks for it.
  const requests: { url: string; fromApp: boolean }[] = [];
  page.on("request", (request) => requests.push({ url: request.url(), fromApp: request.frame() === page.mainFrame() }));
  await page.goto("/g/Notes/Diagrams");

  const diagram = page.getByRole("img", { name: "Diagram" });
  await expect(diagram).toBeVisible();
  await expect.poll(() => diagram.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBeGreaterThan(0);
  expect(await diagram.getAttribute("src")).toMatch(/^data:image\/svg\+xml,.*%3Csvg/);
  expect(requests.filter(({ fromApp, url }) => fromApp && /mermaid(?!-frame)/i.test(url))).toEqual([]);
  // A fence inside a longer fence is the code it is.
  await expect(page.locator("pre code").filter({ hasText: "<p>Not a block</p>" })).toBeVisible();
});

test("an html fence shows live in a sandboxed frame, sized to its content", async ({ page }) => {
  await page.goto("/g/Notes/Diagrams");

  const frame = page.locator('iframe[title="Widget"]');
  await expect(frame).toHaveAttribute("sandbox", "allow-scripts");
  await expect(page.frameLocator('iframe[title="Widget"]').getByText("Live widget")).toBeVisible();
  await expect(page.getByText("HTML from this note, shown in a sandbox.").first()).toBeVisible();
  // The height script reports the content's height, so the frame grows past its first 160 px.
  await expect.poll(async () => Math.round((await frame.boundingBox())?.height ?? 0)).toBeGreaterThanOrEqual(300);
  // The second block is the indented one, numbered after the first.
  await expect(page.frameLocator('iframe[title="Probe"]').getByText("Probe")).toBeVisible();
});

test("an html fence's frame can't reach the reader", async ({ page, cspViolations }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "The sandbox doesn't depend on the width.");
  await expectSandboxed(page, cspViolations, {
    open: () => page.goto("/g/Notes/Diagrams"),
    title: "Probe",
    address: "/frames/Diagrams?block=1",
    api: "/api/graphs",
  });
});

test("an html fence's script doesn't run, and its address answers frames only", async ({
  page,
  cspViolations,
}, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "What a block may run doesn't depend on the width.");
  // Opened as a tab's page, the block could navigate the tab anywhere.
  const direct = await page.goto("/api/graphs/Notes/frames/Diagrams?block=0");
  expect(direct?.status()).toBe(404);
  expect(cspViolations).toEqual([]);
  const mermaidPage = await page.goto("/mermaid-frame.html");
  expect(mermaidPage?.status()).toBe(404);

  await page.goto("/g/Notes/Scripted");
  // Chromium logs a CSP error when it refuses the script: that is the sign it was refused, not just slow.
  await expect.poll(() => cspViolations.length).toBeGreaterThan(0);
  await expect(page.frameLocator('iframe[title="HTML block"]').locator("#r")).toHaveText("static");
  cspViolations.length = 0;
});

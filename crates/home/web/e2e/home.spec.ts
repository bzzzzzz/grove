import { createServer } from "node:http";
import type { AddressInfo } from "node:net";

import type { Page } from "@playwright/test";

import { expect, frameOf, serveOutside, test } from "./fixtures";

const tab = (page: Page, name: string) => page.getByRole("navigation", { name: "Pages" }).getByRole("link", { name });

test("the pages are under one address, and stay as they were left", async ({ page, site }) => {
  await page.goto(site.link("/browse/g/Life/People/Ann"));
  const reader = frameOf(page, "Reader");
  await expect(reader.getByRole("heading", { name: "Ann", level: 1 })).toBeVisible();
  await expect(tab(page, "Reader")).toHaveAttribute("aria-current", "page");
  await expect(page).toHaveURL(/:\d+\/browse\/g\/Life\/People\/Ann$/);

  // Going on inside a page is followed by the address and the title.
  await reader.getByRole("link", { name: "Bob" }).last().click();
  await expect(reader.getByRole("heading", { name: "Bob", level: 1 })).toBeVisible();
  await expect(page).toHaveURL(/\/browse\/g\/Life\/People\/Bob/);
  await expect(page).toHaveTitle(/Bob|Grove/);
  const scrolled = () => reader.locator("html").evaluate(() => window.scrollY);
  await reader.locator("html").evaluate(() => window.scrollTo(0, 900));

  await tab(page, "Classifier").click();
  await expect(frameOf(page, "Classifier").getByText("Life").first()).toBeVisible();
  await expect(page).toHaveURL(/\/classify\//);
  await expect(reader.getByRole("heading", { name: "Bob", level: 1 })).toBeHidden();

  // The other is as it was, and isn't loaded again.
  await tab(page, "Reader").click();
  await expect(reader.getByRole("heading", { name: "Bob", level: 1 })).toBeVisible();
  expect(await scrolled()).toBe(900);
  await expect(page).toHaveURL(/\/browse\/g\/Life\/People\/Bob/);

  // A reload opens what the address names.
  await page.reload();
  await expect(reader.getByRole("heading", { name: "Bob", level: 1 })).toBeVisible();
});

test("back goes through the pages and what was opened in them", async ({ page, site }) => {
  await page.goto(site.link("/browse/g/Life/People/Ann"));
  const reader = frameOf(page, "Reader");
  await reader.getByRole("link", { name: "Bob" }).last().click();
  await expect(page).toHaveURL(/People\/Bob/);
  await tab(page, "Classifier").click();
  await expect(page).toHaveURL(/\/classify\//);
  await expect(frameOf(page, "Classifier").getByText("Life").first()).toBeVisible();

  await page.goBack();
  await expect(page).toHaveURL(/\/browse\/g\/Life\/People\/Bob/);
  await expect(reader.getByRole("heading", { name: "Bob", level: 1 })).toBeVisible();
  await page.goBack();
  await expect(reader.getByRole("heading", { name: "Ann", level: 1 })).toBeVisible();
  await expect(page).toHaveURL(/\/browse\/g\/Life\/People\/Ann$/);
  await page.goForward();
  await expect(reader.getByRole("heading", { name: "Bob", level: 1 })).toBeVisible();
  await expect(page).toHaveURL(/People\/Bob/);
});

test("without a path it opens what was open last", async ({ page, site }) => {
  await page.goto(site.link("/browse/g/Life/People/Ann"));
  await expect(frameOf(page, "Reader").getByRole("heading", { name: "Ann", level: 1 })).toBeVisible();

  await page.goto(`http://127.0.0.1:${site.ports.home}/`);
  await expect(frameOf(page, "Reader").getByRole("heading", { name: "Ann", level: 1 })).toBeVisible();
  await expect(page).toHaveURL(/People\/Ann$/);
});

test("the theme is one for all pages", async ({ page, site }) => {
  await page.goto(site.link("/classify"));
  const [review, reader] = [frameOf(page, "Classifier"), frameOf(page, "Reader")];
  await expect(review.getByText("Life").first()).toBeVisible();
  await page.getByRole("button", { name: "Theme: as the device" }).click();
  await page.getByRole("button", { name: "Theme: light" }).click();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  await expect(review.locator("html")).toHaveAttribute("data-theme", "dark");

  // A page that is opened later has it, and one that is picked inside a page holds for all.
  await tab(page, "Reader").click();
  await expect(reader.locator("html")).toHaveAttribute("data-theme", "dark");
  if ((page.viewportSize()?.width ?? 0) < 800) return;
  await reader.getByText("Light", { exact: true }).click();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  await expect(review.locator("html")).toHaveAttribute("data-theme", "light");
});

test("what was written is saved though the page's server was started again", async ({ page, site }) => {
  await page.goto(site.link("/browse/g/Life/People/Ann"));
  const reader = frameOf(page, "Reader");
  await reader.getByRole("button", { name: "Edit" }).click();
  await reader.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("Half written.");
  // It forgets who is signed in.
  await site.stop("browse");
  await site.start("browse");
  await reader.getByRole("button", { name: "Save" }).click();
  await expect.poll(() => site.read("Life/People/Ann.md")).toContain("Half written.");
});

test("a page that isn't running says so, and opens once it is", async ({ page, site }) => {
  await site.stop("classify");
  await page.goto(site.link("/classify"));
  await expect(page.getByRole("alert")).toContainText("Classifier can't be opened.");
  await site.start("classify");
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(frameOf(page, "Classifier").getByText("Life").first()).toBeVisible();

  await page.goto(`http://127.0.0.1:${site.ports.home}/nothing/x`);
  await expect(page.getByRole("alert")).toContainText("There is no page called nothing");
});

test("Grove.app shows a page without loading the others again", async ({ page, site }) => {
  await page.goto(site.link("/browse/g/Life/People/Ann"));
  const reader = frameOf(page, "Reader");
  await expect(reader.getByRole("heading", { name: "Ann", level: 1 })).toBeVisible();
  await reader.locator("html").evaluate((html) => html.setAttribute("data-kept", ""));
  await page.evaluate(() => (window as { groveShow?: (address: string) => void }).groveShow?.("/classify/g/Life"));
  await expect(page).toHaveURL(/\/classify\/g\/Life/);
  await tab(page, "Reader").click();
  await expect(reader.locator("html")).toHaveAttribute("data-kept", "");
});

test("nobody else gets in, and no other page may frame one", async ({ page, site, browser }) => {
  const home = `http://127.0.0.1:${site.ports.home}`;
  const answer = await page.goto(`${home}/browse/g/Life`);
  expect(answer?.status()).toBe(401);
  await expect(page.getByText("grove home open")).toBeVisible();
  expect((await page.request.get(`${home}/api/pages`)).status()).toBe(401);

  // Another server on this computer, such as one in development.
  const context = await browser.newContext();
  const server = createServer((_, answer) => {
    answer.setHeader("Content-Type", "text/html");
    answer.end(`<iframe src="http://127.0.0.1:${site.ports.browse}/g/Life/People/Ann"></iframe>`);
  });
  await new Promise<void>((ready) => server.listen(0, "127.0.0.1", ready));
  try {
    const other = await context.newPage();
    const refused = other.waitForEvent("console", (said) => said.text().includes("frame-ancestors"));
    await other.goto(`http://127.0.0.1:${(server.address() as AddressInfo).port}/`);
    await refused;
    await expect(other.frameLocator("iframe").getByText("A friend")).toHaveCount(0);
  } finally {
    await context.close();
    server.close();
  }
});

test("a phone has the same page at the address it was let in at", async ({ browser, site }, info) => {
  const outside = await serveOutside(site);
  const context = await browser.newContext({
    ...info.project.use,
    ignoreHTTPSErrors: true,
    proxy: { server: outside.proxy },
  });
  try {
    const page = await context.newPage();
    const given = ["--address", "https://home.test", "--graph", "Life", "--page", "browse", "--page", "classify"];
    await page.goto(site.grove(["share", "add", "phone", ...given]));
    await page.getByRole("button", { name: "Let this browser in" }).click();

    const reader = frameOf(page, "Reader");
    await expect(page).toHaveURL(/^https:\/\/home\.test\/browse\/g\/Life/);
    await page.goto("https://home.test/browse/g/Life/People/Ann");
    await expect(reader.getByRole("heading", { name: "Ann", level: 1 })).toBeVisible();
    await tab(page, "Classifier").click();
    await expect(frameOf(page, "Classifier").getByText("Life").first()).toBeVisible();
    await page.goBack();
    await expect(reader.getByRole("heading", { name: "Ann", level: 1 })).toBeVisible();

    await reader.getByRole("button", { name: "Edit" }).click();
    await reader.locator(".cm-content").click();
    await page.keyboard.type("From the phone. ");
    await reader.getByRole("button", { name: "Save" }).click();
    await expect.poll(() => site.read("Life/People/Ann.md")).toContain("From the phone.");
  } finally {
    await context.close();
    outside.close();
  }
});

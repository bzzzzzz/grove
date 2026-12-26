// Workers on the Agents page (ux.md, Agents): letting one in by its code or its link, a token for one that starts with
// nobody there, and signing one out. The worker is played through the API, as `upheap work run` would.
import type { Page } from "@playwright/test";

import { expect, expectFitsWidth, headers, openAgents, statusWith, test } from "./fixtures";

/** Asks to be let in, as a worker that starts. */
async function ask(page: Page, name: string): Promise<{ code: string; secret: string }> {
  const asked = await page.request.post("/api/v1/workers/join", { headers, data: { name, version: "1.0.0" } });
  expect(asked.status()).toBe(201);
  return asked.json();
}

/** The token the worker is given, or `null` while nobody let it in. */
async function tokenOf(page: Page, secret: string): Promise<string | null> {
  const answer = await page.request.post("/api/v1/workers/join/wait", { headers, data: { secret } });
  expect(answer.status()).toBe(200);
  return (await answer.json()).token;
}

const asWorker = (token: string) => ({ authorization: `Bearer ${token}` });

test("a worker is let in by typing its code, and signed out", async ({ page }) => {
  const { code, secret } = await ask(page, "build-box");
  await openAgents(page);
  await page.getByRole("link", { name: "Let a worker in" }).click();

  await page.getByRole("textbox", { name: "Code" }).fill(code.toLowerCase().replace("-", ""));
  await page.getByRole("button", { name: "Go on" }).click();

  const asks = page.getByRole("region", { name: "build-box" });
  await expect(asks.getByText("Go on only if you just started it")).toBeVisible();
  await expect(asks.getByText(/^It takes work from e2e /)).toBeVisible();
  await expectFitsWidth(page, "Let a worker in");
  expect(await tokenOf(page, secret)).toBeNull();
  await asks.getByRole("button", { name: "Let in" }).click();

  await expect(statusWith(page, "build-box is let in")).toBeFocused();
  const token = (await tokenOf(page, secret)) ?? "";
  expect(token).toMatch(/^upw_/);
  await page.getByRole("status").getByRole("link", { name: "Agents" }).click();
  const agent = page.getByRole("region", { name: "build-box" });
  await expect(agent.getByText(/let in today, heard from /)).toBeVisible();
  await agent.getByRole("button", { name: /^build-box ·/ }).click();
  await expect(agent.getByText("It runs upheap 1.0.0, another version than this one")).toBeVisible();

  await agent.getByRole("button", { name: "Sign out build-box" }).click();
  await agent.getByRole("alertdialog").getByRole("button", { name: "Sign out" }).click();

  await expect(statusWith(page, "build-box is signed out.")).toBeVisible();
  await expect(agent.getByText(/let in today/)).toHaveCount(0);
  expect((await page.request.get("/api/v1/worker", { headers: asWorker(token) })).status()).toBe(401);
});

test("the link fills in the code and lets nobody in by itself", async ({ page }) => {
  const { code, secret } = await ask(page, "nightly");

  await page.goto(`/let-in-worker#${code}`);

  await expect(page.getByRole("heading", { name: "nightly" })).toBeVisible();
  expect(await tokenOf(page, secret)).toBeNull();
  await page.getByRole("button", { name: "Let in" }).click();
  await expect(statusWith(page, "nightly is let in")).toBeVisible();
});

test("a code nobody shows is refused, without saying who else asks", async ({ page }) => {
  await ask(page, "secret-box");

  await page.goto("/let-in-worker#ZZZZ-9999");

  await expect(page.getByText("No worker waits with this code.")).toBeVisible();
  await expect(page.getByText("secret-box")).toHaveCount(0);
});

test("a link opened signed out goes on once signed in", async ({ page }) => {
  const { code } = await ask(page, "build-box");
  const cookies = await page.context().cookies();
  await page.context().clearCookies();
  // Away first: only another fragment would keep the page, and what it knows of the person.
  await page.goto("about:blank");
  await page.goto(`/let-in-worker#${code}`);
  await expect(page.getByRole("status")).toContainText("You're signed out.");

  await page.context().addCookies(cookies);
  await page.reload();

  await expect(page.getByRole("heading", { name: "build-box" })).toBeVisible();
});

test("a token for a worker's environment is shown once, and ends on a date", async ({ page }) => {
  await openAgents(page);
  await page.getByRole("button", { name: "Make a token" }).click();
  const form = page.getByRole("form", { name: "Make a token" });
  await expect(form.getByRole("combobox", { name: "Expires" }).getByRole("option")).toHaveText([
    "30 days",
    "90 days",
    "1 year",
  ]);
  await form.getByRole("textbox", { name: "Name" }).fill("nightly");
  await form.getByRole("button", { name: "Make token" }).click();

  const made = page.getByRole("group", { name: "New token" });
  const token = await made.getByRole("textbox", { name: "Token" }).inputValue();
  expect(token).toMatch(/^upw_/);
  await expect(made.getByText("upheap work run")).toBeVisible();
  const reported = await page.request.put("/api/v1/worker", {
    headers: asWorker(token),
    data: { signed_out_of: ["github", "claude"] },
  });
  expect(reported.status()).toBe(204);
  await made.getByRole("button", { name: "Done" }).click();

  await expect(page.getByRole("button", { name: "Make a token" })).toBeFocused();
  await openAgents(page);
  const agent = page.getByRole("region", { name: "nightly" });
  await expect(agent.getByText("Its machine is signed out of GitHub and Claude.")).toBeVisible();
  await agent.getByRole("button", { name: /^nightly ·/ }).click();
  await expect(agent.getByText(/with a token that ends /)).toBeVisible();
});

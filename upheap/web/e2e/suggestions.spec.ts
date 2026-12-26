// The changes agents suggest to a heap's context and links (ux.md, Suggested changes): on Waiting for me and on the
// heap's Context tab. An agent makes one in its run, through the API.
import type { Page } from "@playwright/test";

import {
  addNote,
  create,
  expect,
  expectFitsWidth,
  headers,
  openWaiting,
  patch,
  sendAndClaim,
  statusWith,
  test,
  waitingEntry,
} from "./fixtures";

const BEFORE = "# Website\n\nBuild it with make.\n\nOne\n\nTwo\n\nThree\n\nFour";
const AFTER = BEFORE.replace("make", "just");

const suggestions = (page: Page) => page.getByRole("region", { name: "Suggested changes" });
const heapApi = (heapPath: string) => `/api/v1${heapPath}`;
const heapOf = async (page: Page, heapPath: string) => (await page.request.get(heapApi(heapPath))).json();

async function setContext(page: Page, heapPath: string, context: string) {
  await patch(page, heapApi(heapPath), (await heapOf(page, heapPath)).version, { context });
}

/** Has an agent suggest to build with just, and a link, from its run on "Fix the build". */
async function suggest(page: Page, heapPath: string) {
  await setContext(page, heapPath, BEFORE);
  const { item } = await addNote(page, heapPath, "Fix the build", { description: "Why and how" });
  const run = await sendAndClaim(page, heapPath, item);
  const links = [{ name: "Repository", url: "https://example.com/website" }];
  const why = "The Makefile is gone.";
  await create(page, `${heapApi(heapPath)}/suggestions`, { context: AFTER, links, why }, run);
}

test("a suggestion waits for the person, who accepts it", async ({ page, heapPath }) => {
  await suggest(page, heapPath);
  await openWaiting(page, 1);
  await expect(waitingEntry(page)).toHaveText(/1$/);

  const card = suggestions(page).getByRole("listitem").first();
  await expect(card.getByText("The Makefile is gone.")).toBeVisible();
  await expect(card.getByRole("link", { name: "Fix the build" })).toBeVisible();
  const lines = card.getByRole("group", { name: "Context" });
  await expect(lines.getByRole("deletion")).toContainText("Build it with make.");
  await expect(lines.getByRole("insertion")).toContainText("Build it with just.");
  await expect(lines.getByText("Four")).toHaveCount(0);
  await lines.getByRole("button", { name: /unchanged lines$/ }).click();
  await expect(lines.getByText("Four")).toBeVisible();
  await expect(card.getByText("New link Repository:")).toBeVisible();
  await expectFitsWidth(page, "Waiting for me");
  await card.getByRole("button", { name: "Accept", exact: true }).click();

  await expect(statusWith(page, "is changed as suggested.")).toBeVisible();
  await expect(page.getByText("Nothing waits for you.")).toBeVisible();
  const heap = await heapOf(page, heapPath);
  expect(heap.context).toBe(AFTER);
  expect(heap.links).toEqual([{ name: "Repository", url: "https://example.com/website" }]);
});

test("the heap's list leads to its suggestions, and one is dismissed with a line why", async ({ page, heapPath }) => {
  await suggest(page, heapPath);
  await page.reload();
  await page.getByRole("link", { name: "1 suggested change to this heap" }).click();

  await expect(page).toHaveURL(/\/settings\/context$/);
  await suggestions(page).getByRole("button", { name: "Dismiss" }).click();
  const form = page.getByRole("form", { name: "Dismiss the suggestion" });
  await form.getByRole("textbox").fill("We go back to make.");
  await form.getByRole("button", { name: "Dismiss" }).click();

  await expect(statusWith(page, "The suggestion is dismissed.")).toBeVisible();
  await expect(suggestions(page)).toHaveCount(0);
  expect((await heapOf(page, heapPath)).context).toBe(BEFORE);
  const { dismissed } = await (await page.request.get(`${heapApi(heapPath)}/suggestions`)).json();
  expect(dismissed).toMatchObject([{ why: "The Makefile is gone.", because: "We go back to make." }]);
});

test("one that no longer fits can't be accepted as it is, only edited", async ({ page, heapPath }) => {
  await suggest(page, heapPath);
  await setContext(page, heapPath, BEFORE.replace("make", "a script"));
  await openWaiting(page, 1);

  const card = suggestions(page).getByRole("listitem").first();
  await expect(card.getByText("The heap has changed since the agent saw it")).toBeVisible();
  await expect(card.getByRole("button", { name: "Accept", exact: true })).toHaveCount(0);
  await card.getByRole("button", { name: "Edit and accept" }).click();
  const form = page.getByRole("form", { name: "Edit the suggestion" });
  await expect(form.getByText("Build it with a script.")).toBeVisible();
  await expect(form.getByRole("textbox", { name: "Heap context" })).toContainText("Build it with just.");
  // The heap changes once more while the form is open.
  await setContext(page, heapPath, BEFORE.replace("make", "two scripts"));
  await form.getByRole("button", { name: "Accept" }).click();
  await expect(form.getByRole("alert")).toContainText("The heap changed while you were editing.");
  await expect(form.getByText("Build it with two scripts.")).toBeVisible();
  await form.getByRole("button", { name: "Accept" }).click();

  await expect(statusWith(page, "is changed as you edited it.")).toBeVisible();
  expect((await heapOf(page, heapPath)).context).toBe(AFTER);
});

test("an agent's comment on another item says which item it came from", async ({ page, heapPath }) => {
  const other = await addNote(page, heapPath, "Move the docs");
  const { item } = await addNote(page, heapPath, "Fix the build", { description: "Why and how" });
  const run = await sendAndClaim(page, heapPath, item);
  const commented = await page.request.post(`${other.item}/comments`, {
    headers: { ...headers, "upheap-run": run },
    data: { body: "The build no longer makes them." },
  });
  expect(commented.ok()).toBe(true);

  await page.goto(other.item.replace("/api/v1", ""));

  const comments = page.getByRole("region", { name: "Comments" });
  await expect(comments.getByRole("listitem")).toContainText("from Fix the build");
});

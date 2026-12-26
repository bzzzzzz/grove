// Waiting for me (ux.md, Waiting for me): every open question across the person's heaps, answered in its row. Nothing
// in the web app asks a question, so they are seeded through the API, as another member or an agent would. Server
// build only.
import type { Locator, Page } from "@playwright/test";

import {
  addNote,
  closeItem,
  expect,
  isPhone,
  itemPane,
  mainRows,
  makeAcme,
  makeHeap,
  noteWithQuestions,
  patch,
  row,
  teamIn,
  test,
  waitingEntry,
} from "./fixtures";

/** Makes a heap in `team`, with this context if given, and returns its path. */
async function newHeap(page: Page, team: string, name: string, context?: string) {
  const heap = await makeHeap(page, team, name);
  if (context) await patch(page, `/api/v1${heap.path}`, heap.version, { context });
  return heap.path;
}

const waitingPath = (page: Page) => new URL(page.url()).pathname;

test("on a phone an open question is found in the Waiting tab and answered without opening the item", async ({
  page,
  heapPath,
}) => {
  const other = await newHeap(page, teamIn(heapPath), "Launch");
  const certs = await noteWithQuestions(page, heapPath, "Rotate the certs", [
    { kind: "question", text: "Which CA do we use?" },
  ]);
  await noteWithQuestions(
    page,
    other,
    "Plan the launch",
    [{ kind: "question", text: "Which date?", choices: ["Monday", "Friday"] }],
    { need: "critical" },
  );
  await page.reload();

  // No count at zero was the state before; now it shows 2.
  await expect(waitingEntry(page)).toHaveAccessibleName(/ 2$/);
  await waitingEntry(page).click();
  await expect(page.getByRole("heading", { name: "Waiting for me · 2", level: 1 })).toBeVisible();
  await expect(mainRows(page)).toHaveCount(2);
  const waiting = waitingPath(page);
  expect(waiting.endsWith("/waiting")).toBe(true);

  // The more important one is first: answer it in its row.
  const first = mainRows(page).first();
  await expect(first).toContainText("Which date?");
  const reply = first.getByRole("button", { name: "Reply", exact: true });
  await expect(reply).toBeDisabled();
  await first.getByRole("radiogroup", { name: "Which date?" }).locator("label").filter({ hasText: "Friday" }).click();
  if (isPhone(page)) expect(Math.round((await reply.boundingBox())?.height ?? 0)).toBeGreaterThanOrEqual(44);
  await reply.click();

  // The row leaves, the count drops, the next row's first control has the focus, a screen reader is told, and the
  // item was never opened.
  await expect(mainRows(page)).toHaveCount(1);
  await expect(page.getByRole("heading", { name: "Waiting for me · 1", level: 1 })).toBeVisible();
  await expect(waitingEntry(page)).toHaveAccessibleName(/ 1$/);
  await expect(page.getByLabel("Answer")).toBeFocused();
  await expect(page.getByRole("status").filter({ hasText: "Replied to" })).toHaveText("Replied to “Which date?”.");
  expect(waitingPath(page)).toBe(waiting);
  await expect(itemPane(page)).toHaveCount(0);

  // The server has the reply, and the other question still waits.
  const asked = await (await page.request.get(certs.item)).json();
  expect(asked.questions[0].state).toBe("open");
  await mainRows(page).first().getByLabel("Answer").fill("Let's Encrypt");
  await mainRows(page).first().getByRole("button", { name: "Reply", exact: true }).click();

  // The last reply: the empty state, no count anywhere, and the focus on the heading.
  await expect(page.getByText("Nothing waits for you.")).toBeVisible();
  await expect(page.getByText("Questions from agents, and work whose blocker was closed, show up here.")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Waiting for me", level: 1, exact: true })).toBeFocused();
  await expect(waitingEntry(page)).toHaveAccessibleName(/^Waiting( for me)?$/);
  expect((await (await page.request.get(certs.item)).json()).questions[0].reply.comment).toBe("Let's Encrypt");
});

test("rows follow the score across heaps, with their item, heap, team and step, and Details unfold their context", async ({
  page,
  heapPath,
}) => {
  // A second team, so the team names show.
  const acme = await newHeap(page, await makeAcme(page), "Launch", "Ship by **June**. Reviews happen on Fridays.");
  const certs = await noteWithQuestions(
    page,
    heapPath,
    "Rotate the certs",
    [
      { kind: "question", text: "Which CA do we use?", details: "Internal or public.", step: 1 },
      { kind: "request", text: "Put a token in the vault." },
    ],
    { description: "The certs expire on the **3rd**.", task: true },
  );
  await noteWithQuestions(
    page,
    acme,
    "Plan the launch",
    [{ kind: "question", text: "Which regions?", choices: ["EU", "US"], many: true }],
    { need: "critical" },
  );
  await noteWithQuestions(page, acme, "Quiet", [{ kind: "question", text: "Any plans?" }], { need: "idea" });
  await page.goto("/waiting");

  await expect(mainRows(page)).toHaveCount(4);
  // Highest score first; the two questions of one item are next to each other, by number.
  const texts = await mainRows(page).locator("p[id^='question-text-']").allTextContents();
  expect(texts).toEqual(["Which regions?", "Which CA do we use?", "Put a token in the vault.", "Any plans?"]);

  // The head line: what it is, the item as a link, the heap, the team (the user is in two), the step.
  const regions = mainRows(page).filter({ hasText: "Which regions?" });
  await expect(regions).toContainText("Question · pick any");
  await expect(regions.getByRole("link", { name: "Plan the launch", exact: true })).toBeVisible();
  await expect(regions).toContainText("Launch · Acme");
  const ca = mainRows(page).filter({ hasText: "Which CA do we use?" });
  // A personal heap names no team, a shared one does; and a step shows by its title.
  const head = (locator: Locator) => locator.locator("p", { has: page.getByRole("link") }).first();
  await expect(head(ca)).toHaveText(/^Question · Rotate the certs · e2e [0-9a-f]{8} · step “Pick the CA”$/);
  await expect(head(regions)).toHaveText("Question · pick any · Plan the launch · Launch · Acme");
  // The title is a 44 px target to a finger.
  if (isPhone(page)) {
    const link = await ca.getByRole("link", { name: "Rotate the certs", exact: true }).boundingBox();
    expect(Math.round(link?.height ?? 0)).toBeGreaterThanOrEqual(44);
  }
  await expect(mainRows(page).filter({ hasText: "Put a token in the vault." })).toContainText("Request");

  // Details holds the details as Markdown text, and Context under it the item's and the heap's, fetched when opened.
  const contextRequests: string[] = [];
  page.on("request", (request) => {
    if (/\/items\/[^/]+$/.test(new URL(request.url()).pathname)) contextRequests.push(request.url());
  });
  await expect(ca.getByText("The certs expire on the")).toHaveCount(0);
  await ca.getByRole("button", { name: "Details", exact: true }).click();
  await expect(ca.getByText("Internal or public.")).toBeVisible();
  expect(contextRequests).toEqual([]);
  await ca.getByRole("button", { name: "Context", exact: true }).click();
  await expect(ca.locator("strong")).toHaveText("3rd");
  await expect(ca.getByRole("heading", { name: "This item" })).toBeVisible();
  // The personal heap has no context written.
  await expect(ca.getByText("No context")).toBeVisible();

  // Without details, Context stands alone, and the heap's context shows under the heap's name.
  await regions.getByRole("button", { name: "Context", exact: true }).click();
  await expect(regions.getByRole("heading", { name: "Launch", exact: true })).toBeVisible();
  await expect(regions.locator("strong")).toHaveText("June");
  await expect(regions).toContainText("Ship by June. Reviews happen on Fridays.");
  await expect(regions.getByRole("button", { name: "Details" })).toHaveCount(0);

  // The title opens the item in its heap.
  await ca.getByRole("link", { name: "Rotate the certs", exact: true }).click();
  await expect(page).toHaveURL(new RegExp(`${heapPath}/items/${certs.key}$`));
  await expect(itemPane(page).getByLabel("Title", { exact: true })).toHaveValue("Rotate the certs");

  // Closing it goes back to the Waiting page, not to the heap's list.
  await closeItem(page);
  await expect(page).toHaveURL(/\/waiting$/);
  await expect(page.getByRole("heading", { name: /^Waiting for me/, level: 1 })).toBeVisible();
  // Focus comes back to the row it was opened from.
  await expect(ca.getByRole("link", { name: "Rotate the certs", exact: true })).toBeFocused();
});

test("a long item title wraps in its row without running over the words after it", async ({ page, heapPath }) => {
  const title = "Rotate the certificates of every internal service before the old root expires in March";
  await noteWithQuestions(page, heapPath, title, [{ kind: "question", text: "Which CA do we use?" }]);
  await page.goto("/waiting");
  const link = page.getByRole("link", { name: title, exact: true });
  await expect(link).toBeVisible();
  // The boxes of the title's words and of the words after it never cross.
  const overlaps = await link.evaluate((element) => {
    const boxes = (range: Range) => [...range.getClientRects()];
    const own = document.createRange();
    own.selectNodeContents(element);
    const after = document.createRange();
    after.setStartAfter(element);
    const last = element.parentElement?.lastChild;
    if (!last) return -1;
    after.setEndAfter(last);
    const mine = boxes(own);
    return boxes(after).filter((b) =>
      mine.some(
        (a) => a.left < b.right - 0.5 && b.left < a.right - 0.5 && a.top < b.bottom - 0.5 && b.top < a.bottom - 0.5,
      ),
    ).length;
  });
  expect(overlaps).toBe(0);
  if (isPhone(page)) expect(Math.round((await link.boundingBox())?.height ?? 0)).toBeGreaterThanOrEqual(44);
});

test("a request is answered with Done or Can't be done, and an answered-first row leaves with a note", async ({
  page,
  heapPath,
}) => {
  const { item } = await noteWithQuestions(page, heapPath, "Rotate the certs", [
    { kind: "request", text: "Put a token in the vault." },
    { kind: "question", text: "Which CA do we use?" },
  ]);
  await page.goto("/waiting");
  await expect(mainRows(page)).toHaveCount(2);

  const request = mainRows(page).filter({ hasText: "Put a token in the vault." });
  const done = request.getByRole("button", { name: "Done", exact: true });
  const cannot = request.getByRole("button", { name: "Can't be done", exact: true });
  if (isPhone(page)) {
    // Half the width each, 44 px tall.
    const [a, b] = [await done.boundingBox(), await cannot.boundingBox()];
    expect(Math.round(a?.height ?? 0)).toBeGreaterThanOrEqual(44);
    expect(Math.abs((a?.width ?? 0) - (b?.width ?? 1))).toBeLessThan(2);
  }

  // Someone replies to the other question meanwhile: sending our reply gets the note, and the row leaves.
  const current = await (await page.request.get(item)).json();
  const second = current.questions[1];
  await patch(page, `${item}/questions/${second.number}`, second.version, {
    reply: { picked: [], comment: "Let's Encrypt" },
  });
  const ca = mainRows(page).filter({ hasText: "Which CA do we use?" });
  await ca.getByLabel("Answer").fill("Sam's pick");
  await ca.getByRole("button", { name: "Reply", exact: true }).click();
  await expect(ca).toHaveCount(0);
  await expect(page.getByRole("alert").filter({ hasText: "Someone else replied" })).toHaveText(
    "Someone else replied to “Which CA do we use?” meanwhile.",
  );

  // The request is closed meanwhile: the item closes under it.
  const fresh = await (await page.request.get(item)).json();
  await patch(page, item, fresh.version, { state: "wont_do" });
  await request.getByLabel("Comment, optional").fill("Done by hand");
  await done.click();
  await expect(request).toHaveCount(0);
  const note = page.getByRole("alert").filter({ hasText: "The item was closed before your reply" });
  await expect(note).toContainText("The item was closed before your reply to “Put a token in the vault.” was sent.");
  await expect(note).toContainText("Your comment: Done by hand");
  await expect(page.getByText("Nothing waits for you.")).toBeVisible();
});

test("an item whose blocker was closed as won't do waits in its row and in the item, and Unblock frees it", async ({
  page,
  heapPath,
}) => {
  // "Ship the feed" waits for "Pick a host", which is closed as won't do; "Write the post" is freed by "Draft it" done.
  const host = await addNote(page, heapPath, "Pick a host");
  const feed = await addNote(page, heapPath, "Ship the feed");
  const draft = await addNote(page, heapPath, "Draft it");
  const post = await addNote(page, heapPath, "Write the post");
  const block = async (item: string, blocker: string) => {
    const [current, by] = [await (await page.request.get(item)).json(), await (await page.request.get(blocker)).json()];
    await patch(page, item, current.version, { state: "blocked", blocked_by_item_id: by.id });
  };
  const close = async (item: string, state: "done" | "wont_do") => {
    const current = await (await page.request.get(item)).json();
    await patch(page, item, current.version, { state });
  };
  await block(feed.item, host.item);
  await block(post.item, draft.item);
  await close(host.item, "wont_do");
  await close(draft.item, "done");
  expect((await (await page.request.get(post.item)).json()).state).toBe("open");

  await page.goto("/waiting");
  await expect(mainRows(page)).toHaveCount(1);
  const waiting = mainRows(page).first();
  await expect(waiting).toContainText("Blocker closed · Ship the feed");
  await expect(waiting).toContainText("Waits for “Pick a host”, closed as won't do");
  await expect(waiting.getByRole("link", { name: "Open Ship the feed" })).toBeVisible();

  // The item says the same in its Waits for you, with Unblock and no Open, as it is open already.
  await waiting.getByRole("link", { name: "Open Ship the feed" }).click();
  const waits = itemPane(page).getByRole("region", { name: "Waits for you" });
  await expect(waits).toContainText("Waits for “Pick a host”, closed as won't do");
  await expect(waits.getByRole("link", { name: "Open Ship the feed" })).toHaveCount(0);
  await closeItem(page);
  await expect(page).toHaveURL(/\/waiting$/);

  // Unblock in the row: it leaves, the item is open, and nothing waits.
  await mainRows(page).first().getByRole("button", { name: "Unblock Ship the feed" }).click();
  await expect(page.getByText("Nothing waits for you.")).toBeVisible();
  await expect(page.getByRole("status").filter({ hasText: "Unblocked" })).toHaveText("Unblocked “Ship the feed”.");
  expect((await (await page.request.get(feed.item)).json()).state).toBe("open");
});

test("a list row says it waits for you until the question is answered", async ({ page, heapPath }) => {
  const { item } = await noteWithQuestions(page, heapPath, "Rotate the certs", [
    { kind: "question", text: "Which CA do we use?" },
  ]);
  await addNote(page, heapPath, "Write the notes");
  await page.reload();

  // The row's link says it waits, so its name is no longer the bare title.
  const waiting = page.getByRole("listitem").filter({ hasText: "Rotate the certs" });
  await expect(waiting.getByRole("link", { name: /waits for you/ })).toBeVisible();
  await expect(row(page, "Write the notes").getByRole("link", { name: /waits for you/ })).toHaveCount(0);
  if (isPhone(page)) {
    // A dot before the title; the words are for a screen reader only.
    await expect(waiting.getByText("waits for you", { exact: true })).toBeHidden();
  } else {
    await expect(waiting.getByText("waits for you", { exact: true })).toBeVisible();
  }

  await waiting.getByRole("link", { name: /^Rotate the certs/ }).click();
  await expect(itemPane(page).getByLabel("Title", { exact: true })).toHaveValue("Rotate the certs");
  const section = itemPane(page).getByRole("group", { name: "Open questions", exact: true });
  await section.getByLabel("Answer").fill("Let's Encrypt");
  await section.getByRole("button", { name: "Reply", exact: true }).click();
  await expect(section).toHaveCount(0);
  await expect(row(page, "Rotate the certs")).toBeVisible();
  expect((await (await page.request.get(item)).json()).waits_for_you).toBe(false);
});

test("the count follows questions asked elsewhere every 30 s, on a list and on a page without one", async ({
  page,
  heapPath,
}) => {
  // A faked clock, so 30 s pass at once; installed before the page loads, so the app's timers use it.
  await page.clock.install();
  await page.reload();
  await expect(waitingEntry(page)).toHaveAccessibleName(/^Waiting( for me)?$/);

  // On the list: a question asked through the API, as an agent would, reaches the row and the count on the next poll,
  // with no reload, focus or write of the person's own.
  await noteWithQuestions(page, heapPath, "Rotate the certs", [{ kind: "question", text: "Which CA?" }]);
  await page.clock.fastForward(30_000);
  await expect(
    page
      .getByRole("listitem")
      .filter({ hasText: "Rotate the certs" })
      .getByRole("link", { name: /waits for you/ }),
  ).toBeVisible();
  await expect(waitingEntry(page)).toHaveAccessibleName(/ 1$/);

  // On a page without the ranked list, the count still follows.
  await page.goto(`${heapPath}/closed`);
  await expect(waitingEntry(page)).toHaveAccessibleName(/ 1$/);
  await noteWithQuestions(page, heapPath, "Plan the launch", [{ kind: "question", text: "Which date?" }]);
  await page.clock.fastForward(30_000);
  await expect(waitingEntry(page)).toHaveAccessibleName(/ 2$/);
});

test("the phone's tabs are Open, Waiting, Add, Agents and More, with Closed and Settings in More", async ({ page }) => {
  test.skip(!isPhone(page), "Tabs are the phone's.");
  const tabs = page.getByRole("navigation", { name: "Heap views" });
  const names = await tabs
    .locator("a, button")
    .evaluateAll((all) =>
      all.map((element) => element.getAttribute("aria-label") ?? (element as HTMLElement).innerText.trim()),
    );
  expect(names).toEqual(["Open", "Waiting", "Add item", "Agents", "More"]);
  await expect(tabs.getByRole("link", { name: "Settings" })).toHaveCount(0);

  await tabs.getByRole("button", { name: "More" }).click();
  const more = page.getByRole("navigation", { name: "More" });
  const links = await more.getByRole("link").allTextContents();
  expect(links[0]).toBe("Closed");
  expect(links[1]).toBe("Settings");
  expect(links[2]).toBe("Activity");
  await more.getByRole("link", { name: "Settings" }).click();
  await expect(page).toHaveURL(/\/settings/);
  // More shows as the page's tab.
  await expect(tabs.getByRole("button", { name: "More" })).toHaveAttribute("aria-current", "true");
});

test("on the Waiting page the shell keeps the heap opened last, and marks no view", async ({ page, heapPath }) => {
  const other = await newHeap(page, teamIn(heapPath), "Launch");
  await page.goto(other);
  await expect(page.getByRole("button", { name: /^Switch heap: Launch/ })).toBeVisible();
  await waitingEntry(page).click();
  await expect(page.getByRole("heading", { name: "Waiting for me", level: 1 })).toBeVisible();
  expect(waitingPath(page).endsWith("/waiting")).toBe(true);

  // The switcher shows it, the views link to it, and none of them is current.
  await expect(page.getByRole("button", { name: /^Switch heap: Launch/ })).toBeVisible();
  const views = page.getByRole("navigation", { name: "Heap views" });
  const open = views.getByRole("link", { name: "Open", exact: true });
  await expect(open).toHaveAttribute("href", new RegExp(`${other}$`));
  await expect(open).not.toHaveAttribute("aria-current", "page");
  await expect(page.getByRole("link", { name: /^Agents/ })).not.toHaveAttribute("aria-current", "page");
  await expect(waitingEntry(page)).toHaveAttribute("aria-current", "page");

  // On a phone Add adds to that heap.
  if (isPhone(page)) {
    await views.getByRole("button", { name: "Add item" }).click();
    await expect(page.getByRole("dialog", { name: /^Add an item to Launch/ })).toBeVisible();
  }
});

test("the navigation entry has the width's form: with the count on the right, or badged under its label", async ({
  page,
  heapPath,
}) => {
  const width = page.viewportSize()?.width ?? 0;
  // No count at zero; the entry stays.
  await expect(waitingEntry(page)).toBeVisible();
  await expect(waitingEntry(page)).toHaveAccessibleName(/^Waiting( for me)?$/);
  if (width >= 640) {
    // Above the heap switcher.
    const wait = await waitingEntry(page).boundingBox();
    const heap = await page.getByRole("button", { name: /^Switch heap/ }).boundingBox();
    expect((wait?.y ?? 0) + (wait?.height ?? 0)).toBeLessThanOrEqual(heap?.y ?? 0);
  }

  await noteWithQuestions(page, heapPath, "Rotate the certs", [{ kind: "question", text: "Which CA?" }]);
  await page.reload();
  if (width >= 1024) await expect(waitingEntry(page)).toHaveAccessibleName(/^Waiting for me 1$/);
  else await expect(waitingEntry(page)).toHaveAccessibleName(/^Waiting 1$/);
});

// What the golden-path tests share: a fresh heap per test, and ways to find and add items as a user would.
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { expect, type Locator, type Page } from "@playwright/test";

import { test as base } from "../../../web/shared/e2e/csp";
import { freePorts, Site } from "../../../web/shared/e2e/site";

/** What `grove upheap serve` lets its one person in with. */
const OWNER_TOKEN = "uph_e2e-owner-token";

/** What the API asks of a request that writes, so that no other site can make one. */
export const headers = { "x-csrf-protection": "1" };

type Size = "S" | "M" | "L" | "XL";

class Upheap extends Site<"upheap"> {
  protected override get env() {
    // The token stands in for the Keychain's.
    return { ...super.env, USER: "ada", GROVE_UPHEAP_TOKEN: OWNER_TOKEN };
  }

  protected prepare() {
    mkdirSync(join(this.home, "Tasks"));
    this.grove(["init", "Tasks"]);
    this.write(
      ".config/typed-graph/config.toml",
      `[upheap]\ngraph = "~/Tasks"\nfolder = "Personal"\nport = ${this.ports.upheap}\n`,
    );
  }
}

export const test = base.extend<{ heapPath: string; server: string }>({
  /**
   * A server of the test's own, on a graph and a home of its own (`Upheap`), so the one person the server has
   * is the test's alone: pages that list everything of theirs (All items, Waiting for me, Agents) see only this test's
   * data, and tests run in parallel.
   */
  server: [
    // eslint-disable-next-line no-empty-pattern -- Playwright reads the fixtures a function uses from its first parameter.
    async ({}, use) => new Upheap(await freePorts("upheap")).serve((site) => use(site.baseURL("upheap"))),
    { auto: true, timeout: 120_000 },
  ],
  baseURL: async ({ server }, use) => {
    await use(server);
  },
  /**
   * The emulated tablet and phone report a touch point but have no on-screen keyboard. On a touch device React Aria
   * keeps a dialog or popover clipped away until the keyboard its text field may open has opened, and with none to
   * come it waits its whole timeout (600 ms), so the first click into each overlay found only `<body>` and backed off.
   * No touch point tells it there is no keyboard to wait for. Nothing else reads it: React Aria's iPad check wants more
   * than one, the app goes by `(pointer: coarse)`, and touch events come from `hasTouch`.
   */
  context: async ({ context }, use) => {
    await context.addInitScript(() => Object.defineProperty(Navigator.prototype, "maxTouchPoints", { get: () => 0 }));
    await use(context);
  },
  /**
   * Signs the page in as the server's one person, and opens a heap of the test's own, made through the API in their
   * personal team: the server has one account, so tests share it and isolate by heap. So tests can run in parallel.
   * Automatic, so a test that doesn't need the heap's path gets its heap too.
   */
  heapPath: [
    async ({ page }, use) => {
      const team = await signInAsOwner(page);
      const { path: heapPath } = await makeHeap(page, team, `e2e ${crypto.randomUUID().slice(0, 8)}`);
      await page.goto(`.${heapPath}`);
      await expect(page).toHaveURL(HEAP_URL);
      // A send is refused in a heap outside the account's agent heaps, so the test's own heap is among them.
      await addToAgentHeaps(page, heapPath);
      await use(heapPath);
    },
    { auto: true },
  ],
});

export { expect } from "@playwright/test";

/** A heap's address: `/teams/{team}/heaps/{heap}`. */
export const HEAP_URL = /\/teams\/[^/]+\/heaps\/[^/]+$/;

/**
 * Signs the page in as the server's one person, the way `grove upheap open` does: asks for a sign-in code with the
 * token and spends it, which sets the session cookie. Returns their personal team's slug.
 */
export async function signInAsOwner(page: Page): Promise<string> {
  const asked = await page.request.post("/api/v1/local/sign-in-codes", {
    headers: { authorization: `Bearer ${OWNER_TOKEN}` },
  });
  expect(asked.status()).toBe(200);
  const { code } = await asked.json();
  const spent = await page.request.get(`/local/sign-in?code=${code}`);
  expect(spent.ok()).toBe(true);
  const me = await page.request.get("/api/v1/me");
  expect(me.status()).toBe(200);
  const body: { teams: { slug: string; personal: boolean }[] } = await me.json();
  const team = body.teams.find((candidate) => candidate.personal);
  if (!team) throw new Error("the owner has no personal team");
  return team.slug;
}

/**
 * Makes what `data` says with a POST to `url` in the API, which must answer that it was made, and returns the answer.
 * With `run`, an agent makes it in that run.
 */
export async function create(page: Page, url: string, data: object, run?: string) {
  const made = await page.request.post(url, { headers: run ? { ...headers, "upheap-run": run } : headers, data });
  expect(made.status(), `POST ${url}`).toBe(201);
  return made.json();
}

type Made = { id: string; slug: string; path: string; version: number };

/** Makes a heap in `team` through the API, under the heap `parent_id` if given, and returns it with its path. */
export async function makeHeap(
  page: Page,
  team: string,
  name: string,
  fields: { parent_id?: string; origin_id?: string } = {},
): Promise<Made> {
  const { id, slug, version } = await create(page, `/api/v1/teams/${team}/heaps`, { name, ...fields });
  return { id, slug, version, path: `/teams/${team}/heaps/${slug}` };
}

/** The team in the path of a page of its own or of a heap's. */
export function teamIn(path: string): string {
  const team = /\/teams\/([^/]+)/.exec(path)?.[1];
  if (!team) throw new Error(`not in a team: ${path}`);
  return team;
}

/**
 * The list row of the item titled `title`. The row's link is named by the title and then what a screen reader hears
 * after it (", task", ", blocked", ", with an agent"), so those may follow.
 */
export const row = (page: Page, title: string): Locator =>
  page.getByRole("listitem").filter({ has: page.getByRole("link", { name: rowLinkName(title) }) });

/** The name of a row's link: the title, then what a screen reader hears after it, which Chrome starts with a space. */
const rowLinkName = (title: string) => new RegExp(`^${escapeRegExp(title)}(\\s*, .+)?$`);

/** The open item: a pane beside the list, a panel over it or a sheet, by the width. */
export const itemPane = (page: Page): Locator => page.getByRole("region", { name: "Item", exact: true });

/** Opens the item titled `title` from its row. */
export async function openItem(page: Page, title: string) {
  await row(page, title)
    .getByRole("link", { name: rowLinkName(title) })
    .click();
  await expect(itemPane(page).getByLabel("Title", { exact: true })).toHaveValue(title);
}

/** Opens the open item's History, which starts collapsed, and returns its region. */
export async function openHistory(page: Page): Promise<Locator> {
  const history = itemPane(page).getByRole("region", { name: "History", exact: true });
  await history.locator("summary", { hasText: "History" }).click();
  await expect(history.locator("details")).toHaveAttribute("open");
  return history;
}

/** Makes the open item, a note, a task through its More menu, answering the question that asks. */
export async function makeTask(page: Page, title: string) {
  await moreEntry(page, await openMore(page), "Make it a task…").click();
  await page
    .getByRole("alertdialog", { name: `Make “${title}” a task?` })
    .getByRole("button", { name: "Make it a task" })
    .click();
  await expect(itemPane(page).getByRole("region", { name: "Steps" })).toBeVisible();
}

/** Closes the open item with its ✕. */
export async function closeItem(page: Page) {
  await itemPane(page).getByRole("button", { name: "Close", exact: true }).click();
  await expect(itemPane(page)).toHaveCount(0);
}

/** The item's field `name` (Need, Effort, Impact, Due, Date or Tags) as a button holding its value. */
export const fieldButton = (page: Page, name: string): Locator =>
  itemPane(page).getByRole("button", { name: new RegExp(`^${name}: `) });

/**
 * Opens the editor of the open item's field `name`: a popover under its value on a tablet or wide screen, a sheet on a
 * phone, both a dialog named for the field. Returns it.
 */
export async function field(page: Page, name: string): Promise<Locator> {
  // The fields show once the item has loaded.
  await expect(itemPane(page).getByLabel("Title", { exact: true })).toBeVisible();
  await fieldButton(page, name).click();
  const editor = page.getByRole("dialog", { name, exact: true });
  await expect(editor).toBeVisible();
  return editor;
}

/** Closes the popover or sheet a field opened, if one is still open. */
export async function closeField(page: Page) {
  const editor = page.getByRole("dialog").filter({ has: page.getByRole("heading") });
  if ((await editor.count()) > 0) {
    await editor.getByRole("button", { name: "Close", exact: true }).click();
    await expect(editor).toHaveCount(0);
  }
}

/**
 * Picks `option` in the item's radio group `group`: a size, a need, a due choice. Returns the
 * editor it was picked in, which closes itself once a choice is the whole job.
 */
export async function pick(page: Page, group: string, option: string): Promise<Locator> {
  const editor = await field(page, group);
  await editor
    .getByRole("radiogroup", { name: group, exact: true })
    .getByRole("radio", { name: option, exact: true })
    .click();
  return editor;
}

/**
 * Replaces the text of a Markdown editor. Playwright's `fill` selects the text through the DOM, which CodeMirror's
 * Android input handling (the phone project's user agent) overrides with its own selection, so the new text would land
 * after the old; selecting all with the editor's own key first makes both agree.
 */
export async function fillEditor(field: Locator, text: string) {
  await field.press("ControlOrMeta+a");
  await field.fill(text);
}

/**
 * Opens the open item's context for editing: Edit (or Add) swaps the text for the editor in place on a tablet or wide
 * screen, and opens a sheet on a phone. Returns the editor.
 */
export async function editContext(page: Page): Promise<Locator> {
  await expect(itemPane(page).getByLabel("Title", { exact: true })).toBeVisible();
  await itemPane(page)
    .getByRole("button", { name: /^(Edit|Add) context$/ })
    .click();
  const scope = isPhone(page) ? page.getByRole("dialog", { name: "Context", exact: true }) : itemPane(page);
  const area = scope.getByRole("textbox", { name: "Context", exact: true });
  await expect(area).toBeFocused();
  return area;
}

/**
 * Saves the context `editContext` opened and waits for the text to show: Save, in the pane or in the phone's sheet,
 * which puts the text back. The rendered text is what only the server's answer has.
 */
export async function saveContext(page: Page, text: string) {
  const scope = isPhone(page) ? page.getByRole("dialog", { name: "Context", exact: true }) : itemPane(page);
  await scope.getByRole("button", { name: "Save", exact: true }).click();
  // Once the save landed, the form goes and focus returns. The text alone is in the form before that, and what a test
  // did meanwhile would lose the focus.
  await expect(itemPane(page).getByRole("button", { name: "Edit context", exact: true })).toBeFocused();
  await expect(itemPane(page).getByRole("region", { name: "Context", exact: true })).toContainText(text);
}

/** Opens the item pane's ⋯ and returns the menu on a tablet or wide screen, the sheet on a phone. */
export async function openMore(page: Page): Promise<Locator> {
  await itemPane(page)
    .getByRole("group", { name: "State", exact: true })
    .getByRole("button", { name: "More", exact: true })
    .click();
  const more = isPhone(page)
    ? page.getByRole("dialog", { name: "More", exact: true })
    : page.getByRole("menu", { name: "More" });
  await expect(more).toBeVisible();
  return more;
}

/** An entry of the ⋯ opened by `openMore`: a menu item on a tablet or wide screen, a button in the sheet on a phone. */
export const moreEntry = (page: Page, more: Locator, name: string): Locator =>
  isPhone(page) ? more.getByRole("button", { name, exact: true }) : more.getByRole("menuitem", { name, exact: true });

/**
 * Presses the item pane's state button `label`: the main button (`from` "main": Start, Done, Unblock, Reopen) or an
 * entry of ⋯ (`from` "more": Block, Done, Won't do, Back to open). The caller says which, as which one the item offers
 * isn't something to look up once and hope.
 */
export async function changeState(page: Page, label: string, from: "main" | "more") {
  if (from === "main") {
    await itemPane(page)
      .getByRole("group", { name: "State", exact: true })
      .getByRole("button", { name: label, exact: true })
      .click();
    return;
  }
  await moreEntry(page, await openMore(page), label).click();
}

/** Expects the rows of the open list to show these titles, in this order. */
export async function expectOrder(page: Page, titles: string[]) {
  await expect(page.locator("main [data-row-link]")).toHaveText(
    titles.map((title) => new RegExp(`^${escapeRegExp(title)}(,|$)`)),
  );
}

const escapeRegExp = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Drags from `at` (the middle by default) across the width of `target` by `dx`, `dy`, in steps, as a finger would. */
export async function drag(page: Page, target: Locator, dx: number, dy: number, at = 0.5) {
  // Waits until it's still, as the phone's sheet slides up as it opens.
  await target.click({ trial: true, position: { x: ((await target.boundingBox())?.width ?? 0) * at, y: 8 } });
  const box = await target.boundingBox();
  if (!box) throw new Error("Nothing to drag");
  const x = box.x + box.width * at;
  const y = box.y + box.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx, y + dy, { steps: 12 });
  await page.mouse.up();
}

/**
 * Marks an open item done from its list row: a swipe right on a touch screen, the row's Done button with a mouse
 * (ux.md, The list).
 */
export async function markDoneFromList(page: Page, title: string, from: Locator = row(page, title)) {
  const touch = await page.evaluate(() => window.matchMedia("(pointer: coarse)").matches);
  if (touch) {
    // From the left of the row, clear of an item panel over its right. A row that was swiped and sprang back (the
    // question to take an item back from an agent was cancelled) isn't under the finger until it is still.
    await expect
      .poll(() =>
        from.locator('[class~="group/row"]').evaluate((el) => new DOMMatrix(getComputedStyle(el).transform).m41),
      )
      .toBeLessThan(1);
    await drag(page, from, 200, 0, 0.2);
  } else {
    await from.getByRole("button", { name: `Mark ${title} done` }).click();
  }
}

/** A need as the Add dialog and the item pane name it. */
export type Need = "Idea" | "Nice to have" | "Expected" | "Critical";

/** The Add dialog, open over the page. Its name goes on with the heap the item goes into. */
export const addDialog = (page: Page): Locator => page.getByRole("dialog", { name: /^Add an item to / });

/** Whether the page is as wide as a phone, where the Add dialog is a sheet of chips. */
export const isPhone = (page: Page) => (page.viewportSize()?.width ?? 0) < 640;

/**
 * Picks `size` for the Add dialog's `field`: among its buttons, or on a phone from the sheet its chip opens. Picking
 * the size it has clears it.
 */
export async function pickSize(page: Page, field: "Effort" | "Impact", size: Size) {
  const dialog = addDialog(page);
  if (isPhone(page)) {
    await dialog.getByRole("button", { name: new RegExp(`^${field} `) }).click();
    const sheet = page.getByRole("dialog", { name: field, exact: true });
    await sheet.getByRole("radio", { name: size, exact: true }).click();
    await expect(sheet).toHaveCount(0);
  } else {
    await dialog.getByRole("radiogroup", { name: field }).getByRole("radio", { name: size, exact: true }).click();
  }
}

/** Expects the Add dialog's `field` to have `size`, or with `null` no size. */
export async function expectSize(page: Page, field: "Effort" | "Impact", size: Size | null) {
  const dialog = addDialog(page);
  if (isPhone(page)) {
    await expect(dialog.getByRole("button", { name: `${field} ${size ?? "not set"}`, exact: true })).toBeVisible();
  } else if (size) {
    await expect(
      dialog.getByRole("radiogroup", { name: field }).getByRole("radio", { name: size, exact: true }),
    ).toBeChecked();
  } else {
    await expect(dialog.getByRole("radiogroup", { name: field }).getByRole("radio", { checked: true })).toHaveCount(0);
  }
}

/**
 * Adds an item through the Add dialog, as expected unless `need` says otherwise. With `listed`, the default, the page
 * is the open list, and the new row shows there. Add another must be off, as it is unless a test ticks it.
 */
export async function addItem(
  page: Page,
  title: string,
  fields: { need?: Need; effort?: Size; impact?: Size } = {},
  { listed = true }: { listed?: boolean } = {},
) {
  await page.getByRole("button", { name: "Add item", exact: true }).click();
  const dialog = addDialog(page);
  await dialog.getByLabel("Title").fill(title);
  await dialog
    .getByRole("radiogroup", { name: "Need" })
    .getByRole("radio", { name: fields.need ?? "Expected", exact: true })
    .click();
  if (fields.effort) await pickSize(page, "Effort", fields.effort);
  if (fields.impact) await pickSize(page, "Impact", fields.impact);
  await dialog.getByLabel("Title").press("Enter");
  await expect(dialog).toHaveCount(0);
  if (listed) await expect(row(page, title)).toBeVisible();
}

/** Expects the page to be no wider than the screen: nothing on it makes it scroll sideways. */
export async function expectFitsWidth(page: Page, name: string) {
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow, `${name} scrolls sideways`).toBeLessThanOrEqual(0);
}

/** A page the app's navigation leads to. Context, Tags and Ranking are tabs of the heap's Settings. */
export type AppPage = "Open" | "Closed" | "Activity" | "Settings" | "Context" | "Tags" | "Ranking" | "Account";

/**
 * Goes to one of the app's pages through its navigation, wherever the layout puts it: the sidebar on a wide screen,
 * the rail on a tablet, and on a phone the bottom tabs or their More menu. Context, Tags and Ranking go through
 * Settings.
 */
export async function goTo(page: Page, name: AppPage) {
  // `isVisible` doesn't wait, and right after `page.goto` the navigation may not have rendered yet, which would take
  // the phone's More path on any width. So wait first for one of the controls the choice depends on to show.
  const more = page.getByRole("navigation", { name: "Heap views" }).getByRole("button", { name: "More" });
  if (name === "Context" || name === "Tags" || name === "Ranking") {
    const tab = page.getByRole("navigation", { name: "Settings" }).getByRole("link", { name, exact: true });
    const settings = page.getByRole("link", { name: "Settings", exact: true });
    await expect(tab.or(settings).or(more).filter({ visible: true }).first()).toBeVisible();
    if (!(await tab.isVisible())) await goTo(page, "Settings");
    await tab.click();
    return;
  }
  const link = page.getByRole("link", { name, exact: true });
  await expect(link.or(more).filter({ visible: true }).first()).toBeVisible();
  if (await link.isVisible()) {
    await link.click();
  } else {
    await openTabsMore(page);
    // A row may carry a note after its name, such as the account's username.
    await page
      .getByRole("navigation", { name: "More" })
      .getByRole("link", { name: new RegExp(`^${name}( |$)`) })
      .click();
  }
}

/** Opens More from the phone's tabs. */
async function openTabsMore(page: Page) {
  await page.getByRole("navigation", { name: "Heap views" }).getByRole("button", { name: "More" }).click();
}

/** Signs out from the Account page, reached through the navigation at any width. */
export async function signOut(page: Page) {
  await goTo(page, "Account");
  await page.getByRole("main").getByRole("button", { name: "Sign out", exact: true }).click();
}

/** The calendar day `days` from today, in the browser's timezone (UTC, as the config sets it). */
export const dayFromToday = (days: number) => new Date(Date.now() + days * 86_400_000).toISOString().slice(0, 10);

/**
 * Adds heaps named `names` to the team of the heap on screen, through the API, and returns to that heap, reloaded so
 * the switcher lists them.
 */
export async function addHeaps(page: Page, names: string[]) {
  const start = new URL(page.url()).pathname;
  const team = teamIn(page.url());
  for (const name of names) await makeHeap(page, team, name);
  await page.goto(start);
  await expect(page).toHaveURL(HEAP_URL);
}

/**
 * Makes a heap called `name` under the root heap of the team the page is on, among the account's agent heaps, opens it
 * and returns its path. For tests that rename or archive the heap, which the team's root heap can't be.
 */
export async function openChildHeap(page: Page, name = "Work") {
  const { path } = await makeHeap(page, teamIn(page.url()), name);
  await addToAgentHeaps(page, path);
  await page.goto(path);
  await expect(page).toHaveURL(HEAP_URL);
  return path;
}

/** Creates a team from the Teams page and waits for its page. */
export async function createTeam(page: Page, name: string, linkName?: string) {
  await page.goto("/teams");
  await page.getByRole("button", { name: "+ Create team" }).click();
  await page.getByLabel("Name", { exact: true }).fill(name);
  if (linkName) await page.getByLabel("Link name").fill(linkName);
  await page.getByRole("button", { name: "Create", exact: true }).click();
  await expect(page.getByRole("heading", { name, level: 1 })).toBeVisible();
}

/** In the heap at `path`, makes the heap tag `name` through the item's Tags field and puts it on a new item `title`. */
export async function heapTagOnNewItem(page: Page, path: string, title: string, name: string) {
  await page.goto(path);
  await addItem(page, title);
  await openItem(page, title);
  await fieldButton(page, "Tags").click();
  await itemPane(page).getByRole("combobox", { name: "Add a tag" }).fill(name);
  await page.getByRole("option", { name: `Create heap tag “${name}”` }).click();
  await expect(itemPane(page).getByRole("button", { name: `Remove tag ${name}` })).toBeVisible();
  await closeItem(page);
}

/** Adds the heap to the account's agent heaps, so a claim that names it finds the turns the account sent there. */
async function addToAgentHeaps(page: Page, heapPath: string) {
  const added = await page.request.put(`/api/v1${heapPath}/agent`, { headers });
  expect(added.status()).toBe(200);
}

type Note = { key: string; id: string; version: number; item: string };

/**
 * Adds a note to the heap at `heapPath` through the API, as expected unless `fields` says otherwise. Returns it, with
 * its address in the API as `item`.
 */
export async function addNote(page: Page, heapPath: string, title: string, fields: object = {}): Promise<Note> {
  const items = `/api/v1${heapPath}/items`;
  const { key, id, version } = await create(page, items, { title, need: "expected", ...fields });
  return { key, id, version, item: `${items}/${key}` };
}

/** Adds a note as `addNote` does, and with `sendToAgent` sends it to an agent with a line. */
export async function seed(page: Page, heapPath: string, title: string, sendToAgent = false) {
  const note = await addNote(page, heapPath, title);
  if (sendToAgent) await create(page, `${note.item}/turn`, { reach: "one", line: "Use the new CA." });
  return note;
}

/** Opens the item with `key` by its address, over the list, and waits for it to show. */
export async function openByKey(page: Page, heapPath: string, key: string, title: string) {
  await page.goto(`${heapPath}/items/${key}`);
  await expect(itemPane(page).getByLabel("Title", { exact: true })).toHaveValue(title);
}

/** Archives the heap through the API, and shows the page as it is then. */
export async function archiveAndReload(page: Page, heapPath: string) {
  const archived = await page.request.post(`/api/v1${heapPath}/archive`, { headers });
  expect(archived.ok()).toBe(true);
  await page.reload();
}

/** Makes the new note at `item` in the API a defined task. */
export async function defineTask(page: Page, item: string, steps: string[] = []) {
  const { version } = await (await page.request.get(item)).json();
  await patch(page, item, version, { kind: "task" });
  for (const title of steps) await create(page, `${item}/steps`, { title });
  const current = await (await page.request.get(item)).json();
  await patch(page, item, current.version, { stage: "defined" });
}

/** Claims the next item of the heap for an agent, as a loop would, and returns the run's ID. */
export async function claimRun(page: Page, heapPath: string, agent?: string): Promise<string> {
  const { run } = await create(page, "/api/v1/work/runs", { heaps: [refOf(heapPath)], agent });
  return run.id;
}

/** Sends the item at `item` in the API to an agent, one step, and claims it. Returns the run's ID. */
export async function sendAndClaim(page: Page, heapPath: string, item: string) {
  await create(page, `${item}/turn`, { reach: "one" });
  return claimRun(page, heapPath);
}

/** What a question or a request is asked with. */
export type QuestionSeed = {
  kind: "question" | "request";
  text: string;
  details?: string;
  choices?: string[];
  many?: boolean;
  step?: number;
};

/**
 * Adds a note with these questions in order, as an agent would ask them. As a `task` it has one step, "Pick the CA".
 */
export async function noteWithQuestions(
  page: Page,
  heapPath: string,
  title: string,
  questions: QuestionSeed[],
  { task = false, ...fields }: { task?: boolean; need?: string; description?: string } = {},
) {
  const note = await addNote(page, heapPath, title, fields);
  if (task) {
    await patch(page, note.item, note.version, { kind: "task" });
    await create(page, `${note.item}/steps`, { title: "Pick the CA" });
  }
  for (const question of questions) await create(page, `${note.item}/questions`, question);
  return note;
}

/** The navigation entry: "Waiting for me" on a wide screen, "Waiting" on a tablet and a phone, then its count. */
export const waitingEntry = (page: Page) => page.getByRole("link", { name: /^Waiting( for me)?( \d+)?$/ });

/** Opens Waiting for me, which has `count` rows, on what the server has now, and waits for its heading. */
export async function openWaiting(page: Page, count: number) {
  // From the heap's list: an item's sheet on a phone covers the navigation.
  await page.goto(page.url().replace(/\/items\/.*$/, ""));
  await waitingEntry(page).click();
  await expect(page.getByRole("heading", { name: `Waiting for me · ${count}`, level: 1 })).toBeVisible();
}

/** The rows of the page. */
export const mainRows = (page: Page) => page.getByRole("main").getByRole("listitem");

/** The agent chip in the status line, and Who has it, which it opens. */
export const agentChip = (page: Page): Locator => itemPane(page).getByRole("button", { name: /^Who has it: / });
export const whoHasIt = (page: Page): Locator => page.getByRole("dialog", { name: "Who has it", exact: true });

/** The toast or the live line that says `text`. */
export const statusWith = (page: Page, text: string) => page.getByRole("status").filter({ hasText: text });

/** Expects a control to be at least 44 px tall, rounded: layout can land one a hair short, such as 43.99997. */
export async function expectTouchSize(control: Locator) {
  const box = await control.boundingBox();
  expect(Math.round(box?.height ?? 0)).toBeGreaterThanOrEqual(44);
}

/** Opens the heap switcher from whichever button the width shows, and returns its panel. */
export async function openSwitcher(page: Page) {
  await page.getByRole("button", { name: /^Switch heap/ }).click();
  const heaps = page.getByRole("dialog", { name: "Heaps" });
  await expect(heaps).toBeVisible();
  return heaps;
}

/** Opens the Filters panel: Filters on a tablet or wide screen, Filters & sort on a phone. */
export async function openFilters(page: Page) {
  await page.getByRole("button", { name: /^Filters/ }).click();
  const panel = page.getByRole("dialog", { name: isPhone(page) ? "Filters & sort" : "Filters" });
  await expect(panel).toBeVisible();
  return panel;
}

/** Filters the list to `option` of the Filters panel's `group`. */
export async function filterBy(page: Page, group: string, option: string) {
  const filters = await openFilters(page);
  await filters.getByRole("group", { name: group }).getByRole("button", { name: option, exact: true }).click();
  await filters.getByRole("button", { name: "Close" }).click();
  await expect(filters).toHaveCount(0);
}

/** On a team's page, adds the heap `name`. */
export async function addHeapOnTeamPage(page: Page, name: string) {
  await page.getByRole("button", { name: "+ New heap" }).click();
  await page.getByLabel("New heap name").fill(name);
  await page.getByRole("button", { name: "Add heap" }).click();
}

/** Makes a team "Acme", with a link name of its own, through the API, and returns the link name. */
export async function makeAcme(page: Page): Promise<string> {
  const { slug } = await create(page, "/api/v1/teams", { name: "Acme", slug: `t-${crypto.randomUUID().slice(0, 8)}` });
  return slug;
}

/** Expects the link name typed in `link` to be taken: the error is under it, it has the focus, and typing clears it. */
export async function expectTaken(link: Locator) {
  await expect(link).toHaveAttribute("aria-invalid", "true");
  await expect(link).toHaveAccessibleDescription("That's taken. Pick another.");
  await expect(link).toBeFocused();
  await link.press("End");
  await link.pressSequentially("-2");
  await expect(link).not.toHaveAttribute("aria-invalid");
}

/** `team/heap`, as the queue names a heap. */
export const refOf = (heapPath: string) =>
  heapPath
    .split("/")
    .filter((part) => part !== "" && part !== "teams" && part !== "heaps")
    .join("/");

/** Changes what is at `url` in the API, from `version`, and returns the answer. */
export async function patch(page: Page, url: string, version: number, data: object) {
  const done = await page.request.patch(url, { headers: { ...headers, "if-match": `"${version}"` }, data });
  expect(done.status()).toBe(200);
  return done.json();
}

/** Goes to the Agents page through its navigation entry, after a reload so what is read is the server's. */
export async function openAgents(page: Page) {
  await page.reload();
  await page.getByRole("link", { name: "Agents", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Agents", level: 1 })).toBeVisible();
}

/** Adds the items "Item 01" to "Item 40", so that the list scrolls. Each is a write of its own, which takes a while. */
export async function seedLongList(page: Page, heapPath: string) {
  test.slow();
  for (let i = 1; i <= 40; i++) await seed(page, heapPath, `Item ${String(i).padStart(2, "0")}`);
}

/** How far the page is scrolled. */
export const scrollY = (page: Page) => page.evaluate(() => window.scrollY);

/** Scrolls the long list of `seedLongList` to "Item 30", and returns how far that is. */
export async function scrollToItem30(page: Page) {
  await row(page, "Item 30")
    .locator("[data-row-link]")
    .evaluate((link) => link.scrollIntoView({ block: "center" }));
  const scrolled = await scrollY(page);
  expect(scrolled).toBeGreaterThan(200);
  return scrolled;
}

/** Expects the browser's Back from an item to leave the page `list`, of 40 items added to the heap, where it was. */
export async function expectBackKeepsScroll(page: Page, heapPath: string, list: string) {
  await seedLongList(page, heapPath);
  await page.goto(list);
  const opened = await scrollToItem30(page);
  await openItem(page, "Item 30");
  await expect.poll(() => scrollY(page)).toBe(opened);
  await page.evaluate(() => window.scrollBy(0, -100));
  await expect.poll(() => scrollY(page)).toBe(opened - 100);
  await page.goBack();
  await expect(itemPane(page)).toHaveCount(0);
  // Beside the item, the list stays where it is now, as ✕ leaves it; on a phone, where the item covers the list, the
  // list goes back to where it was when the item opened.
  await expect.poll(() => scrollY(page)).toBe(isPhone(page) ? opened : opened - 100);

  // Forward opens the item again, and the browser puts the list back where it was when the item was left.
  await page.goForward();
  await expect(itemPane(page).getByLabel("Title", { exact: true })).toHaveValue("Item 30");
  await expect.poll(() => scrollY(page)).toBe(opened - 100);
}

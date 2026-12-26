// What an HTML block's frame must not reach, tried from inside the frame.
import { expect, type Page } from "@playwright/test";

/**
 * Expects the frame of an HTML block to reach nothing: not the page around it, its cookies or the API, no other site
 * and no new page. `open` shows the block on the page; `title` is its frame's, `address` a part of the frame's URL and
 * `api` a path that the page's own server answers. What the probes try is logged, and cleared from `cspViolations`.
 */
export async function expectSandboxed(
  page: Page,
  cspViolations: string[],
  { open, title, address, api }: { open: () => Promise<unknown>; title: string; address: string; api: string },
) {
  const probe = async (api: string) => {
    const out: string[] = [];
    const note = (name: string, blocked: boolean) => out.push(name + ":" + (blocked ? "blocked" : "LEAK"));
    const attempt = (name: string, fn: () => void) => {
      try {
        fn();
        note(name, false);
      } catch {
        note(name, true);
      }
    };
    attempt("cookie", () => {
      if (!document.cookie) throw new Error("none");
    });
    attempt("storage", () => {
      localStorage.getItem("a");
      sessionStorage.getItem("a");
    });
    attempt("parent", () => window.parent.document);
    const rejects = (promise: Promise<unknown>) =>
      promise.then(
        () => false,
        () => true,
      );
    note("fetch-api", await rejects(fetch(api)));
    note("fetch-net", await rejects(fetch("http://evil.test/x")));
    new Image().src = "http://evil.test/img";
    note("popup", window.open("http://evil.test/pop") === null);
    try {
      if (window.top) window.top.location.href = "http://evil.test/top";
      out.push("top:LEAK");
    } catch {
      out.push("top:blocked");
    }
    const form = document.createElement("form");
    form.action = "http://evil.test/form";
    form.method = "post";
    document.body.append(form);
    form.submit();
    return out;
  };
  let requests = 0;
  await page.route("http://evil.test/**", (route) => {
    requests += 1;
    return route.abort();
  });
  let pages = 0;
  page.context().on("page", () => {
    pages += 1;
  });

  await open();
  const url = page.url();
  await expect(page.frameLocator(`iframe[title="${title}"]`).getByText("Probe")).toBeVisible();
  // The block's scripts don't run, so the probes run from here, in the frame, whatever its policy says.
  const inner = page.frames().find((frame) => frame.url().includes(address));
  expect(await inner?.evaluate(() => origin)).toBe("null");
  const results = await inner?.evaluate(probe, api);
  expect(results).toEqual([
    "cookie:blocked",
    "storage:blocked",
    "parent:blocked",
    "fetch-api:blocked",
    "fetch-net:blocked",
    "popup:blocked",
    "top:blocked",
  ]);
  expect(page.url()).toBe(url);
  // The frame can't navigate itself to another site: the page's frame-src stops it before any request, and Chromium
  // shows an error page in the frame. Navigating is done from here, after the results are read, so they are not lost.
  await inner?.evaluate(() => {
    location.href = "http://evil.test/nav";
  });
  await expect.poll(() => inner?.url()).toBe("chrome-error://chromewebdata/");
  expect(requests).toBe(0);
  expect(pages).toBe(0);
  // The frame's own policy and the page's frame-src logged what the probes tried: that is the test, not a fault.
  expect(cspViolations).not.toHaveLength(0);
  cspViolations.length = 0;
}

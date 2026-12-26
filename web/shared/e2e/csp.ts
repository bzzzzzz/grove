// The base of the tests of a page whose server sends a Content-Security-Policy.
import { expect, test as base, type Page } from "@playwright/test";

export const test = base.extend<{ cspViolations: string[] }>({
  /**
   * The console errors about the server's Content-Security-Policy that the test's pages log, those open now and those
   * opened later. The policy is part of the app, so a test fails if it blocked anything, unless the test provoked it and
   * cleared the list.
   */
  cspViolations: [
    async ({ context }, use) => {
      const violations: string[] = [];
      const collect = (page: Page) =>
        page.on("console", (message) => {
          if (message.type() === "error" && message.text().includes("Content Security Policy")) {
            violations.push(message.text());
          }
        });
      context.pages().forEach(collect);
      context.on("page", collect);
      await use(violations);
      expect(violations).toEqual([]);
    },
    { auto: true },
  ],
});

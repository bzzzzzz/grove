// End-to-end tests of the golden paths (architecture.md, Testing §5), at each width, against `grove upheap serve` with
// the built web app embedded. Each test starts a server of its own (`e2e/fixtures.ts`, `e2e/startServer.mjs`), with one
// person on a graph and a home made fresh for it, whose token the test signs in with.
import { defineConfig } from "@playwright/test";

import { projects } from "./e2e/projects";

export default defineConfig({
  testDir: "e2e",
  globalSetup: "./e2e/globalSetup.ts",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  reporter: process.env.CI ? [["github"], ["html", { open: "never" }]] : "list",
  use: {
    // Due dates are calendar days in the browser's timezone; the tests compute them in UTC too.
    timezoneId: "UTC",
    trace: "retain-on-failure",
  },
  projects,
});

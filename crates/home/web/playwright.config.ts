// Grove's own page in a browser, over the reader and the review it shows, each served by itself as the service does it
// (`e2e/fixtures.ts`). CI runs the desktop project; the others run with `pnpm exec playwright test` on a developer's machine:
// WebKit is what Grove.app and a phone show it in.
import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "e2e",
  globalSetup: "./e2e/globalSetup.ts",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  reporter: process.env.CI ? [["github"], ["html", { open: "never" }]] : "list",
  use: { trace: "retain-on-failure", ignoreHTTPSErrors: true },
  projects: [
    { name: "desktop", use: { ...devices["Desktop Chrome"] } },
    { name: "webkit", use: { ...devices["Desktop Safari"] } },
    { name: "phone", use: { ...devices["iPhone 15"] } },
  ],
});

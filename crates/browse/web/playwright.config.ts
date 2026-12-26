// The reader's golden paths in a browser, against `grove browse serve` with the built web app embedded, over graphs
// made fresh for each worker (`e2e/fixtures.ts`). CI runs the desktop project; the phone one runs with
// `pnpm exec playwright test` on a developer's machine.
import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "e2e",
  globalSetup: "./e2e/globalSetup.ts",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  reporter: process.env.CI ? [["github"], ["html", { open: "never" }]] : "list",
  use: { trace: "retain-on-failure" },
  projects: [
    { name: "desktop", use: { ...devices["Desktop Chrome"] } },
    { name: "phone", use: { ...devices["Pixel 7"] } },
  ],
});

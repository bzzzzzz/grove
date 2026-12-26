// What the apps' Playwright configurations share. CI runs the desktop project; the others run with
// `pnpm exec playwright test` on a developer's machine.
import { fileURLToPath } from "node:url";
import { devices, type PlaywrightTestConfig, type Project } from "@playwright/test";

export const desktop: Project = { name: "desktop", use: { ...devices["Desktop Chrome"] } };
export const phone: Project = { name: "phone", use: { ...devices["Pixel 7"] } };

export const config: PlaywrightTestConfig = {
  testDir: "e2e",
  globalSetup: fileURLToPath(new URL("./globalSetup.ts", import.meta.url)),
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  reporter: process.env.CI ? [["github"], ["html", { open: "never" }]] : "list",
  use: { trace: "retain-on-failure" },
};

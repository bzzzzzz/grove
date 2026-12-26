// End-to-end tests of the golden paths (architecture.md, Testing §5), at each width, against `grove upheap serve` with
// the built web app embedded. Each test starts a server of its own (`e2e/fixtures.ts`), with one person on a graph and a
// home made fresh for it, whose token the test signs in with.
import { defineConfig, devices } from "@playwright/test";

import { config, desktop, phone } from "../../web/shared/e2e/config";

export default defineConfig(config, {
  // Due dates are calendar days in the browser's timezone; the tests compute them in UTC too.
  use: { timezoneId: "UTC" },
  projects: [desktop, { name: "tablet", use: { ...devices["iPad (gen 7)"], browserName: "chromium" } }, phone],
});

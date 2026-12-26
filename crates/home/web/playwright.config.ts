// Grove's own page in a browser, over the reader and the review it shows, each served by itself as the service does it
// (`e2e/fixtures.ts`). WebKit is what Grove.app and a phone show it in.
import { defineConfig, devices } from "@playwright/test";

import { config, desktop } from "../../../web/shared/e2e/config";

export default defineConfig(config, {
  use: { ignoreHTTPSErrors: true },
  projects: [
    desktop,
    { name: "webkit", use: { ...devices["Desktop Safari"] } },
    { name: "phone", use: { ...devices["iPhone 15"] } },
  ],
});

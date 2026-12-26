// The review in a browser, against `grove classify serve` with the built web app embedded, over a graph made fresh for
// each test (`e2e/fixtures.ts`).
import { defineConfig } from "@playwright/test";

import { config, desktop, phone } from "../../../web/shared/e2e/config";

export default defineConfig(config, { projects: [desktop, phone] });

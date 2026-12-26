// The reader's golden paths in a browser, against `grove browse serve` with the built web app embedded, over graphs
// made fresh for each worker (`e2e/fixtures.ts`).
import { defineConfig } from "@playwright/test";

import { config, desktop, phone } from "../../../web/shared/e2e/config";

export default defineConfig(config, { projects: [desktop, phone] });

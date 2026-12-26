// Builds the programs that an app's tests run, unless `bazelisk test //<app>:e2e_test` did and named their `grove` in
// E2E_GROVE. It finds the extensions beside itself.
import { execSync } from "node:child_process";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import type { FullConfig } from "@playwright/test";

const repository = fileURLToPath(new URL("../../..", import.meta.url));

export default function globalSetup({ configFile = "" }: FullConfig) {
  if (process.env.E2E_GROVE) return;
  const app = relative(repository, dirname(configFile));
  execSync(`bazelisk build //${app}:e2e_programs`, { stdio: "inherit" });
  process.env.E2E_GROVE = join(repository, "bazel-bin", app, "e2e_programs/grove");
}

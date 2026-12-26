// Builds the programs that the tests run, unless `bazelisk test //crates/classify/web:e2e_test` did and named them in
// E2E_SERVER_BINARY.
import { execSync } from "node:child_process";

export default function globalSetup() {
  if (process.env.E2E_SERVER_BINARY) return;
  execSync("bazelisk build //crates/classify/web:e2e_programs", { stdio: "inherit" });
}

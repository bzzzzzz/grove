// Builds what the tests' servers run, unless CI built it and named the binary in E2E_SERVER_BINARY: the web apps first,
// as each server embeds its own.
import { execSync } from "node:child_process";

export default function globalSetup() {
  if (process.env.E2E_SERVER_BINARY) return;
  const run = (command: string, cwd: string) => execSync(command, { cwd, stdio: "inherit" });
  for (const app of ["browse", "classify", "home"]) run("npm run build", `../../${app}/web`);
  run("cargo build --locked -q -p grove -p grove-browse -p grove-classify -p grove-home -p grove-remote", "../../..");
}

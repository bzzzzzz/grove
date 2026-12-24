// Builds what the tests' servers run, unless CI built it and named the binary in E2E_SERVER_BINARY: the web app first,
// as `grove-classify` embeds `web/dist`, then `grove-classify` and the `grove` it runs.
import { execSync } from "node:child_process";

export default function globalSetup() {
  if (process.env.E2E_SERVER_BINARY) return;
  const run = (command: string, cwd: string) => execSync(command, { cwd, stdio: "inherit" });
  run("npm run build", ".");
  run("cargo build --locked -q -p grove -p grove-classify", "../../..");
}

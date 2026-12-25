// Starts a server for the suite to run against, on `E2E_PORT`: `grove upheap serve` on a graph of its own, in a home of its own, as the
// service runs it, with the owner's token in the environment where the keychain would hold it. Stays up until Playwright
// stops it, then removes the home.
//
// `E2E_SERVER_BINARY` is the `grove-upheap` binary, and `GROVE_BIN` the `grove` it reads and writes the graph with; both
// default to the debug builds in the workspaces' `target` directories.
import { spawn, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const upheap = fileURLToPath(new URL("../..", import.meta.url));
const server =
  process.env.E2E_SERVER_BINARY ?? resolve(upheap, process.env.CARGO_TARGET_DIR ?? "target", "debug", "grove-upheap");
const grove = process.env.GROVE_BIN ?? resolve(upheap, "..", "target", "debug", "grove");
const port = process.env.E2E_PORT ?? "8139";
const token = process.env.GROVE_UPHEAP_TOKEN;
if (!token) throw new Error("GROVE_UPHEAP_TOKEN is not set: playwright.config.ts gives it");

const home = mkdtempSync(join(tmpdir(), "upheap-e2e-"));
const graph = join(home, "Tasks");
mkdirSync(graph);
const made = spawnSync(grove, ["init", graph], { stdio: "inherit" });
if (made.status !== 0) {
  rmSync(home, { recursive: true, force: true });
  throw new Error(`${grove} init failed: build it with cargo build -p grove at the repository root`);
}
mkdirSync(join(home, ".config/typed-graph"), { recursive: true });
writeFileSync(
  join(home, ".config/typed-graph/config.toml"),
  `[upheap]\ngraph = "~/Tasks"\nfolder = "Personal"\nport = ${port}\n`,
);

const child = spawn(server, ["serve"], {
  stdio: "inherit",
  env: { ...process.env, HOME: home, USER: "ada", GROVE_BIN: grove, GROVE_UPHEAP_TOKEN: token },
});
const stop = () => {
  child.kill("SIGTERM");
};
process.on("SIGTERM", stop);
process.on("SIGINT", stop);
child.on("exit", (code) => {
  rmSync(home, { recursive: true, force: true });
  process.exit(code ?? 1);
});

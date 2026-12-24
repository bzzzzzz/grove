// Asking `grove`, the only thing here that reads a graph.

import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, dirname, join } from "node:path";

/** What is used of a record as `grove` prints it; the whole is `RecordView` in docs/dev/work/model-spec.md. */
export interface RecordView {
  path: string;
  name: string;
  title: string;
  resolved: { name: string };
  origin?: { unconfirmed?: string[] };
  /** The folder it is in, then the other records it is under. */
  parent?: unknown[];
  fields: Record<string, unknown>;
  related?: unknown[];
  replaces?: unknown[];
  sources?: unknown[];
  textLinks: unknown[];
  inverses: Record<string, LinkFrom[]>;
  children: RecordRef[];
  content?: { extension: string };
  missing: string[];
  problems: { level: "error" | "warning"; code: string; message: string; field?: string }[];
}

export interface RecordRef {
  path: string;
  title: string;
}

export interface LinkFrom {
  from: RecordRef;
  note?: string;
}

/** What may go under a record: the types declared there or above, by name. */
export interface Description {
  types: Record<string, { type: TypeDeclaration }>;
}

export interface TypeDeclaration {
  description?: string;
  fields?: Record<string, FieldDeclaration>;
  /** The fields a record of the type should have. */
  complete?: string[];
  /** The types it may sit under. Any, when left out. */
  under?: string[];
}

export interface FieldDeclaration {
  kind: string;
  description?: string;
  many?: boolean;
  choices?: string[];
  to?: string[];
}

/** Why `grove` gave no answer, in words for the person. `code` is `grove`'s own, such as `not_found`. */
export class TgError extends Error {
  readonly code: string | undefined;

  constructor(message: string, code?: string) {
    super(message);
    this.code = code;
  }
}

/** An app started from the Dock doesn't get the PATH of a terminal, so the usual folders are looked in as well. */
const PATH = [process.env.PATH ?? "", join(homedir(), ".cargo/bin"), "/opt/homebrew/bin", "/usr/local/bin"].join(
  delimiter,
);

/** The folder of the graph that a folder is in, if it is in one. */
export function findRoot(folder: string): string | undefined {
  if (existsSync(join(folder, "graph.toml"))) {
    return folder;
  }
  const above = dirname(folder);
  return above === folder ? undefined : findRoot(above);
}

/** The record at a path from the graph's root, as a file's is, or at `id:<id>`. */
export async function get(root: string, ref: string): Promise<RecordView> {
  return dropUnshown((await ask(root, ["get", "--", ref])) as RecordView);
}

export async function query(root: string, text: string): Promise<RecordView[]> {
  return ((await ask(root, ["query", "--", text])) as RecordView[]).map(dropUnshown);
}

export async function describe(root: string, ref: string): Promise<Description> {
  return (await ask(root, ["describe", "--", ref])) as Description;
}

/** Without what changes at each edit of a record's text and is never shown, so that typing doesn't redraw anything. */
function dropUnshown(record: RecordView): RecordView {
  const content = record.content && { extension: record.content.extension };
  return Object.assign({}, record, { content, revision: undefined });
}

function ask(root: string, args: string[]): Promise<unknown> {
  return new Promise((resolve, reject) => {
    const options = { env: { ...process.env, PATH }, maxBuffer: Infinity };
    execFile("grove", ["--graph", root, ...args], options, (error, stdout, stderr) => {
      if (error) {
        reject(
          error.code === "ENOENT" ? new TgError("grove isn't installed, or not where it is looked for.") : read(stderr),
        );
        return;
      }
      try {
        resolve(JSON.parse(stdout));
      } catch {
        reject(new TgError("grove's answer can't be read. Is it another version?"));
      }
    });
  });
}

/** Reads what `grove` printed as it failed: a refusal in JSON, or one line. */
function read(stderr: string): TgError {
  try {
    const { code, message } = JSON.parse(stderr) as { code: string; message: string };
    return new TgError(message, code);
  } catch {
    return new TgError(stderr.trim() || "grove failed and didn't say why.");
  }
}

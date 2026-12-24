// Where a record's file is.

import type { RecordView } from "./tg.ts";

/**
 * The path of the record's file from the graph's root, or nothing for a folder with no file of its own. `list` gives the
 * names of the files in a folder.
 */
export function findFile(record: RecordView, list: (folder: string) => string[]): string | undefined {
  if (!record.content) {
    return undefined;
  }
  const { extension } = record.content;
  const file = extension === "" ? record.name : `${record.name}.${extension}`;
  const home = record.path.split("/").slice(0, -1).join("/");
  if (list(home).includes(file)) {
    return join(home, file);
  }
  // Else it is a folder, with its text in the file named like it, but for case and marks.
  const folder = join(home, record.name);
  const own = list(folder).find((name) => fold(name) === fold(file));
  return own === undefined ? undefined : join(folder, own);
}

function join(folder: string, name: string): string {
  return folder === "" ? name : `${folder}/${name}`;
}

function fold(name: string): string {
  return name
    .normalize("NFKC")
    .toLowerCase()
    .replace(/[^\p{L}\p{M}\p{N}]/gu, "_");
}

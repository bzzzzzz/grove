// What the places of a graph declare: which types and fields a record there may have.
import type { FieldDecl } from "@grove/web-shared/FieldInput";

import type { Choices } from "./api";

/** The path of the folder a place is in; `/` is the root. */
const above = (place: string) => (place.includes("/") ? place.slice(0, place.lastIndexOf("/")) || "/" : "/");

/** The folders of `place` that aren't there yet, from the top down. */
export function newFolders(choices: Choices | undefined, place: string | null): string[] {
  if (!choices || !place) return [];
  const known = new Set(choices.places.map(({ path }) => path));
  const names = place.split("/").filter(Boolean);
  return names.map((_, index) => names.slice(0, index + 1).join("/")).filter((path) => !known.has(path));
}

/** The types and the fields of any record that hold at `place`, which may not be there yet. */
export function declaredAt(choices: Choices | undefined, place: string | null) {
  const types: Record<string, { description?: string; fields?: Record<string, FieldDecl> }> = {};
  const fields: Record<string, FieldDecl> = {};
  for (let path = place || "/"; ; path = above(path)) {
    const declares = choices?.places.find((one) => one.path === path)?.declares;
    // What is nearer holds.
    for (const [name, type] of Object.entries(declares?.types ?? {})) types[name] ??= type;
    for (const [name, field] of Object.entries(declares?.fields ?? {})) fields[name] ??= field;
    if (path === "/") return { types, fields };
  }
}

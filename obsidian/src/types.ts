// The types a person may use in a folder, read from what `grove` says may go there.

import type { Description, FieldDeclaration, TypeDeclaration } from "./tg.ts";

/** The types that a record directly under one of type `home` may have. */
export function listTypes(description: Description, home: string): [string, TypeDeclaration][] {
  return Object.entries(description.types)
    .map(([name, { type }]): [string, TypeDeclaration] => [name, type])
    .filter(([, type]) => type.under?.includes(home) ?? true);
}

/** What a field holds, in a few words: `text, several`, `one of filed, unsure`, `link to project`. */
export function describeField(field: FieldDeclaration): string {
  let holds = field.kind;
  if (field.choices) {
    holds = `one of ${field.choices.join(", ")}`;
  } else if (field.to) {
    holds = `${field.kind} to ${field.to.join(" or ")}`;
  }
  return field.many ? `${holds}, several` : holds;
}

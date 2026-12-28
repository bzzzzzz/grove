// The parts of a record as its `origin` names them (model-spec.md, Replaces and origin): a field by its path, a
// declaration by its path from `declares`, or one of the record's own parts, such as `content` or `sources`.

const isObject = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null;

/** What is at `path` in `from`; undefined when nothing is. */
function dig(from: unknown, path: string[]): unknown {
  return path.reduce<unknown>((at, name) => (isObject(at) && Object.hasOwn(at, name) ? at[name] : undefined), from);
}

/** What a part of the record holds; undefined when it holds nothing. */
export function partValue(record: { fields: Record<string, unknown> }, part: string): unknown {
  if (Object.hasOwn(record.fields, part)) return record.fields[part];
  const path = part.split(".");
  return dig(record.fields, path) ?? dig(record, path);
}

const DECLARED: Record<string, string> = { types: "type", fields: "field", sourceKinds: "source kind" };

/** A part in words: `declares.types.book.title` is "type book, title". */
export function partName(part: string): string {
  if (part === "content") return "text or file";
  const [first, kind, ...rest] = part.split(".");
  if (first !== "declares" || kind === undefined) return part;
  const [name, ...below] = rest;
  if (name === undefined) return kind;
  return [`${DECLARED[kind] ?? kind} ${name}`, ...below].join(", ");
}

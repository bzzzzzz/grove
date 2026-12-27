// A record's fields as a list of labels and values (model-spec.md, Values), laid out as Upheap's item fields are.
import type { ReactNode } from "react";

import { NewTabLink } from "./Markdown";

export type Plain = Record<string, unknown>;

const isObject = (value: unknown): value is Plain =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** Shows a `Ref`, the record a link in a field leads to. */
type ShowRef = (to: Plain) => ReactNode;

export function Value({ value, showRef }: { value: unknown; showRef: ShowRef }): ReactNode {
  if (value === null || value === undefined || value === "") return <span className="text-muted">—</span>;
  if (typeof value === "string" || typeof value === "number" || typeof value === "boolean") {
    return <span className="break-words whitespace-pre-wrap">{String(value)}</span>;
  }
  if (Array.isArray(value)) {
    return (
      <span className="flex flex-col gap-0.5">
        {value.map((item, index) => (
          <Value key={index} value={item} showRef={showRef} />
        ))}
      </span>
    );
  }
  if (isObject(value)) {
    // A value kept with the kind it was read as.
    if ("kept" in value && "value" in value) return <Value value={value.value} showRef={showRef} />;
    if (isObject(value.to)) {
      return (
        <span>
          {showRef(value.to)}
          {typeof value.note === "string" && value.note !== "" && <span className="text-muted"> ({value.note})</span>}
        </span>
      );
    }
    if (typeof value.at === "string" && typeof value.kind === "string") {
      const words = typeof value.what === "string" && value.what !== "" ? value.what : value.at;
      return /^https?:\/\//i.test(value.at) ? (
        <NewTabLink href={value.at}>{words}</NewTabLink>
      ) : (
        <span className="font-mono text-[13px] break-all">{value.at}</span>
      );
    }
    // A group's fields.
    return <FieldList fields={value} showRef={showRef} />;
  }
  return <span>{String(value)}</span>;
}

interface FieldListProps {
  fields: Plain;
  showRef: ShowRef;
  /** What stands in a field's place for its value. */
  renderValue?: (name: string, value: unknown) => ReactNode;
}

export function FieldList({ fields, showRef, renderValue }: FieldListProps) {
  const entries = Object.entries(fields);
  if (entries.length === 0) return null;
  return (
    <dl className="flex flex-col gap-1">
      {entries.map(([name, value]) => (
        <div key={name} className="flex items-baseline gap-2">
          <dt className="w-32 shrink-0 text-xs break-words text-muted">{name}</dt>
          <dd className="min-w-0 flex-1 text-sm text-ink">
            {renderValue ? renderValue(name, value) : <Value value={value} showRef={showRef} />}
          </dd>
        </div>
      ))}
    </dl>
  );
}

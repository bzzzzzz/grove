// One field of a record, edited as what its declaration says it holds.
import type { ReactNode } from "react";

import { Value, type Plain } from "./Fields";
import { fieldClass } from "./ui/field";

/** A field as its declaration says it, as `grove describe` prints it. */
export interface FieldDecl {
  kind: string;
  description?: string;
  many?: boolean;
  choices?: string[];
  internal?: boolean;
}

/** The list of the graph's records that a field of links offers. */
export const RECORDS = "records-of-the-graph";

/** The record a field leads to, in words, where no link to it is offered. */
export function showRef(to: Plain): ReactNode {
  const words = to.path ?? to.name ?? to.id;
  return typeof words === "string" ? words : JSON.stringify(to);
}

const linkedPath = (value: unknown) => {
  const to = (value as { to?: { path?: unknown } } | null)?.to;
  return typeof to?.path === "string" ? to.path : null;
};

const asText = (value: unknown) => (typeof value === "string" || typeof value === "number" ? String(value) : "");

interface Props {
  label: string;
  decl: FieldDecl | undefined;
  value: unknown;
  disabled: boolean;
  autoFocus?: boolean;
  onChange: (value: unknown) => void;
}

/** A single value. */
function One({ label, decl, value, disabled, autoFocus, onChange }: Props) {
  const common = { "aria-label": label, disabled, autoFocus, className: fieldClass, title: decl?.description };
  const text = asText(value);
  switch (decl?.kind) {
    case "boolean":
      return (
        <select
          {...common}
          value={typeof value === "boolean" ? String(value) : ""}
          onChange={({ target }) => onChange(target.value === "" ? "" : target.value === "true")}
        >
          <option value="">Choose…</option>
          <option value="true">yes</option>
          <option value="false">no</option>
        </select>
      );
    case "choice": {
      const choices = decl.choices ?? [];
      return (
        <select {...common} value={text} onChange={(event) => onChange(event.target.value)}>
          <option value="">Choose…</option>
          {text !== "" && !choices.includes(text) && <option>{text}</option>}
          {choices.map((choice) => (
            <option key={choice}>{choice}</option>
          ))}
        </select>
      );
    }
    case "number":
      return (
        <input
          {...common}
          type="number"
          step="any"
          value={text}
          onChange={({ target }) => onChange(target.value === "" ? "" : target.valueAsNumber)}
        />
      );
    case "date":
      return <input {...common} type="date" value={text} onChange={(event) => onChange(event.target.value)} />;
    case "url":
      return <input {...common} type="url" value={text} onChange={(event) => onChange(event.target.value)} />;
    case "datetime":
      return (
        <input
          {...common}
          value={text}
          placeholder="2026-01-31T18:00:00+01:00"
          onChange={(event) => onChange(event.target.value)}
        />
      );
    case "link": {
      const path = linkedPath(value);
      if (value !== "" && path === null) break;
      return (
        <input
          {...common}
          list={RECORDS}
          value={path ?? ""}
          placeholder="A record's path"
          onChange={({ target }) => {
            // Its note, if there is one, stays.
            const rest = typeof value === "object" ? value : {};
            onChange(target.value === "" ? "" : { ...rest, to: { path: target.value } });
          }}
        />
      );
    }
    case "source":
    case "group":
      break;
    default:
      // A text, or a field that isn't declared here, whose kind its value tells.
      if (value !== "" && typeof value !== "string") break;
      return (
        <textarea
          {...common}
          rows={1}
          value={text}
          onChange={(event) => onChange(event.target.value)}
          className={`${fieldClass} field-sizing-content resize-none`}
        />
      );
  }
  // It can only be taken out.
  return (
    <span className="py-1.5 text-sm">
      <Value value={value} showRef={showRef} />
    </span>
  );
}

/** Whether nothing is written in it, so it isn't kept. */
export const isEmpty = (value: unknown): boolean =>
  value === "" || value === null || (Array.isArray(value) && value.every(isEmpty));

export function FieldInput(props: Props) {
  const { label, decl, value, disabled, onChange } = props;
  if (!decl?.many) return <One {...props} />;
  const values: unknown[] = Array.isArray(value) ? value : isEmpty(value) ? [] : [value];
  // The last is for one more.
  return (
    <span className="flex flex-col gap-1">
      {[...values, ""].map((one, index) => (
        <One
          key={index}
          label={index === 0 ? label : `${label} ${index + 1}`}
          decl={decl}
          value={one}
          disabled={disabled}
          onChange={(changed) => {
            const all = [...values];
            all[index] = changed;
            onChange(all.filter((kept, at) => at === index || !isEmpty(kept)).filter((kept) => kept !== ""));
          }}
        />
      ))}
    </span>
  );
}

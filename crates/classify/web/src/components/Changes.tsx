// A suggestion that is no filing, change by change: what is there now and what will be. Each can be taken out, and a
// text edited.
import { showRef } from "@grove/web-shared/FieldInput";
import { Button } from "@grove/web-shared/ui/Button";
import { CodeField } from "@grove/web-shared/CodeField";
import { Value } from "@grove/web-shared/Fields";
import { useState, type ReactNode } from "react";

import type { Change } from "../api";
import { diffLines, foldSame } from "../diff";

interface Created {
  name?: string;
  type?: string;
  under?: { path?: string };
  fields?: Record<string, unknown>;
  content?: { mediaType?: string; bytes?: string };
}

/** The text of a file to be made, or null when it is none. */
function textOf(created: Created): string | null {
  const { mediaType, bytes } = created.content ?? {};
  if (!mediaType?.startsWith("text/") || bytes === undefined) return null;
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(Uint8Array.from(atob(bytes), (one) => one.charCodeAt(0)));
  } catch {
    return null;
  }
}

/** What the change does, as a few words. */
function headline({ kind, field, path, title, before, after }: Change): ReactNode {
  const where = <strong className="font-semibold break-words">{path || title || "the graph itself"}</strong>;
  const created = kind === "create" ? (after as Created | undefined) : undefined;
  switch (kind) {
    case "create":
      return created?.content ? <>Adds {where}</> : <>Adds the folder {where}</>;
    case "move":
      return (
        <>
          Moves <span className="break-words">{String(before)}</span> to {where}
        </>
      );
    case "copy":
      return <>Makes a copy at {where}</>;
    case "delete":
      return <>Deletes {where}</>;
    case "content":
      return <>Replaces the content of {where}</>;
    case "confirm":
      return <>Confirms {where}</>;
    case "patch":
      return (
        <>
          Changes {field ?? "the text"} of {where}
        </>
      );
    case "set":
    case "unset":
    case "add":
    case "remove": {
      const verb = { set: "Sets", unset: "Takes out", add: "Adds to", remove: "Takes from" }[kind];
      return (
        <>
          {verb} {field} of {where}
        </>
      );
    }
    default:
      return (
        <>
          {kind} {where}
        </>
      );
  }
}

const LINES = { same: "text-ink-soft", gone: "bg-overdue-soft text-overdue-ink", new: "bg-done/15 text-ink" };
const SIGNS = { same: " ", gone: "−", new: "+" };

function Diff({ before, after }: { before: string; after: string }) {
  const lines = diffLines(before, after);
  if (!lines) return <p className="text-sm text-muted">The text is too long to compare here.</p>;
  return (
    <pre className="max-h-96 overflow-auto rounded-lg border border-line font-mono text-[13px] leading-relaxed">
      {foldSame(lines).map((line, index) =>
        line ? (
          <div key={index} className={`px-3 break-words whitespace-pre-wrap ${LINES[line.kind]}`}>
            {SIGNS[line.kind]} {line.text}
          </div>
        ) : (
          <div key={index} className="bg-sunken px-3 text-muted">
            …
          </div>
        ),
      )}
    </pre>
  );
}

function Old({ value }: { value: unknown }) {
  return (
    <div className="text-sm text-muted line-through">
      <Value value={value} showRef={showRef} />
    </div>
  );
}

function New({ value }: { value: unknown }) {
  return (
    <div className="text-sm">
      <Value value={value} showRef={showRef} />
    </div>
  );
}

function Shown({ change }: { change: Change }) {
  const { kind, before, after } = change;
  if (kind === "create") {
    const created = (after ?? {}) as Created;
    const text = textOf(created);
    const { type, fields } = created;
    return (
      <>
        <New value={{ ...(type ? { type } : {}), ...fields }} />
        {text !== null && <Diff before="" after={text} />}
      </>
    );
  }
  if (["move", "copy", "delete", "confirm"].includes(kind)) return null;
  const isLong = (value: unknown) => typeof value === "string" && value.includes("\n");
  const isText = kind === "patch" || kind === "content" || isLong(before) || isLong(after);
  if (isText && typeof after === "string" && (before === undefined || typeof before === "string")) {
    return <Diff before={before ?? ""} after={after} />;
  }
  return (
    <>
      {before !== undefined && kind !== "add" && <Old value={before} />}
      {kind === "remove" ? <Old value={after} /> : after !== undefined && <New value={after} />}
    </>
  );
}

/** The text a change comes to, when it is one that can be edited here. */
function editable({ kind, after }: Change): string | null {
  if (kind === "create") return textOf((after ?? {}) as Created);
  return ["set", "add", "patch", "content"].includes(kind) && typeof after === "string" ? after : null;
}

function One({
  change,
  isOnly,
  disabled,
  onChange,
}: {
  change: Change;
  isOnly: boolean;
  disabled: boolean;
  onChange: (value?: string) => Promise<boolean>;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const text = editable(change);
  return (
    <li className="flex flex-col gap-2 p-3">
      <div className="flex flex-wrap items-start gap-2">
        <p className="min-w-0 flex-1 py-1 text-sm">{headline(change)}</p>
        {draft === null && (
          <>
            {text !== null && (
              <Button small disabled={disabled} onClick={() => setDraft(text)}>
                Edit
              </Button>
            )}
            {!isOnly && (
              <Button small disabled={disabled} onClick={() => void onChange()}>
                Leave out
              </Button>
            )}
          </>
        )}
      </div>
      {change.stale && (
        <p className="text-sm text-overdue-ink">What is there now has changed since this was suggested.</p>
      )}
      {change.exists && <p className="text-sm text-muted">It is there already.</p>}
      {draft === null ? (
        <Shown change={change} />
      ) : (
        <>
          <CodeField
            aria-label="New text"
            rows={Math.min(24, draft.split("\n").length + 1)}
            value={draft}
            readOnly={disabled}
            onChange={(event) => setDraft(event.target.value)}
            className="resize-y border-line-strong"
          />
          <div className="flex gap-2">
            <Button
              small
              look="main"
              disabled={disabled}
              onClick={() => void onChange(draft).then((isDone) => isDone && setDraft(null))}
            >
              Save
            </Button>
            <Button small disabled={disabled} onClick={() => setDraft(null)}>
              Cancel
            </Button>
          </div>
        </>
      )}
    </li>
  );
}

export function Changes({
  changes,
  disabled,
  onChange,
}: {
  changes: Change[];
  disabled: boolean;
  /** Gives a change another text, or none to leave it out; whether that was done. */
  onChange: (edit: number, value?: string) => Promise<boolean>;
}) {
  return (
    <ul aria-label="Changes" className="divide-y divide-line rounded-xl border border-line bg-surface">
      {changes.map((change) => (
        <One
          key={`${change.edit} of ${changes.length}`}
          change={change}
          isOnly={changes.length === 1}
          disabled={disabled}
          onChange={(value) => onChange(change.edit, value)}
        />
      ))}
    </ul>
  );
}

// What an agent wrote of a record and nobody has confirmed (model-spec.md, Replaces and origin): each part with what it
// holds, as not every part shows elsewhere on the page, and a button that confirms it. A part is confirmed at the
// revision on screen, so nobody confirms what they haven't seen.
import { FieldList, Value, type Plain } from "@grove/web-shared/Fields";
import { ApiError, messageOf } from "@grove/web-shared/http";
import { buttonClass } from "@grove/web-shared/ui/Button";
import { SavingButton } from "@grove/web-shared/ui/Saving";
import { sectionHeadingClass } from "@grove/web-shared/ui/text";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useRef, type ReactNode } from "react";

import { confirmPart, recordQuery, unconfirmedQuery, type RecordAnswer } from "../api";
import { partName, partValue } from "../parts";
import { SignIn } from "./TextEditor";

interface Props {
  graph: string;
  answer: RecordAnswer;
  showRef: (to: Plain) => ReactNode;
}

const isSource = (value: unknown): value is Plain =>
  typeof value === "object" && value !== null && "at" in value && "kind" in value;

/** What a part holds. */
function Part({ part, answer, showRef }: { part: string } & Omit<Props, "graph">) {
  if (part === "content" && answer.record.content) {
    return <span className="text-muted">{answer.text === undefined ? "The file on this page" : "The text below"}</span>;
  }
  const { record } = answer;
  const value = partValue(record, part);
  // An agent's part with nothing in it is one the agent emptied: a list is then empty, and a field may read as its
  // default.
  if (value === undefined || value === null || (Array.isArray(value) && value.length === 0)) {
    return <span className="text-muted">Taken out</span>;
  }
  if (record.defaulted?.includes(part)) {
    return (
      <span className="text-muted">
        Taken out, so it is the default: <Value value={value} showRef={showRef} />
      </span>
    );
  }
  // A title that was taken out reads as the name, and so does one that is the same.
  if (part === "title" && value === record.name) return <span className="text-muted">The same as the name</span>;
  // Sources in full, the address too, which a link's words would hide.
  const items: unknown[] = Array.isArray(value) ? value : [value];
  if (items.every(isSource)) {
    return (
      <div className="flex flex-col gap-2">
        {items.map((source, index) => (
          <FieldList key={index} fields={source} showRef={showRef} />
        ))}
      </div>
    );
  }
  // A declaration is long, and read by few.
  if (part.startsWith("declares")) {
    return (
      <details>
        <summary className="w-fit cursor-pointer text-muted">Show</summary>
        <Value value={value} showRef={showRef} />
      </details>
    );
  }
  return <Value value={value} showRef={showRef} />;
}

export function Unconfirmed({ graph, answer, showRef }: Props) {
  const { record } = answer;
  const parts = record.origin?.unconfirmed ?? [];
  const section = useRef<HTMLElement>(null);
  const client = useQueryClient();
  const readAgain = () =>
    Promise.all([
      client.invalidateQueries({ queryKey: recordQuery(graph, record.path).queryKey }),
      client.invalidateQueries({ queryKey: unconfirmedQuery(graph).queryKey }),
    ]);
  /** Of one part, or of every one. */
  const confirm = useMutation({
    mutationFn: async (part: string | undefined) => {
      await confirmPart(graph, record.path, part, record.revision);
      // Waited for, as the next part is confirmed at the new revision.
      await readAgain();
    },
    // The button that was pressed is gone with its part.
    onSuccess: () => section.current?.focus(),
    onError: (error) => {
      if (error instanceof ApiError && error.code === "conflict") void readAgain();
    },
  });
  if (parts.length === 0) return null;

  const code = confirm.error instanceof ApiError ? confirm.error.code : undefined;
  const button = (part: string | undefined, words: string, label?: string) => (
    <SavingButton
      pending={confirm.isPending && confirm.variables === part}
      disabled={confirm.isPending}
      aria-label={label}
      onClick={() => confirm.mutate(part)}
      className={buttonClass("bordered", { small: true })}
    >
      {words}
    </SavingButton>
  );
  return (
    <section
      ref={section}
      tabIndex={-1}
      aria-label="Written by an agent"
      className="flex flex-col gap-2 rounded-xl border border-line bg-surface p-4"
    >
      <div className="flex items-start justify-between gap-3">
        <div>
          <h2 className={sectionHeadingClass}>Written by an agent</h2>
          <p className="text-[13px] text-muted">Not confirmed yet. Confirming changes nothing else.</p>
        </div>
        {parts.length > 1 && button(undefined, "Confirm all")}
      </div>
      <ul className="flex flex-col">
        {parts.map((part) => (
          <li key={part} className="flex items-start gap-3 border-t border-line py-2 last:pb-0">
            <div className="flex min-w-0 flex-1 flex-col gap-0.5 text-sm">
              <span className="text-xs break-words text-muted">{partName(part)}</span>
              <Part part={part} answer={answer} showRef={showRef} />
            </div>
            {button(part, "Confirm", `Confirm ${partName(part)}`)}
          </li>
        ))}
      </ul>
      {confirm.isError && (
        <p role="alert" className="text-sm text-overdue-ink">
          {code === "conflict" ? (
            "This record was changed elsewhere. Look at it again, then confirm."
          ) : code === "signed_out" ? (
            <SignIn act="confirm" then="come back here and confirm again." />
          ) : (
            `Not confirmed. ${messageOf(confirm.error)}`
          )}
        </p>
      )}
    </section>
  );
}

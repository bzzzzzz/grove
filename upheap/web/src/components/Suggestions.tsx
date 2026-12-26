// The changes agents suggest to a heap's context and links, each accepted, edited or dismissed in its card: on Waiting
// for me and on the heap's Context tab (ux.md, Suggested changes).
import { LazyMarkdownEditor } from "@grove/web-shared/LazyMarkdownEditor";
import { Markdown } from "@grove/web-shared/Markdown";
import { Link } from "@tanstack/react-router";
import { Fragment, useRef, useState, type FormEvent } from "react";

import { ApiProblem, heapOf } from "../api/client";
import type { HeapSuggestion, LineChange } from "../api/schema";
import { useAcceptSuggestion, useDismissSuggestion } from "../api/queries/suggestions";
import { compactButtonClass, editorBoxClass, fieldLabelClass, textAreaClass, textLinkClass } from "./buttons";
import { ItemLink } from "./ItemLink";
import { failedToast } from "./itemProblems";
import { LinkRows, linkRows, linksOf } from "./LinkRows";
import { ProblemText } from "./ProblemText";
import { SavingButton } from "@grove/web-shared/ui/Saving";
import { useToast } from "./UndoToast";
import { useReturnFocus } from "./useConfirmation";
import { isFocusLost } from "./waitNotes";

const MESSAGES: Record<string, string> = {
  suggestion_conflict: "The heap changed meanwhile, so this can only be edited now.",
  suggestion_ended: "This suggestion was answered or replaced meanwhile.",
  // The run made another in its place.
  not_found: "This suggestion was answered or replaced meanwhile.",
};

const suggestionProblem = (error: Error) =>
  failedToast(error, (error instanceof ApiProblem && MESSAGES[error.code]) || error.message);

/** The suggestions, oldest first, under a heading. Nothing when there are none. */
export function Suggestions({
  suggestions,
  named = false,
}: {
  suggestions: HeapSuggestion[];
  /** Whether each card says which heap it is about, where they are of several. */
  named?: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);
  // Once an answered card has left with the focus, it goes on to the next card, or stays at this place on the page.
  const onAnswered = () => {
    if (!isFocusLost()) return;
    (box.current?.querySelector<HTMLElement>("li button") ?? box.current)?.focus();
  };
  return (
    <div ref={box} tabIndex={-1} className="outline-none empty:hidden">
      {suggestions.length > 0 && (
        <section aria-label="Suggested changes" className="flex flex-col gap-2">
          <h2 className="text-base font-semibold">Suggested changes</h2>
          <ul className="flex flex-col gap-3">
            {suggestions.map((suggestion) => (
              <SuggestionCard key={suggestion.id} suggestion={suggestion} named={named} onAnswered={onAnswered} />
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

function SuggestionCard({
  suggestion,
  named,
  onAnswered,
}: {
  suggestion: HeapSuggestion;
  named: boolean;
  onAnswered: () => void;
}) {
  const accept = useAcceptSuggestion();
  const setToast = useToast();
  const [open, setOpen] = useState<"edit" | "dismiss" | null>(null);
  const { ref: editButton, returnFocus: returnToEdit } = useReturnFocus<HTMLButtonElement>(open !== null);
  const { ref: dismissButton, returnFocus: returnToDismiss } = useReturnFocus<HTMLButtonElement>(open !== null);
  const { heap, item } = suggestion;

  const answered = (message: string) => {
    setToast({ message });
    onAnswered();
  };
  // `mutateAsync`, as the card has left by the time the answer is here, and with it the callbacks of `mutate`.
  const press = () =>
    void accept.mutateAsync({ suggestion }).then(
      () => answered(`${heap.name} is changed as suggested.`),
      (error: Error) => {
        setToast(suggestionProblem(error));
        onAnswered();
      },
    );

  return (
    <li
      data-suggestion={suggestion.id}
      className="flex flex-col gap-2.5 rounded-lg border border-agent/30 bg-agent-soft/50 px-3 py-3"
    >
      <p className="text-xs break-words text-muted">
        {named && (
          <>
            <Link to="/teams/$team/heaps/$heap/settings/context" params={heapOf(suggestion)} className={textLinkClass}>
              {heap.name}
            </Link>
            {" · "}
          </>
        )}
        {item && (
          <>
            from <ItemLink row={{ heap: item.heap, item }} />
            {" · "}
          </>
        )}
        {suggestion.created_label}
      </p>
      <Markdown text={suggestion.why} />
      {suggestion.lines.length > 0 && <Lines lines={suggestion.lines} />}
      {suggestion.link_changes.length > 0 && (
        <ul aria-label="Links" className="flex flex-col gap-1 text-[13px]">
          {suggestion.link_changes.map((link) => (
            <li key={link.name} className="break-all">
              {link.was === null ? "New link" : "New address for"} <span className="font-medium">{link.name}</span>:{" "}
              <a href={link.url} target="_blank" rel="noopener noreferrer" className={textLinkClass}>
                {link.url}
              </a>
              {link.was !== null && <span className="text-muted"> in place of {link.was}</span>}
            </li>
          ))}
        </ul>
      )}
      {suggestion.conflict && open !== "edit" && (
        <p className="text-[13px] text-overdue-ink">
          The heap has changed since the agent saw it, in the same place. Edit to put the two together.
        </p>
      )}
      {open === "edit" ? (
        <EditForm
          suggestion={suggestion}
          onSaved={() => answered(`${heap.name} is changed as you edited it.`)}
          onCancel={() => {
            returnToEdit();
            setOpen(null);
          }}
        />
      ) : open === "dismiss" ? (
        <DismissForm
          suggestion={suggestion}
          onDismissed={() => answered("The suggestion is dismissed.")}
          onCancel={() => {
            returnToDismiss();
            setOpen(null);
          }}
        />
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          {!suggestion.conflict && (
            <SavingButton pending={accept.isPending} onClick={press} className={compactButtonClass.primary}>
              Accept
            </SavingButton>
          )}
          <button
            ref={editButton}
            type="button"
            disabled={accept.isPending}
            onClick={() => setOpen("edit")}
            className={compactButtonClass.bordered}
          >
            Edit and accept
          </button>
          <button
            ref={dismissButton}
            type="button"
            disabled={accept.isPending}
            onClick={() => setOpen("dismiss")}
            className={compactButtonClass.quiet}
          >
            Dismiss
          </button>
        </div>
      )}
    </li>
  );
}

/** Unchanged lines kept around each change. */
const KEEP = 2;

/** What changes in the context, line by line, with long unchanged stretches folded into a button that shows them all. */
function Lines({ lines }: { lines: LineChange[] }) {
  const [unfolded, setUnfolded] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const near = (at: number) => lines.slice(Math.max(0, at - KEEP), at + KEEP + 1).some((line) => line.kind !== "same");
  const shown = lines.map((_, at) => unfolded || near(at));
  return (
    <div
      ref={box}
      role="group"
      aria-label="Context"
      tabIndex={-1}
      className="overflow-hidden rounded-lg border border-line bg-surface py-1 font-mono text-[13px] outline-none"
    >
      {lines.map((line, at) => {
        if (!shown[at]) {
          if (at > 0 && !shown[at - 1]) return null;
          const next = shown.indexOf(true, at);
          const hidden = (next < 0 ? lines.length : next) - at;
          return (
            <button
              key={at}
              type="button"
              onClick={() => {
                setUnfolded(true);
                box.current?.focus();
              }}
              className="block w-full px-2.5 py-1 text-left text-muted outline-none hover:text-ink focus-visible:outline-2 focus-visible:outline-accent pointer-coarse:min-h-11"
            >
              … {hidden} unchanged {hidden === 1 ? "line" : "lines"}
            </button>
          );
        }
        return (
          <Fragment key={at}>
            {line.kind === "added" ? (
              <ins className="block bg-added-soft px-2.5 break-words whitespace-pre-wrap text-added-ink no-underline">
                <span className="sr-only">added </span>
                <span aria-hidden="true">+ </span>
                {line.text}
              </ins>
            ) : line.kind === "removed" ? (
              <del className="block bg-removed-soft px-2.5 break-words whitespace-pre-wrap text-removed-ink no-underline">
                <span className="sr-only">removed </span>
                <span aria-hidden="true">− </span>
                {line.text}
              </del>
            ) : (
              <span className="block px-2.5 break-words whitespace-pre-wrap text-ink-soft">
                {"  "}
                {line.text}
              </span>
            )}
          </Fragment>
        );
      })}
    </div>
  );
}

/**
 * What the heap becomes, to change before it is accepted. The draft is local from the press of Edit, so a refetch
 * doesn't touch it, and it is saved over the heap's version that it was begun from: when the heap changed meanwhile, the
 * form says so and shows how the context is now.
 */
function EditForm({
  suggestion,
  onSaved,
  onCancel,
}: {
  suggestion: HeapSuggestion;
  onSaved: () => void;
  onCancel: () => void;
}) {
  const accept = useAcceptSuggestion();
  const [version, setVersion] = useState(suggestion.heap_version);
  const [context, setContext] = useState(suggestion.context ?? "");
  const [links, setLinks] = useState(() => linkRows(suggestion.links));
  const stale = accept.error instanceof ApiProblem && accept.error.code === "version_conflict";
  const hasContext = suggestion.lines.length > 0;
  const hasLinks = suggestion.link_changes.length > 0;

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const edited = {
      version: stale ? suggestion.heap_version : version,
      context: context.trim() === "" ? null : context,
      links: linksOf(links),
    };
    setVersion(edited.version);
    void accept.mutateAsync({ suggestion, edited }).then(onSaved, () => undefined);
  };

  return (
    <form aria-label="Edit the suggestion" onSubmit={submit} className="flex flex-col gap-2">
      {(suggestion.conflict || stale) && hasContext && (
        <div>
          <h3 className={fieldLabelClass}>The context now</h3>
          <div className="mt-1 rounded-lg border border-line bg-canvas p-3">
            {suggestion.current_context ? (
              <Markdown text={suggestion.current_context} className="text-ink-soft" />
            ) : (
              <p className="text-sm text-muted">No context</p>
            )}
          </div>
        </div>
      )}
      {hasContext && (
        <>
          <h3 className={fieldLabelClass}>What it becomes</h3>
          <LazyMarkdownEditor
            aria-label="Heap context"
            value={context}
            onChange={setContext}
            autoFocus
            className={`${editorBoxClass} min-h-48`}
          />
        </>
      )}
      {hasLinks && (
        <>
          <h3 className={fieldLabelClass}>Links</h3>
          <LinkRows rows={links} onChange={setLinks} autoFocus={!hasContext} />
        </>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <SavingButton pending={accept.isPending} type="submit" className={compactButtonClass.primary}>
          Accept
        </SavingButton>
        <button type="button" disabled={accept.isPending} onClick={onCancel} className={compactButtonClass.quiet}>
          Cancel
        </button>
        {stale ? (
          <p role="alert" className="basis-full text-sm text-overdue-ink">
            The heap changed while you were editing. Accept again to replace what is there now with yours.
          </p>
        ) : (
          <ProblemText error={accept.error} className="text-overdue-ink" />
        )}
      </div>
    </form>
  );
}

/** Dismissing, with a line why that later runs are told, which may be left out. */
function DismissForm({
  suggestion,
  onDismissed,
  onCancel,
}: {
  suggestion: HeapSuggestion;
  onDismissed: () => void;
  onCancel: () => void;
}) {
  const dismiss = useDismissSuggestion();
  const [because, setBecause] = useState("");
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    void dismiss.mutateAsync({ suggestion, because }).then(onDismissed, () => undefined);
  };
  return (
    <form
      aria-label="Dismiss the suggestion"
      onSubmit={submit}
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        if (!dismiss.isPending) onCancel();
      }}
      className="flex flex-col gap-2"
    >
      <label className="flex flex-col gap-1.5">
        <span className={fieldLabelClass}>Why (optional). Agents that want the same are shown it.</span>
        <textarea
          autoFocus
          rows={1}
          maxLength={2000}
          value={because}
          onChange={(event) => setBecause(event.target.value)}
          className={`${textAreaClass} min-h-11`}
        />
      </label>
      <div className="flex flex-wrap items-center gap-2">
        <SavingButton pending={dismiss.isPending} type="submit" className={compactButtonClass.primary}>
          Dismiss
        </SavingButton>
        <button type="button" disabled={dismiss.isPending} onClick={onCancel} className={compactButtonClass.quiet}>
          Cancel
        </button>
        <ProblemText error={dismiss.error} className="text-overdue-ink" />
      </div>
    </form>
  );
}

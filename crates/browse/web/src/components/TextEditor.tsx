// A record's text, edited as it is written and saved only when asked, by the button or by ⌘S. It is saved at the revision
// it was read at, so a change made elsewhere meanwhile is never written over without the person saying so.
import { ApiError } from "@grove/web-shared/http";
import { LazyMarkdownEditor } from "@grove/web-shared/LazyMarkdownEditor";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useBlocker } from "@tanstack/react-router";
import { useEffect, useEffectEvent, useState, type ReactNode } from "react";

import { recordQuery, saveText, sessionQuery, type RecordAnswer } from "../api";
import { MAC } from "./SearchPalette";

/** A text field knows only LF; a file whose lines end in CRLF gets them back when it is saved. */
const toField = (text: string) => text.replaceAll("\r\n", "\n");
const toFile = (field: string, like: string) => (like.includes("\r\n") ? field.replaceAll("\n", "\r\n") : field);

const buttonClass =
  "flex h-9 cursor-pointer items-center gap-2 rounded-lg border px-3 text-sm font-medium disabled:cursor-default disabled:opacity-50 pointer-coarse:h-11";
const quietClass = `${buttonClass} border-line-strong bg-surface text-ink-soft hover:text-ink`;

function Notice({ children }: { children: ReactNode }) {
  return (
    <div
      role="alert"
      className="flex flex-wrap items-center gap-2 rounded-lg bg-accent-soft p-3 text-sm text-accent-ink"
    >
      {children}
    </div>
  );
}

const DISCARD = "Discard your changes to this text?";

export function TextEditor({ graph, answer, onClose }: { graph: string; answer: RecordAnswer; onClose: () => void }) {
  const { record, text: inFile = "" } = answer;
  // The file's text the draft began from, or was last saved as.
  const [base, setBase] = useState(inFile);
  const [draft, setDraft] = useState(() => toField(inFile));
  const isDirty = draft !== toField(base);
  const client = useQueryClient();
  const session = useQuery(sessionQuery);

  const save = useMutation({
    mutationFn: async () => {
      const text = toFile(draft, base);
      await saveText(graph, record.path, text, record.revision);
      setBase(text);
      // Waited for, as until then the record on the page still has the old text.
      await client.invalidateQueries({ queryKey: recordQuery(graph, record.path).queryKey });
    },
    onError: (error) => {
      if (!(error instanceof ApiError)) return;
      if (error.code === "conflict") {
        void client.invalidateQueries({ queryKey: recordQuery(graph, record.path).queryKey });
      }
      if (error.code === "signed_out") void client.invalidateQueries({ queryKey: sessionQuery.queryKey });
    },
  });

  const hasMoved = !save.isPending && inFile !== base;
  if (hasMoved && !isDirty) {
    // Nothing of the person's to keep: the field follows the file.
    setBase(inFile);
    setDraft(toField(inFile));
  }
  const isSignedOut = session.data?.signedIn === false;
  const canSave = isDirty && !hasMoved && !isSignedOut && !save.isPending;

  const onKey = useEffectEvent((event: KeyboardEvent) => {
    if (event.key.toLowerCase() !== "s" || event.shiftKey || event.altKey) return;
    if (MAC ? !event.metaKey || event.ctrlKey : !event.ctrlKey || event.metaKey) return;
    // Also with nothing to save, or the browser would offer to save the page.
    event.preventDefault();
    if (canSave) save.mutate();
  });
  useEffect(() => {
    const listen = (event: KeyboardEvent) => onKey(event);
    window.addEventListener("keydown", listen);
    return () => window.removeEventListener("keydown", listen);
  }, []);

  useBlocker({
    shouldBlockFn: () => isDirty && !window.confirm(DISCARD),
    enableBeforeUnload: () => isDirty,
  });

  const problem = save.error instanceof ApiError ? save.error : undefined;
  const status = save.isPending ? "Saving…" : isDirty ? "Not saved" : save.isSuccess ? "Saved" : "";
  return (
    <section aria-label="Edit the text" className="flex flex-col gap-3">
      <div className="sticky top-[calc(2.75rem+env(safe-area-inset-top))] z-5 flex items-center gap-2 border-y border-line bg-canvas py-2 sm:top-0">
        <button
          type="button"
          disabled={!canSave}
          onClick={() => save.mutate()}
          className={`${buttonClass} border-accent bg-accent/20 text-accent-ink enabled:hover:bg-accent/30`}
        >
          Save
          <kbd aria-hidden="true" className="font-sans text-[11px] opacity-70 pointer-coarse:hidden">
            {MAC ? "⌘S" : "Ctrl S"}
          </kbd>
        </button>
        <button
          type="button"
          onClick={() => {
            if (!isDirty || window.confirm(DISCARD)) onClose();
          }}
          className={quietClass}
        >
          {isDirty ? "Discard" : "Close"}
        </button>
        <span role="status" className="text-sm text-muted">
          {status}
        </span>
      </div>
      {isSignedOut && (
        <Notice>
          <span>
            To save, sign in: choose Reader in Grove's menu, or run <code className="font-mono">grove browse open</code>
            . Then come back here; what you typed stays.
          </span>
        </Notice>
      )}
      {hasMoved && isDirty && (
        <Notice>
          <span className="min-w-60 flex-1">
            This file was changed elsewhere while you were editing. Your text isn't saved.
          </span>
          <button
            type="button"
            className={quietClass}
            onClick={() => {
              if (!window.confirm(DISCARD)) return;
              setBase(inFile);
              setDraft(toField(inFile));
            }}
          >
            Take the file's text
          </button>
          <button type="button" className={quietClass} disabled={isSignedOut} onClick={() => save.mutate()}>
            Save mine over it
          </button>
        </Notice>
      )}
      {save.isError && problem?.code !== "conflict" && problem?.code !== "signed_out" && (
        <p role="alert" className="text-sm text-overdue-ink">
          Not saved. {problem?.message ?? "Something went wrong."}
        </p>
      )}
      {answer.textKind === "markdown" ? (
        <LazyMarkdownEditor
          aria-label="Text"
          value={draft}
          onChange={setDraft}
          autoFocus="start"
          className="min-h-[50dvh] w-full rounded-lg border border-line bg-surface p-1 text-ink focus-within:outline-2 focus-within:outline-accent"
        />
      ) : (
        <textarea
          aria-label="Text"
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          // In code or data a corrected word would be a mistake.
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          autoFocus
          rows={Math.max(16, draft.split("\n").length + 1)}
          className="field-sizing-content min-h-[50dvh] w-full rounded-lg border border-line bg-surface p-3 font-mono text-[13px] leading-relaxed text-ink pointer-coarse:text-base"
        />
      )}
    </section>
  );
}

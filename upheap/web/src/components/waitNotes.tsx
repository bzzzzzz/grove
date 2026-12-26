// What a row that waited for the person leaves to say once it was dealt with, here or by someone else first: on the
// Waiting for me page and in the item's Waits for you.
import { useState } from "react";

import type { Question } from "../api/schema";

/** A row that waits for the person, in either list. */
export const waitRowClass = "flex flex-col gap-1.5 py-3 first:pt-0 last:pb-0";

export function useWaitNotes() {
  const [message, setMessage] = useState("");
  const [elsewhere, setElsewhere] = useState<string[]>([]);
  // A stuck turn that someone else took back or retried first, or a blocked item someone else changed first.
  const [stuckChanged, setStuckChanged] = useState(false);
  // Replies refused because the item was closed meanwhile, with the comment that was lost, to copy.
  const [refused, setRefused] = useState<{ text: string; comment: string | null }[]>([]);
  const acted = (words: string) => {
    setStuckChanged(false);
    setMessage(words);
  };
  return {
    message,
    elsewhere,
    stuckChanged,
    refused,
    replied: (question: Question) => {
      setElsewhere([]);
      setRefused([]);
      setMessage(`Replied to “${question.text}”.`);
    },
    repliedElsewhere: (question: Question) => setElsewhere((current) => [...current, question.text]),
    refusedReply: (question: Question, comment: string | null) =>
      setRefused((current) => [...current, { text: question.text, comment }]),
    retried: (title: string) => acted(`Retried “${title}”.`),
    tookBack: (title: string) => acted(`Took back “${title}”.`),
    unblocked: (title: string) => acted(`Unblocked “${title}”.`),
    changedElsewhere: () => setStuckChanged(true),
  };
}

/** The notes that stay on screen. On a `closed` item only the lost comments matter. */
export function WaitNotes({
  notes: { refused, elsewhere, stuckChanged },
  closed = false,
}: {
  notes: Pick<ReturnType<typeof useWaitNotes>, "refused" | "elsewhere" | "stuckChanged">;
  closed?: boolean;
}) {
  return (
    <>
      {refused.map((entry, index) => (
        <p key={index} role="alert" className="text-sm whitespace-pre-wrap text-overdue-ink">
          The item was closed before your reply to “{entry.text}” was sent.
          {entry.comment && `\nYour comment: ${entry.comment}`}
        </p>
      ))}
      {!closed &&
        elsewhere.map((text, index) => (
          <p key={index} role="alert" className="text-sm text-overdue-ink">
            Someone else replied to “{text}” meanwhile.
          </p>
        ))}
      {!closed && stuckChanged && (
        <p role="alert" className="text-sm text-overdue-ink">
          Someone else changed this meanwhile.
        </p>
      )}
    </>
  );
}

/** Whether the focus went with a row that left. If the person has moved on, it stays where they put it. */
export function isFocusLost() {
  const active = document.activeElement;
  return !active || active === document.body || !active.isConnected;
}

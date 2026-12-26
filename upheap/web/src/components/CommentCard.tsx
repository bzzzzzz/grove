import { Markdown } from "@grove/web-shared/Markdown";
import type { ComponentProps, ReactNode } from "react";

import type { Comment, DocumentComment } from "../api/schema";
import { useMe } from "../api/queries/me";
import { AgentMark } from "./AuditHistory";

/**
 * A comment on an item or a document, in a card of its own, so where one ends and the next starts shows without
 * reading: its author, when, what `note` adds, and its text. An agent's is tinted with the agents' colour and names the
 * agent, as its entry in the history does, with a link to the run at `runAt`.
 */
export function CommentCard({
  comment,
  runAt,
  note,
  className = "",
}: {
  comment: Pick<Comment | DocumentComment, "created_by" | "run_id" | "created_label" | "body">;
  runAt: ComponentProps<typeof AgentMark>["at"];
  note?: ReactNode;
  className?: string;
}) {
  const { data: me } = useMe();
  const name = comment.created_by?.display_name ?? "Someone";
  const own = comment.created_by != null && comment.created_by.id === me?.user.id;
  return (
    <li
      className={`flex flex-col gap-1 rounded-lg border px-3 py-2 ${className} ${comment.run_id ? "border-agent/30 bg-agent-soft/50" : "border-line bg-sunken"}`}
    >
      <p className="text-xs text-muted">
        {comment.run_id ? (
          <AgentMark runId={comment.run_id} at={runAt} who={own ? "Your agent" : `${name}'s agent`} />
        ) : (
          <span className="font-semibold text-ink">{name}</span>
        )}{" "}
        · {comment.created_label}
        {note}
      </p>
      <Markdown text={comment.body} />
    </li>
  );
}

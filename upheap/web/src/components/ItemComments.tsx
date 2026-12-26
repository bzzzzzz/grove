import { useRef, useState } from "react";
import { Button } from "react-aria-components";

import type { HeapRef } from "../api/client";
import type { Item } from "../api/schema";
import { useAddComment } from "../api/queries/comments";
import { compactButtonClass, editorBoxClass, focusClass } from "./buttons";
import { CommentCard } from "./CommentCard";
import { ItemLink } from "./ItemLink";
import { InlineError } from "./ErrorText";
import { LazyMarkdownEditor } from "@grove/web-shared/LazyMarkdownEditor";
import type { MarkdownEditorHandle } from "@grove/web-shared/MarkdownEditor";
import { useFocusAfterRender } from "./useFocusAfterRender";
import { Saving } from "@grove/web-shared/ui/Saving";
import { sectionHeadingClass, sectionClass } from "./sectionHeading";

/**
 * An item's comments (ux.md, The item §18): the thread under the context, oldest first, at every width and always
 * open, and under it a field to add one when the server offers `comment`. A comment is never changed or deleted, so a
 * row has no controls, and its text is shown as Markdown (ux.md, Markdown text). Nothing is fetched here: `item` is a
 * single-item response, the only kind that carries the comments; a list row has `comments: null`, which reads as none.
 * Nothing is rendered when there are none and the caller may not add one.
 *
 * The draft lives in this component's state, apart from the item, so a refetch or another edit saving the item never
 * touches what is typed. It clears only once the server has taken the comment, which then shows from the item the
 * server answered with.
 */
export function ItemComments({ heapRef, item }: { heapRef: HeapRef; item: Item }) {
  const add = useAddComment(heapRef, item.key);
  const [draft, setDraft] = useState("");
  const [message, setMessage] = useState("");
  const fieldRef = useRef<MarkdownEditorHandle>(null);
  const focusAfterRender = useFocusAfterRender();
  const comments = item.comments ?? [];
  // A refusal refetches the item, which may no longer offer `comment` (the heap was archived meanwhile): the form
  // stays while the error does, so the typed text and the reason don't vanish together.
  const canComment = item.allowed_actions.includes("comment") || add.isError;

  if (comments.length === 0 && !canComment) return null;

  const send = () => {
    if (draft.trim() === "" || add.isPending) return;
    setMessage("");
    add.mutate(
      { body: draft },
      {
        onSuccess: () => {
          setDraft("");
          setMessage("Comment added");
          focusAfterRender(() => fieldRef.current);
        },
      },
    );
  };

  return (
    <section aria-label="Comments" className={sectionClass}>
      <h3 className={sectionHeadingClass}>{comments.length > 0 ? `Comments ${comments.length}` : "Comments"}</h3>
      {comments.length > 0 && (
        <ul className="flex flex-col gap-2">
          {comments.map((comment) => (
            <CommentCard
              key={comment.number}
              comment={comment}
              note={
                comment.from_item && (
                  <>
                    {" · from "}
                    <ItemLink row={{ heap: comment.from_item.heap, item: comment.from_item }} />
                  </>
                )
              }
              runAt={item.runs?.some((run) => run.id === comment.run_id) ? { ...heapRef, item: item.key } : null}
            />
          ))}
        </ul>
      )}
      <span role="status" className="sr-only">
        {message}
      </span>
      {canComment && (
        <form
          className="flex flex-col gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            send();
          }}
        >
          <LazyMarkdownEditor
            ref={fieldRef}
            aria-label="Add a comment"
            placeholder="Add a comment"
            value={draft}
            onChange={(value) => {
              setDraft(value);
              // Without the offer the error is what keeps the form, so it stays until the pane closes.
              if (add.isError && item.allowed_actions.includes("comment")) add.reset();
            }}
            className={editorBoxClass}
          />
          <InlineError error={add.error} />
          <Button
            type="submit"
            isPending={add.isPending}
            isDisabled={draft.trim() === ""}
            className={`${compactButtonClass.primary} ${focusClass} max-sm:min-h-11 max-sm:w-full sm:self-end`}
          >
            <Saving pending={add.isPending} />
            Comment
          </Button>
        </form>
      )}
    </section>
  );
}

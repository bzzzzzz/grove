import { ApiProblem } from "../api/client";
import { RequestId } from "./RequestId";

/** What to tell the user when an edit didn't reach the server, by `code`. Shared with the item messages. */
export const NETWORK_EDIT_MESSAGES: Record<string, string> = {
  offline: "You're offline, so this wasn't saved.",
  unreachable: "Couldn't reach the server, so this wasn't saved.",
};

/**
 * What to tell the user for problem codes they can act on, by `code`, or by `code.field` where the field changes the
 * words. Anything else shows the server's title.
 */
const MESSAGES: Record<string, string> = {
  version_conflict: "Someone else changed this. It now shows their version.",
  heap_archived: "This heap is archived, so it can't be changed. Unarchive it first.",
  field_empty: "A name can't be empty.",
  weight_out_of_range: "The weight goes from 0 to 100.",
  handle_taken: "That's taken. Pick another.",
  invalid_handle: "Use lowercase letters, digits and single dashes, starting with a letter.",
  personal_team: "A personal team is yours alone, so its link stays the same.",
  // The heap's Links card. An address is also a run's or review's link, so its words are generic.
  "field_empty.url": "An address can't be empty.",
  "invalid_fields.url": "An address must start with https:// or http://.",
  "field_empty.link_name": "Each link needs a name.",
  "field_too_long.link_name": "A link name can have at most 200 characters.",
  "field_not_single_line.link_name": "A link name must be one line.",
  duplicate_link_name: "Two links have the same name.",
  // The Tokens card's token form.
  "invalid_fields.name": "Use at most 64 characters, without line breaks.",
  ...NETWORK_EDIT_MESSAGES,
};

export function problemMessage(error: Error): string {
  const message =
    (error instanceof ApiProblem && (MESSAGES[`${error.code}.${error.field}`] ?? MESSAGES[error.code])) ||
    error.message;
  // A handle the server would take, such as `my-team` for `My-Team`.
  return error instanceof ApiProblem && error.hint ? `${message} Try “${error.hint}”.` : message;
}

/** `className` is the text colour, which a page in the design tokens sets. */
export function ProblemText({
  error,
  className = "text-red-700 dark:text-red-400",
}: {
  error: Error | null;
  className?: string;
}) {
  if (!error) return null;
  return (
    <>
      <p role="alert" className={`basis-full text-sm ${className}`}>
        {problemMessage(error)}
      </p>
      <RequestId error={error} />
    </>
  );
}

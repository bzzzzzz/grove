import { Centred } from "@grove/web-shared/ui/states";

import { itemProblem } from "./itemProblems";
import { ErrorLine, RequestId } from "./RequestId";

/** Why something couldn't be loaded, in its place. `className` is the text colour and the space around it. */
export function PageError({
  error,
  message = error?.message,
  className = "py-16 text-overdue-ink",
}: {
  error: Error | null;
  message?: string | undefined;
  className?: string;
}) {
  return (
    <>
      <p role="alert" className={`text-center ${className}`}>
        {message}
      </p>
      <RequestId error={error} className="justify-center" />
    </>
  );
}

/** In place of what hasn't loaded: why not, or that it is on its way. */
export function NotLoaded({ error }: { error: Error | null }) {
  return error ? <PageError error={error} /> : <Centred>Loading…</Centred>;
}

/** Why a change to an item failed, or with `message` anything else, beside what was pressed. */
export function InlineError({
  error,
  message,
  className = "",
}: {
  error: Error | null | undefined;
  message?: string | null | undefined;
  className?: string;
}) {
  return (
    error && (
      <ErrorLine error={error} message={message ?? itemProblem(error)} className={`text-overdue-ink ${className}`} />
    )
  );
}

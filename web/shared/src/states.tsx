// How a page says it is loading, or that something failed, as Upheap's pages do.
import type { ReactNode } from "react";

import { ApiError } from "./http";

export function Centred({ children }: { children: ReactNode }) {
  return <p className="py-16 text-center text-muted">{children}</p>;
}

/** An error as the server or `grove` said it. */
export function ErrorText({ error }: { error: Error }) {
  const message = error instanceof ApiError ? error.message : "Something went wrong.";
  return (
    <p role="alert" className="py-16 text-center text-overdue-ink">
      {message}
    </p>
  );
}

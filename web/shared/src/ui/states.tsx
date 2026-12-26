// How a page says it is loading, or that something failed, as Upheap's pages do.
import type { ReactNode } from "react";

import { messageOf } from "../http";

export function Centred({ children }: { children: ReactNode }) {
  return <p className="py-16 text-center text-muted">{children}</p>;
}

/** An error as the server or `grove` said it. */
export function ErrorText({ error }: { error: Error }) {
  return (
    <p role="alert" className="py-16 text-center text-overdue-ink">
      {messageOf(error)}
    </p>
  );
}

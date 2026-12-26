import type { ReactNode, RefObject } from "react";

/** A section of the Account page: a card with its heading. */
export function AccountCard({
  id,
  title,
  heading,
  children,
}: {
  id: string;
  title: string;
  /** Set where the heading takes the focus from what the card no longer has. */
  heading?: RefObject<HTMLHeadingElement | null>;
  children: ReactNode;
}) {
  return (
    <section aria-labelledby={id} className="rounded-[14px] border border-line bg-surface p-5">
      <h2 id={id} ref={heading} tabIndex={heading && -1} className="text-base font-semibold">
        {title}
      </h2>
      {children}
    </section>
  );
}

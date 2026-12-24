import type { ReactNode } from "react";

import { Logo } from "../components/Logo";

/** The card the page for a visitor with no session, and the pages a link opens, sit on: under the Upheap mark. */
export function AuthCard({ children }: { children: ReactNode }) {
  return (
    <main className="min-h-dvh bg-surface px-5 pt-[72px] pb-4 sm:bg-canvas sm:px-4 sm:pt-16">
      <div className="flex flex-col gap-4 sm:mx-auto sm:w-[380px] sm:rounded-2xl sm:border sm:border-line sm:bg-surface sm:p-7">
        <h1 className="flex items-center gap-2 text-lg font-semibold sm:text-base">
          <Logo className="size-6 text-accent sm:size-[22px]" />
          Upheap
        </h1>
        {children}
      </div>
    </main>
  );
}

/** The card's main button: 52 px on a phone, 44 px beyond. */
export const authButtonClass =
  "flex h-[52px] w-full items-center justify-center gap-2 rounded-[14px] bg-ink text-base font-semibold text-surface disabled:not-aria-busy:opacity-40 sm:h-11 sm:rounded-[10px] sm:text-sm";

/** What a visitor with no session is told: the one way in. */
export function SignedOutLine() {
  return (
    <p role="status" className="text-sm text-ink-soft">
      You're signed out. Run <code className="font-mono text-ink">grove upheap open</code> to open Upheap signed in.
    </p>
  );
}

/** The page a visitor with no session sees, wherever they came to. */
export function SignedOutPage() {
  return (
    <AuthCard>
      <SignedOutLine />
    </AuthCard>
  );
}

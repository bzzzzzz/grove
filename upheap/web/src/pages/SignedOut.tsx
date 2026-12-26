import { Logo } from "../components/Logo";

/** The page a visitor with no session sees, wherever they came to: a card that tells them the one way in. */
export function SignedOutPage() {
  return (
    <main className="min-h-dvh bg-surface px-5 pt-[72px] pb-4 sm:bg-canvas sm:px-4 sm:pt-16">
      <div className="flex flex-col gap-4 sm:mx-auto sm:w-[380px] sm:rounded-2xl sm:border sm:border-line sm:bg-surface sm:p-7">
        <h1 className="flex items-center gap-2 text-lg font-semibold sm:text-base">
          <Logo className="size-6 text-accent sm:size-[22px]" />
          Upheap
        </h1>
        <p role="status" className="text-sm text-ink-soft">
          You're signed out. Run <code className="font-mono text-ink">grove upheap open</code> to open Upheap signed in.
        </p>
      </div>
    </main>
  );
}

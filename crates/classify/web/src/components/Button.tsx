// A step, with the key that does the same.
import type { ComponentProps } from "react";

export function Button({
  keys,
  main = false,
  children,
  ...button
}: { keys: string; main?: boolean } & ComponentProps<"button">) {
  const look = main
    ? "border-accent bg-accent/20 text-accent-ink hover:bg-accent/30"
    : "border-line-strong bg-surface text-ink-soft hover:text-ink";
  return (
    <button
      type="button"
      {...button}
      className={`flex h-9 items-center gap-2 rounded-lg border px-3 text-sm font-medium disabled:opacity-50 pointer-coarse:h-11 ${look}`}
    >
      {children}
      <kbd aria-hidden="true" className="font-sans text-[11px] opacity-70 pointer-coarse:hidden">
        {keys}
      </kbd>
    </button>
  );
}

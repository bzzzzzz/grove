import type { ComponentProps } from "react";

/**
 * A button of the reader and the review. `main` is for the one a person most likely wants, `keys` says its keys where
 * there is a keyboard, and `small` is for one beside a title.
 */
export function Button({
  keys,
  main = false,
  small = false,
  className = "",
  children,
  ...button
}: { keys?: string; main?: boolean; small?: boolean } & ComponentProps<"button">) {
  const look = main
    ? "border-accent bg-accent/20 text-accent-ink enabled:hover:bg-accent/30"
    : "border-line-strong bg-surface text-ink-soft hover:text-ink";
  const size = small ? "h-8 shrink-0 gap-1.5 px-2.5" : "h-9 gap-2 px-3";
  return (
    <button
      type="button"
      {...button}
      className={`flex items-center rounded-lg border text-sm font-medium disabled:opacity-50 pointer-coarse:h-11 ${size} ${look} ${className}`}
    >
      {children}
      {keys !== undefined && (
        <kbd aria-hidden="true" className="font-sans text-[11px] opacity-70 pointer-coarse:hidden">
          {keys}
        </kbd>
      )}
    </button>
  );
}

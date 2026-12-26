import type { ComponentProps } from "react";

/** A field for code or data, where a corrected word would be a mistake. `className` adds its border and height. */
export function CodeField({ className = "", ...field }: ComponentProps<"textarea">) {
  return (
    <textarea
      spellCheck={false}
      autoCapitalize="off"
      autoCorrect="off"
      autoFocus
      {...field}
      className={`w-full rounded-lg border bg-surface p-3 font-mono text-[13px] leading-relaxed ${className}`}
    />
  );
}

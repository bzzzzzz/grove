// The buttons of every page (ux.md, Parts): four looks by what the press does, and one with only an icon.
import type { ComponentProps, ReactNode } from "react";

import { Key } from "./Key";

/**
 * What a press does. `main` is the one a person most likely wants, one on a screen. `danger` confirms what can't be
 * undone; `dangerBordered` and `dangerQuiet` lead to that question, or end something that needs none.
 */
export type ButtonLook = "main" | "bordered" | "quiet" | "danger" | "dangerBordered" | "dangerQuiet";

/** One that saves is busy, not disabled, and so isn't faded. A finger gets 44 px. */
const base =
  "inline-flex shrink-0 cursor-pointer items-center justify-center rounded-lg border text-sm font-medium disabled:cursor-default disabled:not-aria-busy:opacity-40 pointer-coarse:min-h-11";

const looks: Record<ButtonLook, string> = {
  main: "border-transparent bg-ink font-semibold text-surface",
  bordered: "border-line-strong bg-surface text-ink enabled:hover:bg-sunken",
  quiet: "border-transparent text-ink-soft enabled:hover:text-ink",
  danger: "border-transparent bg-overdue-ink font-semibold text-surface",
  dangerBordered: "border-line-strong bg-surface text-overdue-ink enabled:hover:bg-sunken",
  dangerQuiet: "border-transparent text-overdue-ink enabled:hover:bg-overdue-soft",
};

/** The classes of a button, for what is one without being a `<button>`: a link, or a control of React Aria. */
export function buttonClass(look: ButtonLook = "bordered", { small = false }: { small?: boolean } = {}): string {
  return `${base} ${small ? "min-h-8 gap-1.5 px-2.5" : "min-h-9 gap-2 px-3"} ${looks[look]}`;
}

/** A button. `keys` says its keys where there is a keyboard, and `small` is for one beside a title. */
export function Button({
  look = "bordered",
  small = false,
  keys,
  className = "",
  children,
  ...button
}: { look?: ButtonLook; small?: boolean; keys?: string } & ComponentProps<"button">) {
  return (
    <button type="button" {...button} className={`${buttonClass(look, { small })} ${className}`}>
      {children}
      {keys !== undefined && (
        <Key onInk={look === "main" || look === "danger"} className="pointer-coarse:hidden">
          {keys}
        </Key>
      )}
    </button>
  );
}

/** The classes of a square button with only an icon: 36 px, 44 to a finger. */
export const iconButtonClass =
  "flex size-9 shrink-0 cursor-pointer items-center justify-center rounded-lg text-ink-soft hover:bg-line/60 hover:text-ink disabled:cursor-default disabled:opacity-40 pointer-coarse:size-11";

/** A button with only an icon, which `label` names for a screen reader. */
export function IconButton({
  label,
  className = "",
  children,
  ...button
}: { label: string; children: ReactNode } & Omit<ComponentProps<"button">, "aria-label">) {
  return (
    <button type="button" {...button} aria-label={label} className={`${iconButtonClass} ${className}`}>
      {children}
    </button>
  );
}

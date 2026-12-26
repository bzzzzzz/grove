// The buttons of every page (ux.md, Parts): four looks by what the press does, and one with only an icon.
import type { ComponentProps, ReactNode } from "react";

import { Key } from "./Key";

/**
 * What a press does. `main` is the one a person most likely wants, one on a screen. `danger` confirms what can't be
 * undone; `dangerBordered` and `dangerQuiet` lead to that question, or end something that needs none.
 */
export type ButtonLook = "main" | "bordered" | "quiet" | "danger" | "dangerBordered" | "dangerQuiet";

/**
 * One that saves is busy, not disabled, and so isn't faded. A finger gets 44 px. The padding above and below is for
 * words that take two lines; the least height is what makes one line 36 px.
 */
const base =
  "inline-flex cursor-pointer items-center justify-center rounded-lg border py-1 text-sm font-medium disabled:cursor-default disabled:not-aria-busy:opacity-40 pointer-coarse:min-h-11";

/** No look goes by `enabled:`, as a link that looks like a button is never that. */
const looks: Record<ButtonLook, string> = {
  main: "border-transparent bg-ink px-3.5 font-semibold text-surface",
  bordered: "border-line-strong bg-surface px-3 text-ink hover:bg-sunken",
  quiet: "border-transparent px-3 text-ink-soft hover:text-ink",
  danger: "border-transparent bg-overdue-ink px-3.5 font-semibold text-surface",
  dangerBordered: "border-line-strong bg-surface px-3 text-overdue-ink hover:bg-sunken",
  dangerQuiet: "border-transparent px-3 text-overdue-ink hover:bg-overdue-soft",
};

/** The classes of a button, for what is one without being a `<button>`: a link, or a control of React Aria. */
export function buttonClass(look: ButtonLook = "bordered", { small = false }: { small?: boolean } = {}): string {
  return `${base} ${small ? "min-h-8 shrink-0 gap-1.5" : "min-h-9 gap-2"} ${looks[look]}`;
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
  "inline-flex size-9 shrink-0 cursor-pointer items-center justify-center rounded-lg text-ink-soft hover:bg-line/60 hover:text-ink disabled:cursor-default disabled:opacity-40 pointer-coarse:size-11";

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

const sheetLooks = {
  main: "bg-ink font-semibold text-surface",
  danger: "bg-overdue-ink font-semibold text-surface",
  bordered: "border border-line text-ink",
};

/** A button of a phone's sheet: as wide as the sheet and 52 px tall, one under the other. */
export const sheetButtonClass = (look: keyof typeof sheetLooks) =>
  `flex min-h-13 w-full cursor-pointer items-center justify-center gap-2 rounded-xl text-[15px] disabled:cursor-default disabled:not-aria-busy:opacity-40 ${sheetLooks[look]}`;

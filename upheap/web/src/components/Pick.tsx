import type { ReactNode } from "react";
import { Checkbox, Radio } from "react-aria-components";

import { focusClass } from "./buttons";

const pickClass = `group flex min-h-9 items-center gap-2 ${focusClass} pointer-coarse:min-h-11`;
const boxClass =
  "flex size-5 shrink-0 items-center justify-center border border-line-strong bg-surface group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-accent group-data-[selected]:border-ink group-data-[selected]:bg-ink";

/** The words of a choice after its box, which has a mark in it once it is picked. */
function Picked({
  isSelected,
  box,
  mark,
  children,
}: {
  isSelected: boolean;
  box: string;
  mark: string;
  children: ReactNode;
}) {
  return (
    <>
      <span aria-hidden="true" className={`${boxClass} ${box}`}>
        {isSelected && <span className={`size-2 ${mark} bg-surface`} />}
      </span>
      {children}
    </>
  );
}

/** One choice of a radio group: a round box, filled once it is picked, and the words. */
export function PickRadio({
  value,
  size = "text-base",
  children,
}: {
  value: string;
  size?: "text-base" | "text-sm";
  children: ReactNode;
}) {
  return (
    <Radio value={value} className={`${pickClass} ${size}`}>
      {({ isSelected }) => (
        <Picked isSelected={isSelected} box="rounded-full" mark="rounded-full">
          {children}
        </Picked>
      )}
    </Radio>
  );
}

/** One choice of a checkbox group: as `PickRadio`, with a square box. */
export function PickCheckbox({ value, children }: { value: string; children: ReactNode }) {
  return (
    <Checkbox value={value} className={`${pickClass} text-base`}>
      {({ isSelected }) => (
        <Picked isSelected={isSelected} box="rounded-md" mark="rounded-sm">
          {children}
        </Picked>
      )}
    </Checkbox>
  );
}

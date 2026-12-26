import { ChevronRight } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "react-aria-components";

import { focusClass, textButtonClass } from "./buttons";

/** A quiet button that folds something open and shut. */
export function FoldButton({ open, onToggle, children }: { open: boolean; onToggle: () => void; children: ReactNode }) {
  return (
    <Button
      onPress={onToggle}
      aria-expanded={open}
      data-details=""
      className={`${textButtonClass} gap-1 ${focusClass}`}
    >
      <ChevronRight
        aria-hidden="true"
        className={`size-3.5 transition-transform motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
      />
      {children}
    </Button>
  );
}

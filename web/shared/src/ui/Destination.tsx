// Where a graph's files go when something is handed over (ux.md, The destination): the same words and the same mark
// wherever it is said.
import { ArrowUpRight, CircleMinus, Lock } from "lucide-react";

/** As `grove` works it out: a model on this computer, a command that may send them on, or nobody. */
export type Destination = { kind: "stays"; on?: string } | { kind: "goes"; to: string } | { kind: "nothing" };

/** The words, which start small so that they can follow a graph's name. */
export function destinationText(destination: Destination): string {
  switch (destination.kind) {
    case "stays":
      return `stays on ${destination.on ?? "this computer"}`;
    case "goes":
      return `goes to ${destination.to}`;
    case "nothing":
      return "nothing is sent";
  }
}

const marks = {
  stays: { Icon: Lock, colour: "text-done" },
  goes: { Icon: ArrowUpRight, colour: "text-accent" },
  nothing: { Icon: CircleMinus, colour: "text-muted" },
};

/** The mark and the words. The mark is decoration: the words say it all. */
export function DestinationMark({ destination, className = "" }: { destination: Destination; className?: string }) {
  const { Icon, colour } = marks[destination.kind];
  return (
    <span className={`inline-flex items-center gap-1.5 ${className}`}>
      <Icon aria-hidden="true" className={`size-3.5 shrink-0 ${colour}`} />
      {destinationText(destination)}
    </span>
  );
}

/** The line across a list at `y`, where the row being dragged would land. */
export function DropLine({ y }: { y: number }) {
  return (
    <li aria-hidden="true" className="pointer-events-none absolute inset-x-0 h-0.5 bg-accent" style={{ top: y - 1 }} />
  );
}

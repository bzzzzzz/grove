import { Link } from "@tanstack/react-router";

import type { HeapRef } from "../api/client";
import { useHeapSuggestions } from "../api/queries/suggestions";
import { textLinkClass } from "./buttons";
import { plural } from "./words";

/** Above a heap's list, when agents suggest changes to its context or links: how many, with the way to answer them. */
export function SuggestionsLink({ heapRef }: { heapRef: HeapRef }) {
  const count = useHeapSuggestions(heapRef).length;
  if (count === 0) return null;
  return (
    <p className="my-3 text-sm">
      <Link
        to="/teams/$team/heaps/$heap/settings/context"
        params={heapRef}
        className={`${textLinkClass} pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:items-center`}
      >
        {plural(count, "suggested change")} to this heap
      </Link>
    </p>
  );
}

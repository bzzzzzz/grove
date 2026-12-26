import { Link } from "@tanstack/react-router";

import { textLinkClass } from "./buttons";
import { heapOf } from "../api/client";

/** An item's title as the link that opens it, in a row of a page of its own, such as Waiting for me. */
export function ItemLink({
  row,
  search,
}: {
  row: { heap: { team_slug: string; slug: string }; item: { key: string; title: string } };
  search?: { full: 1 };
}) {
  return (
    <Link
      to="/teams/$team/heaps/$heap/items/$item"
      params={{ ...heapOf(row), item: row.item.key }}
      search={search}
      // Closing the item goes back here, not to the heap's list.
      state={(prev) => ({ ...prev, closesBack: true })}
      // What closing the item focuses on the way back (`focusRowOf`), as a list row's link is.
      data-row-link={row.item.key}
      // A finger gets a 44 px target: padding on an inline link grows what it catches without changing the line, so a
      // long title still wraps in place.
      className={`font-medium ${textLinkClass} pointer-coarse:py-4`}
    >
      {row.item.title}
    </Link>
  );
}

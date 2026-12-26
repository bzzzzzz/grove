/** How many items match the search of a list, for a screen reader, while there is one. */
export function MatchCount({ search, shown }: { search: string; shown: number }) {
  return (
    search.trim() !== "" && (
      <p role="status" className="sr-only">
        {shown === 1 ? "1 item matches" : `${shown} items match`}
      </p>
    )
  );
}

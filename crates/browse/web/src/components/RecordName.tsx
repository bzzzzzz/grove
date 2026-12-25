import { isFile, type Child } from "../api";

/** A record's title on one line, a file's with its extension, which stays in view when the title is cut short. The link
 * around it is labelled with `fullName`, as the two parts read as two words. */
export function RecordName({ child }: { child: Child }) {
  return (
    <span className="flex min-w-0">
      <span className="truncate">{child.title}</span>
      {isFile(child) && child.extension && <span className="shrink-0 text-muted">.{child.extension}</span>}
    </span>
  );
}

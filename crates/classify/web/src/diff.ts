// What changed between two texts, line by line.

export interface Line {
  kind: "same" | "gone" | "new";
  text: string;
}

/** Above this many pairs of lines comparing them would hold the page up. */
const MOST = 4_000_000;

/** The lines of both texts in order, or null when they are too long to compare. */
export function diffLines(before: string, after: string): Line[] | null {
  const old = before.split("\n");
  const now = after.split("\n");
  let start = 0;
  while (start < old.length && start < now.length && old[start] === now[start]) start++;
  let end = 0;
  while (end < old.length - start && end < now.length - start && old.at(-1 - end) === now.at(-1 - end)) end++;
  const a = old.slice(start, old.length - end);
  const b = now.slice(start, now.length - end);
  if (a.length * b.length > MOST) return null;

  // The length of the longest common run of lines from each pair on.
  const width = b.length + 1;
  const common = new Uint32Array((a.length + 1) * width);
  const at = (i: number, j: number) => common[i * width + j] ?? 0;
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      common[i * width + j] = a[i] === b[j] ? at(i + 1, j + 1) + 1 : Math.max(at(i + 1, j), at(i, j + 1));
    }
  }
  const same = (text: string): Line => ({ kind: "same", text });
  const lines = old.slice(0, start).map(same);
  let [i, j] = [0, 0];
  while (i < a.length || j < b.length) {
    const [left, right] = [a[i], b[j]];
    if (left !== undefined && left === right) {
      lines.push(same(left));
      i++;
      j++;
    } else if (left !== undefined && (right === undefined || at(i + 1, j) >= at(i, j + 1))) {
      lines.push({ kind: "gone", text: left });
      i++;
    } else if (right !== undefined) {
      lines.push({ kind: "new", text: right });
      j++;
    }
  }
  return [...lines, ...old.slice(old.length - end).map(same)];
}

/** Runs of lines that stayed, longer than twice `around`, cut to that many beside a change; `null` is what was cut. */
export function foldSame(lines: Line[], around = 3): (Line | null)[] {
  const isNear = lines.map(() => false);
  lines.forEach((line, index) => {
    if (line.kind === "same") return;
    for (let near = Math.max(0, index - around); near <= Math.min(lines.length - 1, index + around); near++) {
      isNear[near] = true;
    }
  });
  const folded: (Line | null)[] = [];
  lines.forEach((line, index) => {
    if (isNear[index]) folded.push(line);
    else if (folded.at(-1) !== null) folded.push(null);
  });
  return folded;
}

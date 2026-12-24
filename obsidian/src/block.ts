// The block of metadata at the top of a note, between two lines of `+++`.

export interface Block {
  /** What is between the two lines. */
  text: string;
  /** The line of the closing `+++`, the opening one being line 0. */
  lastLine: number;
  /** Where the closing line ends, without its line break. */
  end: number;
}

export function findBlock(note: string): Block | undefined {
  // As `grove` reads it: the lines are `+++` and nothing else.
  const found = /^\+\+\+\r?\n((?:[^\n]*\n)*?)\+\+\+(?=\r?\n|$)/.exec(note);
  if (!found) {
    return undefined;
  }
  const [whole, text = ""] = found;
  return { text, lastLine: whole.split("\n").length - 1, end: whole.length };
}

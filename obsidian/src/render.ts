// Values and links as elements. What a graph holds is always set as text: it may come from anywhere.

import type { RecordView } from "./tg.ts";
import type { Shown } from "./value.ts";

/** Opens the record a link leads to. */
export type Follow = (ref: string, event: MouseEvent) => void;

export function renderValue(parent: HTMLElement, shown: Shown, follow: Follow): void {
  switch (shown.kind) {
    case "text":
      parent.createSpan({ text: shown.text });
      break;
    case "url":
      parent.createEl("a", { text: shown.url, href: shown.url, cls: "external-link" });
      break;
    case "link":
      if (shown.ref === undefined) {
        parent.createSpan({ text: shown.label });
      } else {
        renderLink(parent, shown.ref, shown.label, follow);
      }
      renderNote(parent, shown.note);
      break;
    case "source":
      renderValue(parent, shown.at, follow);
      renderNote(parent, shown.what);
      break;
    case "list":
      shown.items.forEach((item, position) => {
        if (position > 0) {
          parent.appendText(", ");
        }
        renderValue(parent, item, follow);
      });
      break;
    case "group": {
      // Closed, as a group may be long and is seldom what one looks for.
      const details = parent.createEl("details");
      details.createEl("summary", { text: shown.fields.map(([name]) => name).join(", ") });
      for (const [name, value] of shown.fields) {
        const line = details.createDiv();
        line.createSpan({ text: `${name}: `, cls: "typed-graph-quiet" });
        renderValue(line, value, follow);
      }
    }
  }
}

export function renderLink(parent: HTMLElement, ref: string, label: string, follow: Follow): void {
  const link = parent.createEl("a", { text: label, href: "#", cls: "internal-link", title: ref });
  link.addEventListener("click", (event) => {
    event.preventDefault();
    // Obsidian would open the link as one to a note.
    event.stopPropagation();
    follow(ref, event);
  });
}

export function renderNote(parent: HTMLElement, note: string | undefined): void {
  if (note !== undefined) {
    parent.createSpan({ text: ` ${note}`, cls: "typed-graph-quiet" });
  }
}

/** The parts of a record an agent wrote and nobody has confirmed, less those marked on screen so far. */
export class Marks {
  private readonly unmarked: Set<string>;

  constructor(record?: RecordView) {
    this.unmarked = new Set(record?.origin?.unconfirmed ?? []);
  }

  /** Says beside a part of the record that it isn't confirmed, when it or something in it isn't. */
  mark(element: HTMLElement, part: string): void {
    const found = this.rest().filter((name) => name === part || name.startsWith(`${part}.`));
    if (found.length === 0) {
      return;
    }
    for (const name of found) {
      this.unmarked.delete(name);
    }
    element.createSpan({
      text: "not confirmed",
      cls: "typed-graph-unconfirmed",
      title: "An agent wrote this, and nobody has confirmed it",
    });
  }

  rest(): string[] {
    return [...this.unmarked];
  }
}

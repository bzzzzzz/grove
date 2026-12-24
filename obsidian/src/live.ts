// An answer of `grove` on screen, asked for again whenever the vault changes.

import { TgError } from "./tg.ts";

export class Live<T> {
  private readonly element: HTMLElement;
  private readonly render: (answer: T) => void;
  /** The answer on screen. */
  private shown: string | undefined;
  private stale: HTMLElement | undefined;
  /** Counts what was asked, so that an answer that comes late isn't shown. */
  private asked = 0;

  /** `render` fills the element, which is empty by then. */
  constructor(element: HTMLElement, render: (answer: T) => void) {
    this.element = element;
    this.render = render;
  }

  /**
   * Shows the answer, and leaves the screen alone when it is the one there: what the person opened or scrolled stays.
   * When there is none, the one before stays too, said to be old, unless what it was about isn't there any more.
   */
  async refresh(ask: () => Promise<T>): Promise<void> {
    const asked = ++this.asked;
    try {
      const answer = await ask();
      if (asked !== this.asked) {
        return;
      }
      this.stale?.remove();
      const text = JSON.stringify(answer);
      if (text !== this.shown) {
        this.shown = text;
        this.element.empty();
        this.render(answer);
      }
    } catch (error) {
      if (asked !== this.asked) {
        return;
      }
      const { message } = error as Error;
      const isGone = error instanceof TgError && error.code === "not_found";
      this.stale?.remove();
      if (this.shown === undefined || isGone) {
        this.clear();
        this.element.createEl("p", { text: message, cls: "typed-graph-quiet" });
      } else {
        this.stale = this.element.createEl("p", {
          text: `This may be out of date: ${message}`,
          cls: "typed-graph-warning",
          prepend: true,
        });
      }
    }
  }

  /** Empties it, for an answer about something else. */
  clear(): void {
    this.shown = undefined;
    this.element.empty();
  }
}

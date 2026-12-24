// The block at the top of a note as a box of its type and fields, in the editor and in reading view.

import { type EditorState, type Extension, type Range, StateField, type Transaction } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, WidgetType } from "@codemirror/view";
import {
  MarkdownRenderChild,
  MarkdownRenderer,
  type MarkdownPostProcessorContext,
  type TFile,
  editorInfoField,
  editorLivePreviewField,
} from "obsidian";
import { type Block, findBlock } from "./block.ts";
import { Live } from "./live.ts";
import type TypedGraphPlugin from "./main.ts";
import { type Follow, Marks, renderValue } from "./render.ts";
import { type RecordView, TgError, get } from "./tg.ts";
import { readValue } from "./value.ts";

/** A note's block. It is shown as it is written while `grove` has no record of the note. */
class Box extends MarkdownRenderChild {
  private readonly plugin: TypedGraphPlugin;
  /** A file rather than its path, as it may be renamed or moved. */
  private readonly file: TFile;
  private readonly text: string;
  private readonly live: Live<RecordView | null>;
  private hasRecord = false;

  constructor(element: HTMLElement, plugin: TypedGraphPlugin, file: TFile, text: string) {
    super(element);
    this.plugin = plugin;
    this.file = file;
    this.text = text;
    element.addClass("typed-graph-box");
    this.live = new Live(element, (record) => {
      this.render(record);
    });
  }

  override onload(): void {
    this.registerEvent(this.plugin.changes.on("change", () => void this.refresh()));
    void this.refresh();
  }

  private async refresh(): Promise<void> {
    await this.live.refresh(async () => {
      const place = this.plugin.locate(this.file.path);
      if (!place) {
        return null;
      }
      try {
        const record = await get(place.root, place.ref);
        this.hasRecord = true;
        return record;
      } catch (error) {
        // A record on screen stays there, said to be old.
        if (this.hasRecord && !(error instanceof TgError && error.code === "not_found")) {
          throw error;
        }
        return null;
      }
    });
  }

  private render(record: RecordView | null): void {
    if (!record) {
      this.containerEl.createEl("pre", { text: this.text });
      return;
    }
    const root = this.plugin.locate(this.file.path)?.root ?? "";
    const follow: Follow = (ref, event) => void this.plugin.follow(root, ref, event);
    const marks = new Marks(record);
    const problems = record.problems.filter(({ field }) => field !== "content");
    const renderProblems = () => {
      for (const { level, message } of problems) {
        this.containerEl.createDiv({ text: message, cls: `typed-graph-${level}` });
      }
    };
    if (problems.some(({ code, field }) => code === "files.invalid_metadata" && field === undefined)) {
      // `grove` read nothing of it, so there are no fields to show.
      this.containerEl.createEl("pre", { text: this.text });
      renderProblems();
      return;
    }
    const list = this.containerEl.createEl("dl");
    const add = (name: string, value: unknown) => {
      list.createEl("dt", { text: name });
      const cell = list.createEl("dd");
      renderValue(cell, readValue(value), follow);
      marks.mark(cell, name);
    };

    add("type", record.resolved.name);
    // Any record has a title; it is shown when the note gives it one.
    if (/^title\s*=/m.test(this.text)) {
      add("title", record.title);
    }
    for (const [name, value] of Object.entries(record.fields)) {
      add(name, value);
    }
    const otherParents = record.parent?.slice(1) ?? [];
    if (otherParents.length > 0) {
      add("parent", otherParents);
    }
    for (const name of ["related", "replaces", "sources"] as const) {
      if (record[name]?.length) {
        add(name, record[name]);
      }
    }
    renderProblems();
  }
}

/** Puts the box in a note in reading view, where the block is text in one or more of the note's sections. */
export function showInReading(plugin: TypedGraphPlugin, element: HTMLElement, context: MarkdownPostProcessorContext) {
  const section = context.getSectionInfo(element);
  const block = section && findBlock(section.text);
  const file = plugin.app.vault.getFileByPath(context.sourcePath);
  if (!block || !file || section.lineStart > block.lastLine) {
    return;
  }
  element.empty();
  if (section.lineStart === 0) {
    context.addChild(new Box(element.createDiv(), plugin, file, block.text));
  }
  if (section.lineEnd > block.lastLine) {
    // Text right under the block is one paragraph with it.
    const rest = section.text.split("\n").slice(block.lastLine + 1, section.lineEnd + 1);
    const child = new MarkdownRenderChild(element.createDiv());
    context.addChild(child);
    void MarkdownRenderer.render(plugin.app, rest.join("\n"), child.containerEl, context.sourcePath, child);
  }
}

/** By their elements, as the editor may hand an element on from one widget to an equal one. */
const boxes = new WeakMap<HTMLElement, Box>();

class BoxWidget extends WidgetType {
  private readonly plugin: TypedGraphPlugin;
  private readonly file: TFile;
  private readonly text: string;

  constructor(plugin: TypedGraphPlugin, file: TFile, text: string) {
    super();
    this.plugin = plugin;
    this.file = file;
    this.text = text;
  }

  override eq(other: BoxWidget): boolean {
    return other.file === this.file && other.text === this.text;
  }

  override toDOM(view: EditorView): HTMLElement {
    const element = createDiv({ cls: "typed-graph-in-editor" });
    element.addEventListener("click", (event) => {
      if ((event.target as HTMLElement).closest("a, summary")) {
        return;
      }
      // Into the first line between the two, which shows the text.
      view.dispatch({ selection: { anchor: view.state.doc.line(2).from }, userEvent: "select.pointer" });
      view.focus();
    });
    const box = new Box(element.createDiv(), this.plugin, this.file, this.text);
    box.load();
    boxes.set(element, box);
    return element;
  }

  override destroy(element: HTMLElement): void {
    boxes.get(element)?.unload();
  }
}

interface Shown {
  /** Whether the person is in the block, which then shows as text. */
  isEdited: boolean;
  decorations: DecorationSet;
}

/** Puts the box in the editor, in live preview, unless the cursor is in the block. */
export function showInEditor(plugin: TypedGraphPlugin): Extension {
  const build = (state: EditorState, isEdited: boolean): Shown => {
    const file = state.field(editorInfoField, false)?.file;
    const block = findBlockIn(state);
    const decorations: Range<Decoration>[] = [];
    if (block && file && !isEdited && state.field(editorLivePreviewField, false)) {
      const widget = new BoxWidget(plugin, file, block.text);
      decorations.push(Decoration.replace({ widget, block: true }).range(0, block.end));
    }
    return { isEdited, decorations: Decoration.set(decorations) };
  };
  return StateField.define<Shown>({
    create: (state) => build(state, false),
    update: (shown, transaction) => build(transaction.state, isEdited(shown.isEdited, transaction)),
    provide: (field) => EditorView.decorations.from(field, ({ decorations }) => decorations),
  });
}

function isEdited(before: boolean, transaction: Transaction): boolean {
  const block = findBlockIn(transaction.state);
  if (!block || transaction.state.selection.main.from > block.end) {
    return false;
  }
  // A note opens with the cursor at its start, which isn't the person going there.
  return before || ["select", "input", "delete", "undo", "redo"].some((event) => transaction.isUserEvent(event));
}

function findBlockIn(state: EditorState): Block | undefined {
  // Most notes have none, and this runs at each key.
  return state.doc.line(1).text === "+++" ? findBlock(state.doc.toString()) : undefined;
}

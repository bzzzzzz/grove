// The side panel: the record of the open file.

import { ItemView, TFile, type WorkspaceLeaf } from "obsidian";
import { Live } from "./live.ts";
import type TypedGraphPlugin from "./main.ts";
import { type Follow, Marks, renderLink, renderNote, renderValue } from "./render.ts";
import { type RecordView, TgError, type TypeDeclaration, describe, get } from "./tg.ts";
import { describeField, listTypes } from "./types.ts";
import { readValue } from "./value.ts";

export const PANEL = "typed-graph-record";

/** What the panel shows: a record, and for a folder the types to use in it. */
interface Answer {
  record: RecordView;
  types: [string, TypeDeclaration][];
}

/** A record by where it is, for one with no file to open. */
export interface Place {
  root: string;
  ref: string;
}

export class RecordPanel extends ItemView {
  private readonly plugin: TypedGraphPlugin;
  private readonly live: Live<Answer>;
  /** What the panel is about. A file rather than its path, as it may be renamed or moved. */
  private subject: TFile | Place | undefined;
  /** The graph of the record on screen. */
  private root = "";
  private marks = new Marks();

  constructor(leaf: WorkspaceLeaf, plugin: TypedGraphPlugin) {
    super(leaf);
    this.plugin = plugin;
    this.live = new Live(this.contentEl, (answer) => {
      this.render(answer);
    });
  }

  getViewType(): string {
    return PANEL;
  }

  getDisplayText(): string {
    return "Typed graph";
  }

  override getIcon(): string {
    return "shapes";
  }

  override async onOpen(): Promise<void> {
    this.contentEl.addClass("typed-graph-panel");
    this.registerEvent(this.plugin.changes.on("change", () => void this.refresh()));
    // Without a file, as when the last one is closed, it stays as it is.
    this.registerEvent(this.app.workspace.on("file-open", (file) => void (file && this.show(file))));
    const file = this.app.workspace.getActiveFile();
    if (file) {
      await this.show(file);
    }
  }

  async show(subject: TFile | Place): Promise<void> {
    if (subject !== this.subject) {
      this.subject = subject;
      this.live.clear();
    }
    await this.refresh();
  }

  private async refresh(): Promise<void> {
    const { subject } = this;
    if (subject) {
      await this.live.refresh(() => this.ask(subject));
    }
  }

  private async ask(subject: TFile | Place): Promise<Answer> {
    const place = subject instanceof TFile ? this.plugin.locate(subject.path) : subject;
    if (!place) {
      throw new TgError("This file isn't in a typed graph.", "not_found");
    }
    this.root = place.root;
    try {
      const record = await get(place.root, place.ref);
      const isFolder = !record.content || record.children.length > 0;
      const types = isFolder ? listTypes(await describe(place.root, record.path), record.resolved.name) : [];
      return { record, types };
    } catch (error) {
      const isLeftOut = error instanceof TgError && error.code === "not_found";
      throw isLeftOut ? new TgError("This isn't part of the graph.", error.code) : error;
    }
  }

  private render({ record, types }: Answer): void {
    const { contentEl, root } = this;
    const follow: Follow = (ref, event) => void this.plugin.follow(root, ref, event);
    this.marks = new Marks(record);

    this.renderPlace(record, follow);
    this.marks.mark(contentEl.createEl("h4", { text: record.title }), "title");
    this.marks.mark(contentEl.createDiv({ text: record.resolved.name, cls: "typed-graph-type" }), "type");

    const fields = Object.entries(record.fields);
    if (fields.length > 0) {
      const list = contentEl.createEl("dl");
      for (const [name, value] of fields) {
        this.marks.mark(list.createEl("dt", { text: name }), name);
        renderValue(list.createEl("dd"), readValue(value), follow);
      }
    }
    this.renderList("Missing", record.missing, (line, name) => {
      line.setText(name);
    });
    this.renderList("Problems", record.problems, (line, problem) => {
      line.setText(problem.message);
      line.addClass(`typed-graph-${problem.level}`);
    });

    const renderStored = (line: HTMLElement, value: unknown) => {
      renderValue(line, readValue(value), follow);
    };
    this.renderList("Related", record.related ?? [], renderStored, "related");
    this.renderList("Replaces", record.replaces ?? [], renderStored, "replaces");
    this.renderList("Sources", record.sources ?? [], renderStored, "sources");
    this.renderList("Links in the text", record.textLinks, renderStored);
    for (const [name, links] of Object.entries(record.inverses)) {
      this.renderList(name, links, (line, link) => {
        renderLink(line, link.from.path, link.from.title, follow);
        renderNote(line, link.note);
      });
    }
    this.renderList("In it", record.children, (line, child) => {
      renderLink(line, child.path, child.title, follow);
    });
    this.renderList("Types you can use here", types, renderType);
    this.renderList("Also not confirmed", this.marks.rest(), (line, part) => {
      line.setText(part);
    });
  }

  /** The records it is in, from the graph's root down. */
  private renderPlace(record: RecordView, follow: Follow): void {
    if (record.path === "") {
      return;
    }
    const place = this.contentEl.createDiv({ cls: "typed-graph-place" });
    const above = record.path.split("/").slice(0, -1);
    renderLink(place, "", "Graph", follow);
    above.forEach((name, depth) => {
      place.appendText(" › ");
      renderLink(place, above.slice(0, depth + 1).join("/"), name, follow);
    });
    this.marks.mark(place, "parent");
  }

  /** `part` is the part of the record the items are, for one an agent may write. */
  private renderList<T>(
    heading: string,
    items: T[],
    render: (line: HTMLElement, item: T) => void,
    part?: string,
  ): void {
    if (items.length === 0) {
      return;
    }
    const head = this.contentEl.createEl("h5", { text: heading });
    if (part !== undefined) {
      this.marks.mark(head, part);
    }
    const list = this.contentEl.createEl("ul");
    for (const item of items) {
      render(list.createEl("li"), item);
    }
  }
}

/** A type closed to its name and what it is for, as there may be many; opened, its fields. */
function renderType(line: HTMLElement, [name, type]: [string, TypeDeclaration]): void {
  const fields = Object.entries(type.fields ?? {});
  const parent = fields.length > 0 ? line.createEl("details") : line;
  const head = fields.length > 0 ? parent.createEl("summary") : line;
  head.createSpan({ text: name });
  renderNote(head, type.description);
  for (const [field, declaration] of fields) {
    const row = parent.createDiv({ cls: "typed-graph-field" });
    row.createSpan({ text: field });
    const needed = type.complete?.includes(field) ? ", needed" : "";
    renderNote(row, `${describeField(declaration)}${needed}`);
    if (declaration.description !== undefined) {
      row.createDiv({ text: declaration.description, cls: "typed-graph-quiet" });
    }
  }
}

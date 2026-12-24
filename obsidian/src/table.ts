// A `tg` code block: a query, shown as a table of the records it finds.

import { MarkdownRenderChild } from "obsidian";
import { Live } from "./live.ts";
import type TypedGraphPlugin from "./main.ts";
import { type Follow, renderLink, renderValue } from "./render.ts";
import { type RecordView, query } from "./tg.ts";
import { listColumns, readValue } from "./value.ts";

export class QueryTable extends MarkdownRenderChild {
  private readonly plugin: TypedGraphPlugin;
  private readonly root: string | undefined;
  private readonly text: string;
  private readonly live: Live<RecordView[]>;

  constructor(element: HTMLElement, plugin: TypedGraphPlugin, root: string | undefined, text: string) {
    super(element);
    this.plugin = plugin;
    this.root = root;
    this.text = text;
    this.live = new Live(element, (records) => {
      this.render(records);
    });
  }

  override onload(): void {
    this.registerEvent(this.plugin.changes.on("change", () => void this.refresh()));
    void this.refresh();
  }

  private async refresh(): Promise<void> {
    const { root } = this;
    if (root === undefined) {
      this.containerEl.setText("This note isn't in a typed graph.");
      return;
    }
    await this.live.refresh(() => query(root, this.text));
  }

  private render(records: RecordView[]): void {
    if (records.length === 0) {
      this.containerEl.createEl("p", { text: "No records match.", cls: "typed-graph-quiet" });
      return;
    }
    const follow: Follow = (ref, event) => void this.plugin.follow(this.root ?? "", ref, event);
    const columns = listColumns(records);
    // Wider than the note, it scrolls by itself.
    const table = this.containerEl.createDiv({ cls: "typed-graph-table" }).createEl("table");
    const head = table.createEl("thead").createEl("tr");
    for (const name of ["title", "type", ...columns]) {
      head.createEl("th", { text: name });
    }
    const body = table.createEl("tbody");
    for (const record of records) {
      const row = body.createEl("tr");
      renderLink(row.createEl("td"), record.path, record.title, follow);
      row.createEl("td", { text: record.resolved.name });
      for (const name of columns) {
        const cell = row.createEl("td");
        if (name in record.fields) {
          renderValue(cell, readValue(record.fields[name]), follow);
        }
      }
    }
  }
}

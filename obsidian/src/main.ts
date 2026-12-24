// Shows a typed graph in Obsidian. It writes nothing: all it knows it asks `grove`.

import { relative, sep } from "node:path";
import { Events, FileSystemAdapter, Keymap, Notice, Plugin, TFile, TFolder, debounce, normalizePath } from "obsidian";
import { showInEditor, showInReading } from "./box.ts";
import { PANEL, type Place, RecordPanel } from "./panel.ts";
import { findFile } from "./place.ts";
import { QueryTable } from "./table.ts";
import { findRoot, get } from "./tg.ts";

/** One save is several changes: the file, and the metadata beside it. */
const GATHER_MS = 500;

export default class TypedGraphPlugin extends Plugin {
  /** Tells the panel and the tables, by `change`, that something in the vault did. */
  readonly changes = new Events();

  override onload(): void {
    this.registerView(PANEL, (leaf) => new RecordPanel(leaf, this));
    this.addRibbonIcon("shapes", "Typed graph", () => void this.openPanel());
    this.addCommand({ id: "open", name: "Show the record of this file", callback: () => void this.openPanel() });
    this.registerMarkdownCodeBlockProcessor("tg", (text, element, context) => {
      context.addChild(new QueryTable(element, this, this.locate(context.sourcePath)?.root, text));
    });

    this.registerMarkdownPostProcessor((element, context) => {
      showInReading(this, element, context);
    });
    this.registerEditorExtension(showInEditor(this));

    const tell = debounce(() => {
      this.changes.trigger("change");
    }, GATHER_MS);
    // Before that, each file there is counts as created.
    this.app.workspace.onLayoutReady(() => {
      this.registerEvent(this.app.vault.on("create", tell));
      this.registerEvent(this.app.vault.on("modify", tell));
      this.registerEvent(this.app.vault.on("delete", tell));
      this.registerEvent(this.app.vault.on("rename", tell));
      // Obsidian doesn't watch dot files, such as a folder's `.node.toml`, which are changed in another app.
      this.registerDomEvent(window, "focus", tell);
    });
  }

  /** The graph a file of the vault is in, and its path there. */
  locate(path: string): Place | undefined {
    const file = this.vaultFolder().getFullPath(path);
    const root = findRoot(this.vaultFolder().getFullPath(parentOf(path)));
    return root === undefined ? undefined : { root, ref: relative(root, file).split(sep).join("/") };
  }

  /** Opens the record's file, in a new tab with the usual keys, and shows the record. */
  async follow(root: string, ref: string, event: MouseEvent): Promise<void> {
    try {
      const record = await get(root, ref);
      const path = findFile(record, (folder) => this.listFiles(root, folder));
      const file = path === undefined ? null : this.app.vault.getFileByPath(this.toVault(root, path));
      if (file) {
        await this.app.workspace.getLeaf(Keymap.isModEvent(event)).openFile(file);
      }
      const panel = await this.openPanel();
      await panel?.show(file ?? { root, ref: record.path });
    } catch (error) {
      new Notice((error as Error).message);
    }
  }

  private async openPanel(): Promise<RecordPanel | undefined> {
    const leaf = await this.app.workspace.ensureSideLeaf(PANEL, "right", { active: false, reveal: true });
    return leaf.view instanceof RecordPanel ? leaf.view : undefined;
  }

  private listFiles(root: string, folder: string): string[] {
    const path = this.toVault(root, folder);
    const found = path === "" ? this.app.vault.getRoot() : this.app.vault.getAbstractFileByPath(path);
    const children = found instanceof TFolder ? found.children : [];
    return children.filter((child) => child instanceof TFile).map((child) => child.name);
  }

  /** A path from the graph's root as one from the vault's, which may be above or below it. */
  private toVault(root: string, path: string): string {
    const found = relative(this.vaultFolder().getBasePath(), `${root}${sep}${path}`);
    return found === "" ? "" : normalizePath(found);
  }

  private vaultFolder(): FileSystemAdapter {
    const { adapter } = this.app.vault;
    // The manifest says desktop only, where a vault is always a folder.
    if (!(adapter instanceof FileSystemAdapter)) {
      throw new Error("The vault isn't a folder on this computer.");
    }
    return adapter;
  }
}

function parentOf(path: string): string {
  return path.split("/").slice(0, -1).join("/");
}

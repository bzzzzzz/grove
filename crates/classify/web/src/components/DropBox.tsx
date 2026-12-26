// Files dropped or chosen, and a text, on their way to the graph's inbox.
import { Button } from "@grove/web-shared/Button";
import { leaveIfSignedOut, messageOf } from "@grove/web-shared/http";
import { fileSize } from "@grove/web-shared/RecordText";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useEffectEvent, useRef, useState } from "react";

import { addFile, addNote, listQuery } from "../api";
import { FIELD } from "./look";

/** As the server has it (crates/classify/src/page/upload.rs). */
const LARGEST = 256 * 1024 * 1024;

const holdsFiles = (event: DragEvent) => event.dataTransfer?.types.includes("Files") ?? false;

export function DropBox({ graph, agent }: { graph: string; agent: string | null }) {
  const client = useQueryClient();
  const [files, setFiles] = useState<File[]>([]);
  const [text, setText] = useState("");
  const [isOver, setIsOver] = useState(false);
  const [progress, setProgress] = useState<string | null>(null);
  const [said, setSaid] = useState<{ problem: boolean; text: string } | null>(null);
  const chooser = useRef<HTMLInputElement>(null);
  const busy = progress !== null;

  const take = (given: File[], folders: number) => {
    const fitting = given.filter((file) => file.size <= LARGEST);
    setFiles((held) => [...held, ...fitting]);
    const why = [
      folders > 0 && "A folder can't be added here: drop its files, or put the folder on Grove's bar.",
      fitting.length < given.length && "A file can have up to 256 MB.",
    ].filter((one) => one !== false);
    setSaid(why.length > 0 ? { problem: true, text: why.join(" ") } : null);
  };

  // Anywhere on the page: a file dropped beside the box would otherwise open in place of the page.
  const drag = useEffectEvent((event: DragEvent) => {
    if (!holdsFiles(event)) return;
    event.preventDefault();
    if (event.type === "dragover") {
      setIsOver(true);
      return;
    }
    // Leaving the window, and not only one element for another.
    if (event.type === "dragleave" && event.relatedTarget !== null) return;
    setIsOver(false);
    if (event.type !== "drop" || busy) return;
    const items = [...(event.dataTransfer?.items ?? [])].filter((item) => item.kind === "file");
    const isFolder = (item: DataTransferItem) => item.webkitGetAsEntry()?.isDirectory === true;
    const dropped = items.filter((item) => !isFolder(item)).flatMap((item) => item.getAsFile() ?? []);
    take(dropped, items.filter(isFolder).length);
  });
  useEffect(() => {
    const listen = (event: DragEvent) => drag(event);
    const names = ["dragover", "dragleave", "drop"] as const;
    for (const name of names) window.addEventListener(name, listen);
    return () => {
      for (const name of names) window.removeEventListener(name, listen);
    };
  }, []);

  const add = async () => {
    if (busy || (files.length === 0 && text.trim() === "")) return;
    setSaid(null);
    const count = files.length;
    try {
      if (count === 0) {
        setProgress("Adding…");
        await addNote(graph, text);
      }
      for (const [index, file] of files.entries()) {
        setProgress(count === 1 ? "Adding…" : `Adding ${index + 1} of ${count}…`);
        await addFile(graph, file, text);
        // What is in stays in, also when the next one fails.
        setFiles((held) => held.filter((one) => one !== file));
      }
      setText("");
      const what = count === 0 ? "The note is" : count === 1 ? "The file is" : `${count} files are`;
      const next = agent === null ? "" : " A suggestion where to put it comes up here.";
      setSaid({ problem: false, text: `${what} in the inbox.${next}` });
    } catch (error) {
      leaveIfSignedOut(error);
      setSaid({ problem: true, text: messageOf(error, "The file couldn't be read. Is it still there?") });
    }
    setProgress(null);
    await client.invalidateQueries({ queryKey: listQuery(graph).queryKey });
  };

  return (
    <form
      aria-label={`Add to ${graph}`}
      onSubmit={(event) => {
        event.preventDefault();
        void add();
      }}
      className={`flex flex-col gap-2 rounded-xl border-2 border-dashed p-3 ${isOver ? "border-accent bg-accent-soft" : "border-line-strong"}`}
    >
      <div className="flex flex-wrap items-center gap-2">
        <span className="min-w-0 flex-1 text-sm text-ink-soft">
          {isOver ? `Drop to add to ${graph}` : `Drop files here for the inbox of ${graph}`}
          {/* Before anything is added, as its content goes there. */}
          <span className="text-muted">{agent === null ? " · no model reads them now" : ` · read by ${agent}`}</span>
        </span>
        <Button small disabled={busy} onClick={() => chooser.current?.click()}>
          Choose files
        </Button>
        <input
          ref={chooser}
          type="file"
          multiple
          aria-label="Files"
          className="hidden"
          onChange={({ target }) => {
            take([...(target.files ?? [])], 0);
            // The same file can be chosen again.
            target.value = "";
          }}
        />
      </div>
      {files.length > 0 && (
        <ul aria-label="Files to add" className="flex flex-col gap-1">
          {files.map((file, index) => (
            <li key={`${file.name} ${index}`} className="flex items-center gap-2 text-sm">
              <span className="min-w-0 truncate font-medium">{file.name}</span>
              <span className="shrink-0 text-muted">{fileSize(file.size)}</span>
              <button
                type="button"
                aria-label={`Leave out ${file.name}`}
                disabled={busy}
                onClick={() => setFiles(files.toSpliced(index, 1))}
                className="grid size-8 shrink-0 place-items-center rounded-lg text-muted hover:bg-line/60 hover:text-ink disabled:opacity-50 pointer-coarse:size-11"
              >
                ×
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className="flex items-end gap-2">
        <textarea
          aria-label={files.length > 0 ? "Comment" : "Note"}
          rows={1}
          value={text}
          disabled={busy}
          placeholder={files.length > 0 ? "What it is, or where it belongs" : "Or write a note"}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={(event) => {
            if (event.key !== "Enter" || !(event.metaKey || event.ctrlKey)) return;
            event.preventDefault();
            void add();
          }}
          className={`${FIELD} field-sizing-content max-h-60 resize-none`}
        />
        <Button type="submit" main disabled={busy || (files.length === 0 && text.trim() === "")}>
          Add
        </Button>
      </div>
      {(progress ?? said) !== null && (
        <p
          role={said?.problem && !busy ? "alert" : "status"}
          className={`text-sm ${said?.problem && !busy ? "text-overdue-ink" : "text-muted"}`}
        >
          {progress ?? said?.text}
        </p>
      )}
    </form>
  );
}

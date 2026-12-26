// A correction: the answer as TOML in a text area. ⌘Enter saves it and Esc drops it.
import { Button } from "@grove/web-shared/Button";
import { CodeField } from "@grove/web-shared/CodeField";
import { useState } from "react";

export function Correction({
  draft,
  busy,
  onSave,
  onCancel,
}: {
  draft: string;
  busy: boolean;
  onSave: (text: string) => void;
  onCancel: () => void;
}) {
  const [text, setText] = useState(draft);
  const save = () => {
    if (!busy) onSave(text);
  };
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        save();
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape" && !busy && !event.nativeEvent.isComposing) onCancel();
        if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
          event.preventDefault();
          save();
        }
      }}
    >
      <CodeField
        aria-label="Correction"
        rows={Math.min(24, draft.split("\n").length + 3)}
        value={text}
        readOnly={busy}
        onChange={(event) => setText(event.target.value)}
        className="resize-y border-line-strong"
      />
      <div className="flex flex-wrap gap-2">
        <Button type="submit" keys="⌘↩" main disabled={busy}>
          Save
        </Button>
        <Button keys="Esc" disabled={busy} onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </form>
  );
}

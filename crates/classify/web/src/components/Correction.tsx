// A correction: the answer as TOML in a text area. ⌘Enter saves it and Esc drops it.
import { useState } from "react";

import { Button } from "./Button";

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
      <textarea
        aria-label="Correction"
        autoFocus
        spellCheck={false}
        autoCapitalize="off"
        autoCorrect="off"
        rows={Math.min(24, draft.split("\n").length + 3)}
        value={text}
        readOnly={busy}
        onChange={(event) => setText(event.target.value)}
        className="w-full resize-y rounded-lg border border-line-strong bg-surface p-3 font-mono text-[13px] leading-relaxed"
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

// Light, dark or as the device is (ux.md, Parts): three segments, or one button where there is no room for them.
import { useId } from "react";

import { THEMES, type Theme } from "../theme";

/** The three themes side by side, the picked one filled with ink, as any choice among a few is. */
export function ThemePicker({ theme, onPick }: { theme: Theme; onPick: (theme: Theme) => void }) {
  // A page may show it twice, as in a sidebar and in a drawer, so each is a group of its own.
  const name = useId();
  return (
    <div
      role="radiogroup"
      aria-label="Theme"
      className="grid grid-cols-3 gap-0.5 rounded-lg border border-line bg-surface p-0.5"
    >
      {THEMES.map(({ id, label, Icon }) => (
        <label
          key={id}
          className="relative flex h-7 cursor-pointer items-center justify-center gap-1.5 rounded-md text-xs font-medium text-ink-soft hover:text-ink has-checked:bg-ink has-checked:text-surface has-focus-visible:outline-2 has-focus-visible:outline-accent pointer-coarse:h-11"
        >
          <input
            type="radio"
            name={name}
            value={id}
            checked={theme === id}
            onChange={() => onPick(id)}
            className="sr-only"
          />
          <Icon aria-hidden="true" className="size-3.5" />
          {label}
        </label>
      ))}
    </div>
  );
}

const inWords: Record<Theme, string> = { system: "as the device", light: "light", dark: "dark" };

/** One button that goes from a theme to the next. */
export function ThemeCycle({ theme, onPick }: { theme: Theme; onPick: (theme: Theme) => void }) {
  const at = THEMES.findIndex(({ id }) => id === theme);
  const Icon = THEMES[at]?.Icon;
  const next = THEMES[(at + 1) % THEMES.length]?.id ?? "system";
  return (
    <button
      type="button"
      aria-label={`Theme: ${inWords[theme]}`}
      title={`Theme: ${inWords[theme]}. Click for ${inWords[next]}`}
      onClick={() => onPick(next)}
      className="flex size-8 shrink-0 items-center justify-center rounded-md text-ink-soft hover:bg-line hover:text-ink pointer-coarse:size-11"
    >
      {Icon && <Icon aria-hidden="true" className="size-4" />}
    </button>
  );
}

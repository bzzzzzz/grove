// Light, dark or as the device is, picked at the foot of the sidebar and of the drawer, and kept in this browser.
import { THEMES } from "@grove/web-shared/theme";
import { Monitor, Moon, Sun } from "lucide-react";
import { useId } from "react";

import { useTheme } from "../theme";

const icons = { system: Monitor, light: Sun, dark: Moon };

export function ThemeSetting() {
  const [theme, setTheme] = useTheme();
  // The sidebar and the drawer each have one, so each is a group of its own.
  const name = useId();
  return (
    <div
      role="radiogroup"
      aria-label="Theme"
      className="grid grid-cols-3 gap-0.5 rounded-lg border border-line bg-surface p-0.5"
    >
      {THEMES.map(({ id, label }) => {
        const Icon = icons[id];
        return (
          <label
            key={id}
            className="relative flex h-7 cursor-pointer items-center justify-center gap-1.5 rounded-md text-xs font-medium text-ink-soft hover:text-ink has-checked:bg-accent/20 has-checked:text-accent-ink has-focus-visible:outline-2 has-focus-visible:outline-accent pointer-coarse:h-11"
          >
            <input
              type="radio"
              name={name}
              value={id}
              checked={theme === id}
              onChange={() => setTheme(id)}
              className="sr-only"
            />
            <Icon aria-hidden="true" className="size-3.5" />
            {label}
          </label>
        );
      })}
    </div>
  );
}

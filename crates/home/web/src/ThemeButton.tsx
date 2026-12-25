import type { Theme } from "@grove/web-shared/theme";
import { Monitor, Moon, Sun } from "lucide-react";

const themes = {
  system: { label: "as the device", Icon: Monitor, next: "light" },
  light: { label: "light", Icon: Sun, next: "dark" },
  dark: { label: "dark", Icon: Moon, next: "system" },
} as const;

/** Goes from one theme to the next, for all pages. */
export function ThemeButton({ theme, onPick }: { theme: Theme; onPick: (theme: Theme) => void }) {
  const { label, Icon, next } = themes[theme];
  return (
    <button
      type="button"
      aria-label={`Theme: ${label}`}
      title={`Theme: ${label}. Click for ${themes[next].label}`}
      onClick={() => onPick(next)}
      className="flex size-8 shrink-0 items-center justify-center rounded-md text-ink-soft hover:bg-line hover:text-ink pointer-coarse:size-11"
    >
      <Icon aria-hidden="true" className="size-4" />
    </button>
  );
}

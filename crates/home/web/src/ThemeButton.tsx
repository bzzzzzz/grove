import { THEMES, type Theme } from "@grove/web-shared/theme";

const inWords: Record<Theme, string> = { system: "as the device", light: "light", dark: "dark" };

/** Goes from one theme to the next, for all pages. */
export function ThemeButton({ theme, onPick }: { theme: Theme; onPick: (theme: Theme) => void }) {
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

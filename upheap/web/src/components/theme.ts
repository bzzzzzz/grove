// The theme picked on the Account page (ux.md, Toolkit). The build gives the page's first script the same key (vite.config.ts).
import { themeKeptAs } from "@grove/web-shared/theme";

export type { Theme } from "@grove/web-shared/theme";

export const { followThemeAcrossTabs, useTheme } = themeKeptAs("upheap.theme");

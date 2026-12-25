// The theme picked on the Account page (ux.md, Toolkit). The inline script in index.html reads the same key.
import { themeKeptAs } from "@grove/web-shared/theme";

export type { Theme } from "@grove/web-shared/theme";

export const { followThemeAcrossTabs, useTheme } = themeKeptAs("upheap.theme");

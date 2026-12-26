// The theme picked under the tree (ThemeSetting). The build gives the page's first script the same key (vite.config.ts).
import { themeKeptAs } from "@grove/web-shared/theme";

export const { followThemeAcrossTabs, useTheme } = themeKeptAs("grove.theme");

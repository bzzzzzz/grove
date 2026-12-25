// The theme picked under the tree (ThemeSetting). The inline script in index.html reads the same key.
import { themeKeptAs } from "@grove/web-shared/theme";

export const { followThemeAcrossTabs, useTheme } = themeKeptAs("grove.theme");

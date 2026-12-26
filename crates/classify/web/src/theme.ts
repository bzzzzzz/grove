// The theme picked on Grove's own page, for when that shows the review. The build gives the
// page's first script the same key (vite.config.ts).
import { themeKeptAs } from "@grove/web-shared/theme";

export const { followThemeAcrossTabs } = themeKeptAs("classify.theme");

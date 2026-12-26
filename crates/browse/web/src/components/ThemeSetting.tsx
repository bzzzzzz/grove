// Light, dark or as the device is, picked at the foot of the sidebar and of the drawer, and kept in this browser.
import { ThemePicker } from "@grove/web-shared/ui/ThemePicker";

import { useTheme } from "../theme";

export function ThemeSetting() {
  const [theme, setTheme] = useTheme();
  return <ThemePicker theme={theme} onPick={setTheme} />;
}

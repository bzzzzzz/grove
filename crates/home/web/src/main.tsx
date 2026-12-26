import { mount } from "@grove/web-shared/mount";

import { App } from "./App";
import { keepClearOfKeyboard } from "./keyboard";
import { followThemeAcrossTabs } from "./theme";
import "./index.css";

followThemeAcrossTabs();
keepClearOfKeyboard();
mount(<App />);

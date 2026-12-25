import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App";
import { keepClearOfKeyboard } from "./keyboard";
import { followThemeAcrossTabs } from "./theme";
import "./index.css";

followThemeAcrossTabs();
keepClearOfKeyboard();

const root = document.getElementById("root");
if (root) {
  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}

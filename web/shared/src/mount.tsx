import { StrictMode, type ReactNode } from "react";
import { createRoot } from "react-dom/client";

/** Shows the app in its page's `#root`. */
export function mount(app: ReactNode) {
  const root = document.getElementById("root");
  if (root) createRoot(root).render(<StrictMode>{app}</StrictMode>);
}

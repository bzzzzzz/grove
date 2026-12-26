import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

import { appHead, localServer, mermaidFrame } from "../../web/shared/vite.ts";

export default defineConfig({
  plugins: [
    react(),
    tailwindcss(),
    appHead({
      name: "Upheap",
      themeKey: "upheap.theme",
      // Android's keyboard makes the layout smaller, as useKeyboardInset expects.
      viewport: ", interactive-widget=resizes-content",
    }),
    mermaidFrame(import.meta.dirname),
  ],
  server: localServer(4870, ["/api", "/local"]),
});

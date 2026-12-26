import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

import { appHead, localServer, mermaidFrame } from "../../../web/shared/vite.ts";

export default defineConfig({
  plugins: [
    react(),
    tailwindcss(),
    appHead({ name: "Classifier", themeKey: "classify.theme" }),
    mermaidFrame(import.meta.dirname),
  ],
  server: localServer(4872),
});

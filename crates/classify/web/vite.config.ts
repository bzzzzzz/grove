import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

import { keptTheme, localServer, mermaidFrame } from "../../../web/shared/vite.ts";

export default defineConfig({
  plugins: [react(), tailwindcss(), keptTheme("classify.theme"), mermaidFrame(import.meta.dirname)],
  server: localServer(4872),
});

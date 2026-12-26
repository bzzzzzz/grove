import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

import { appHead, localServer } from "../../../web/shared/vite.ts";

export default defineConfig({
  plugins: [react(), tailwindcss(), appHead({ name: "Grove", themeKey: "grove.home.theme" })],
  // The pages refuse to be framed by the dev server's address, so to see them in it, build the app and run
  // `grove home serve`.
  server: localServer(4874),
});

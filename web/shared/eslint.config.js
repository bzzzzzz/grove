// The shared components are linted as Upheap's are (upheap/web/eslint.config.js), by Bazel and by each app's `pnpm run lint`.
import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";
import tseslint from "typescript-eslint";

export default tseslint.config({
  extends: [js.configs.recommended, ...tseslint.configs.strict],
  files: ["**/*.{ts,tsx}"],
  // Set, since one run lints Upheap's files beside these, each under its own config.
  languageOptions: { globals: globals.browser, parserOptions: { tsconfigRootDir: import.meta.dirname } },
  plugins: { "react-hooks": reactHooks },
  rules: { ...reactHooks.configs.recommended.rules, "@typescript-eslint/no-explicit-any": "error" },
});

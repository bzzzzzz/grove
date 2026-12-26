// How the web apps and what they share are linted, by Bazel and by `pnpm run lint`.
import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";
import tseslint from "typescript-eslint";

/** The configuration of the package in the folder `root`, but for its files in `ignores`. */
export function appConfig(root, ignores = []) {
  return tseslint.config(
    { ignores: ["dist", ...ignores] },
    {
      extends: [js.configs.recommended, ...tseslint.configs.strict],
      files: ["**/*.{ts,tsx}"],
      // Set, since Upheap's `pnpm run lint` lints web/shared beside its own files, each under its own configuration.
      languageOptions: { globals: globals.browser, parserOptions: { tsconfigRootDir: root } },
      rules: { "@typescript-eslint/no-explicit-any": "error" },
    },
    {
      files: ["src/**/*.{ts,tsx}"],
      plugins: { "react-hooks": reactHooks },
      rules: reactHooks.configs.recommended.rules,
    },
    {
      // Playwright tests and their configuration run in Node.
      files: ["e2e/**/*.ts", "playwright.config.ts"],
      languageOptions: { globals: globals.node },
    },
  );
}

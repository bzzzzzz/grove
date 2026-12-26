import { appConfig } from "@grove/web-shared/eslint";

export default appConfig(import.meta.dirname, ["src/api/schema.d.ts"]);

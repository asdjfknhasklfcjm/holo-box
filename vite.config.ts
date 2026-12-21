import { defineConfig } from "vite";

export default defineConfig({
  // Older Android WebViews and Safari recognize an earlier Unicode set for
  // identifiers. Keep names like ワトソン・アメリア as data, never object syntax.
  json: { namedExports: false, stringify: true },
  build: { target: ["chrome100", "edge100", "safari16", "ios16"] },
});

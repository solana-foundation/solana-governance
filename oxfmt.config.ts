import solanaConfig from "@solana-config/oxc/oxfmt";
import { defineConfig } from "oxfmt";

export default defineConfig({
  // Oxfmt has no `extends`; the shared config must be spread in.
  ...solanaConfig,
  // The codebase was written with double quotes and 2-space indents; keeping
  // them avoids rewriting nearly every line.
  singleQuote: false,
  tabWidth: 2,
  // Generated and vendored files are rewritten by their tools, and fixtures
  // and on-chain metadata must stay byte-for-byte as published.
  ignorePatterns: [
    "**/generated/**",
    "**/idl/**",
    "**/idls/**",
    "ncn-router/vendor/**",
    "metadata/**",
    "test-fixtures/**",
  ],
});

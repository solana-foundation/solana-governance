import solanaConfig from '@solana-config/oxc/oxfmt';
import { defineConfig } from 'oxfmt';

export default defineConfig({
    // Oxfmt has no `extends`; the shared config must be spread in.
    ...solanaConfig,
    overrides: [
        ...(solanaConfig.overrides ?? []),
        // YAML keeps double quotes to match GitHub Actions and txtx conventions.
        { files: ['*.yaml', '*.yml'], options: { singleQuote: false } },
    ],
    // Generated and vendored files are rewritten by their tools, and fixtures
    // and on-chain metadata must stay byte-for-byte as published.
    ignorePatterns: [
        '**/generated/**',
        '**/idl/**',
        '**/idls/**',
        'ncn-router/vendor/**',
        'metadata/**',
        'test-fixtures/**',
    ],
});

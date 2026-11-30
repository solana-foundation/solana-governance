import { withSentryConfig } from '@sentry/nextjs/config';
import type { NextConfig } from 'next';

const nextConfig: NextConfig = {
    cacheComponents: true,
    turbopack: {
        resolveAlias: {
            // The wallet connector imports web3.js only to hand back legacy
            // transaction objects, which this app never passes it.
            '@solana/web3.js': './src/lib/emptyModule.ts',
        },
    },
};

export default withSentryConfig(nextConfig, {
    // For all available options, see:
    // https://www.npmjs.com/package/@sentry/webpack-plugin#options

    org: 'solana-fndn',

    project: 'solana-governance',

    // Only print logs for uploading source maps in CI
    silent: !process.env.CI,

    // For all available options, see:
    // https://docs.sentry.io/platforms/javascript/guides/nextjs/manual-setup/

    // Upload a larger set of source maps for prettier stack traces (increases build time)
    widenClientFileUpload: true,

    // Uncomment to route browser requests to Sentry through a Next.js rewrite to circumvent ad-blockers.
    // This can increase your server load as well as your hosting bill.
    // Note: Check that the configured route will not match with your Next.js middleware, otherwise reporting of client-
    // side errors will fail.
    // tunnelRoute: "/monitoring",

    // Automatically tree-shake Sentry logger statements to reduce bundle size (replaces deprecated disableLogger)
    webpack: {
        treeshake: { removeDebugLogging: true },
        // Enables automatic instrumentation of Vercel Cron Monitors. (Does not yet work with App Router route handlers.)
        // See: https://docs.sentry.io/product/crons/ and https://vercel.com/docs/cron-jobs
        automaticVercelMonitors: true,
    },
});

import {readFileSync} from 'node:fs';
import {join} from 'node:path';

import createMDX from '@next/mdx';
import type {NextConfig} from 'next';

// The version every eac package shares, from VERSION at the repo root. Read at
// build time and inlined, so the site doesn't need the file when it runs.
const version = readFileSync(join(process.cwd(), '..', 'VERSION'), 'utf8').trim();

const nextConfig: NextConfig = {
  env: {EAC_VERSION: version},
  pageExtensions: ['ts', 'tsx', 'mdx'],
  // Scraps ships untranspiled ESM that imports Emotion's JSX runtime.
  transpilePackages: ['@sentry/scraps'],
  // The quick start is now a section of the introduction.
  redirects: async () => [
    {source: '/quick-start', destination: '/introduction#quick-start', permanent: true},
  ],
};

const withMDX = createMDX();

export default withMDX(nextConfig);

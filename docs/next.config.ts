import {readFileSync} from 'node:fs';
import {join} from 'node:path';

import createMDX from '@next/mdx';
import type {NextConfig} from 'next';

import {PAGES} from './components/nav';

// The version every eac package shares, from VERSION at the repo root. Read at
// build time and inlined, so the site doesn't need the file when it runs.
const version = readFileSync(join(process.cwd(), '..', 'VERSION'), 'utf8').trim();

// Matches the path of every docs page, e.g. `/judges`.
const pagePattern = `/:slug(${PAGES.map(page => page.href.slice(1)).join('|')})`;
const wantsMarkdown = [{type: 'header' as const, key: 'accept', value: '(.*)text/markdown(.*)'}];

const nextConfig: NextConfig = {
  env: {EAC_VERSION: version},
  pageExtensions: ['ts', 'tsx', 'mdx'],
  // Pages that were merged into others.
  redirects: async () => [
    {source: '/concepts', destination: '/introduction', permanent: true},
    {source: '/cases-and-runners', destination: '/offline-evals', permanent: true},
    {source: '/comparing-variants', destination: '/offline-evals#comparing-variants', permanent: true},
    {source: '/sampling', destination: '/online-evals#sampling', permanent: true},
    {source: '/run-directory', destination: '/runs', permanent: true},
    {source: '/seeds', destination: '/fixtures', permanent: true},
  ],
  // Markdown for agents (lib/markdown.ts): `/judges.md`, or `/judges` with
  // `Accept: text/markdown`. `/` with that header gets the index, llms.txt.
  rewrites: async () => ({
    beforeFiles: [
      {source: `${pagePattern}.md`, destination: '/md/:slug'},
      {source: pagePattern, has: wantsMarkdown, destination: '/md/:slug'},
      {source: '/', has: wantsMarkdown, destination: '/llms.txt'},
    ],
  }),
  // The installer (public/install) has no extension, so say it's text: browsers
  // show it instead of downloading it.
  headers: async () => [
    {source: '/install', headers: [{key: 'Content-Type', value: 'text/plain; charset=utf-8'}]},
  ],
};

const withMDX = createMDX();

export default withMDX(nextConfig);

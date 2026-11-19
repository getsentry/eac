# docs

eac docs - a Next.js app with pages written in MDX and styled with [`@sentry/scraps`](https://www.npmjs.com/package/@sentry/scraps).

```sh
pnpm install
pnpm dev        # http://localhost:3000
pnpm build
pnpm lint       # ESLint, failing on any warning
pnpm typecheck  # TypeScript
```

CI runs `pnpm lint` and `pnpm typecheck` on pull requests that change
`docs/` (`.github/workflows/docs.yml`).

## Landing page

`/` is a full-width landing page (`app/page.tsx`, `components/landing.tsx`) with
a short quick start and links into the docs, which start at `/introduction`.
`components/docsShell.tsx` leaves out the sidebar on it.

## Adding a page

1. Create `app/<slug>/page.mdx`, starting with `export const metadata = {title: '...'}`.
2. Add it to the sidebar in `components/nav.ts`.

## Languages

The dropdown at the top of the sidebar picks the SDK language, and pages show code for that language. The list lives in `components/languages.ts`. To add one:

1. Add it to `LANGUAGES`, with the code fence names that count as it.
2. Add its version of each sample next to the existing ones:

   ````mdx
   <LanguageCode>

   ```python
   ...
   ```

   ```typescript
   ...
   ```

   </LanguageCode>
   ````

`<LanguageCode>` shows the sample whose label matches the selected language. For a sample whose label doesn't say the language, like a shell command, wrap it in `<ForLanguage lang="...">` or give its `<CodeFile>` a `lang`. When a language has no sample yet, the first one shows with a note.

`<ForLanguage lang="python">` also works on its own, for examples that only apply to some languages.

## Light and dark

The switcher in the header toggles Scraps' `lightTheme` and `darkTheme`
(`components/themeContext.tsx`). Until a reader picks one, the site follows
their OS. The choice is kept in a cookie that `app/layout.tsx` reads, so the
server renders the right theme and there's no flash of the wrong one. Reading
the cookie makes pages render per request rather than at build time.

## Version

The version in the header comes from `VERSION` at the repo root, which
`next.config.ts` reads at build time. Run `make version` from the root after
changing it, so the CLI and SDKs match.

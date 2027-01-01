# docs

eac docs - a Next.js app with pages written in MDX, built on [shadcn/ui](https://ui.shadcn.com) (Base UI and Tailwind) themed with the [`@sentry/scraps`](https://www.npmjs.com/package/@sentry/scraps) tokens, like [sentry-evals](https://github.com/getsentry/sentry-evals).

The theme lives in `app/globals.css`, and the shadcn components in `components/ui/`. Add more with `pnpm dlx shadcn@latest add <component>`.

```sh
make docs-dev   # (from root of repo)

# Other commands
pnpm lint       # ESLint, failing on any warning
pnpm typecheck  # TypeScript
```

## Landing page

`/` is a full-width landing page (`app/page.tsx`, `components/landing.tsx`) with
a short quick start and links into the docs, which start at `/introduction`.
`components/docsShell.tsx` leaves out the sidebar on it.

A toggle switches it between offline and online evals, each with its own
example, steps and terminal (`components/terminal.tsx`). The terminal plays
what the example prints, ANSI colors included. When the CLI's output changes,
run each example and update its `output` in `EXAMPLES` to match.

A language dropdown, the same setting as the sidebar's, picks the SDK whose
install command and eval code the steps show, from `SDKS`. When you add a
language, give it an entry there.

## Installer

`public/install` is the CLI's install script, served at `/install` for
`curl -fsSL https://eac.sentry.dev/install | bash`. It downloads the binaries
`.craft.yml` attaches to each GitHub release, by name. CI runs ShellCheck on it.

## Adding a page

1. Create `app/<slug>/page.mdx`, starting with `export const metadata = {title: '...', description: '...'}`. The description is one line, shown in `llms.txt`.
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

## Markdown for agents

Each page is also served as Markdown, built from its `page.mdx` by `lib/markdown.ts`:

- `/<slug>.md`, or `/<slug>` with `Accept: text/markdown` (rewrites in `next.config.ts` to `app/md/[slug]/route.ts`).
- `/llms.txt`, an index of every page in sidebar order, with its description. `/` with `Accept: text/markdown` gets it too.
- `/llms-full.txt`, every page in one file.

Pages also get a "Copy page" button and a `<link rel="alternate" type="text/markdown">` (`components/copyPageButton.tsx`).

`lib/markdown.ts` turns each MDX component into the Markdown it stands for: `<Table>` into a table, `<Callout>` into a quote, every language's samples one after another, and so on. When you add a component, add it to `convertElement` there. Until you do, the build fails on any page that uses it.

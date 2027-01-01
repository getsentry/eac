/**
 * The docs as plain Markdown, for agents: each page at `/<slug>.md`, plus
 * `/llms.txt` and `/llms-full.txt`. Built from the same `page.mdx` files as
 * the site, with each MDX component swapped for the Markdown it stands for.
 */
import {readFile} from 'node:fs/promises';
import {join} from 'node:path';

import type {Expression, Program} from 'estree';
import type {
  BlockContent,
  Code,
  List,
  Paragraph,
  PhrasingContent,
  Root,
  RootContent,
  Table,
} from 'mdast';
import remarkGfm from 'remark-gfm';
import remarkMdx from 'remark-mdx';
import remarkParse from 'remark-parse';
import remarkStringify from 'remark-stringify';
import {unified} from 'unified';

import {getLanguage} from '@/components/languages';
import {isNavGroup, NAV, PAGES} from '@/components/nav';

export const SITE_URL = 'https://eac.sentry.dev';

const REPO_URL = 'https://github.com/getsentry/eac/blob/main';

// What `process.env.X` in a page can read. Written out so Next inlines them.
const ENV: Record<string, string | undefined> = {EAC_VERSION: process.env.EAC_VERSION};

const parser = unified().use(remarkParse).use(remarkMdx).use(remarkGfm);
const cellParser = unified().use(remarkParse).use(remarkGfm);
const stringifier = unified()
  .use(remarkGfm)
  .use(remarkStringify, {bullet: '-', emphasis: '_', fences: true, rule: '-'});

type JsxElement = Extract<RootContent, {type: 'mdxJsxFlowElement' | 'mdxJsxTextElement'}>;

export interface PageMarkdown {
  description?: string;
  markdown: string;
  title: string;
  /** Where the Markdown is served. */
  url: string;
}

/** The slugs of every page, in sidebar order. */
export function pageSlugs(): string[] {
  return PAGES.map(page => page.href.slice(1));
}

/** One page as Markdown, or undefined if there's no page with that slug. */
export async function pageMarkdown(slug: string): Promise<PageMarkdown | undefined> {
  if (!pageSlugs().includes(slug)) {
    return undefined;
  }
  const source = await readFile(join(process.cwd(), 'app', slug, 'page.mdx'), 'utf8');
  const tree = parser.parse(source);
  const metadata = pageMetadata(tree);
  const root: Root = {type: 'root', children: convert(tree.children, `/${slug}`)};
  return {
    title: metadata.title,
    description: metadata.description,
    markdown: stringifier.stringify(root),
    url: markdownUrl(`/${slug}`),
  };
}

/** The index of every page, following https://llmstxt.org. */
export async function llmsTxt(): Promise<string> {
  const pages = await allPages();
  const lines = [
    '# eac',
    '',
    '> eac (Evals-as-Code) is a CLI and SDKs for writing evals for AI agents. You write evals in code next to your agent, and the same judges score your test cases (offline evals) and your production traffic (online evals).',
    '',
    `Every page is also Markdown: add \`.md\` to its URL, or send \`Accept: text/markdown\`. [llms-full.txt](${SITE_URL}/llms-full.txt) has every page in one file.`,
  ];
  for (const section of NAV) {
    lines.push('', `## ${section.title}`, '');
    const hrefs = section.items.flatMap(entry =>
      isNavGroup(entry) ? entry.items.map(item => item.href) : [entry.href]
    );
    for (const href of hrefs) {
      const page = pages.get(href.slice(1));
      if (page) {
        lines.push(
          `- [${page.title}](${page.url})${page.description ? `: ${page.description}` : ''}`
        );
      }
    }
  }
  return `${lines.join('\n')}\n`;
}

/** Every page in sidebar order, in one file. */
export async function llmsFullTxt(): Promise<string> {
  const pages = await allPages();
  const parts = [...pages.values()].map(page => `<!-- ${page.url} -->\n\n${page.markdown}`);
  return parts.join('\n---\n\n');
}

async function allPages(): Promise<Map<string, PageMarkdown>> {
  const slugs = pageSlugs();
  const pages = await Promise.all(slugs.map(slug => pageMarkdown(slug)));
  return new Map(slugs.flatMap((slug, index) => (pages[index] ? [[slug, pages[index]]] : [])));
}

function markdownUrl(pathname: string): string {
  return `${SITE_URL}${pathname}.md`;
}

/** `title` and `description` from the page's `export const metadata = {...}`. */
function pageMetadata(tree: Root): {title: string; description?: string} {
  for (const node of tree.children) {
    if (node.type !== 'mdxjsEsm') {
      continue;
    }
    for (const statement of node.data?.estree?.body ?? []) {
      if (statement.type !== 'ExportNamedDeclaration') {
        continue;
      }
      if (statement.declaration?.type !== 'VariableDeclaration') {
        continue;
      }
      for (const declarator of statement.declaration.declarations) {
        if (
          declarator.id.type === 'Identifier' &&
          declarator.id.name === 'metadata' &&
          declarator.init
        ) {
          const value = evaluate(declarator.init) as {title: string; description?: string};
          return {title: value.title, description: value.description};
        }
      }
    }
  }
  throw new Error('Page has no `export const metadata`');
}

/** Swap MDX-only nodes for plain Markdown, and make links absolute. */
function convert<T extends RootContent>(nodes: T[], pathname: string): T[] {
  return nodes.flatMap(node => convertNode(node, pathname) as T[]);
}

function convertNode(node: RootContent, pathname: string): RootContent[] {
  switch (node.type) {
    case 'mdxjsEsm':
    case 'mdxFlowExpression':
    case 'mdxTextExpression':
      return [];
    case 'mdxJsxFlowElement':
    case 'mdxJsxTextElement':
      return convertElement(node, pathname);
    case 'link':
      return [
        {...node, url: absoluteUrl(node.url, pathname), children: convert(node.children, pathname)},
      ];
    default:
      if ('children' in node) {
        return [
          {...node, children: convert(node.children as RootContent[], pathname)} as RootContent,
        ];
      }
      return [node];
  }
}

function convertElement(node: JsxElement, pathname: string): RootContent[] {
  const children = () => convert(node.children as RootContent[], pathname);
  switch (node.name) {
    case 'LanguageCode':
      // Every language's sample, one after another. A <ForLanguage> here is
      // that language's sample, so it's labelled with the language alone.
      return (node.children as RootContent[]).flatMap(child =>
        isElement(child, 'ForLanguage')
          ? labelled(
              `${languageLabels(child)}:`,
              convert(child.children as RootContent[], pathname)
            )
          : convertNode(child, pathname)
      );
    case 'ForLanguage':
      return labelled(`${languageLabels(node)} only:`, children());
    case 'CodeFile': {
      const filename = String(attribute(node, 'filename'));
      const source = attribute(node, 'source') as string | undefined;
      const caption: PhrasingContent[] = [{type: 'inlineCode', value: filename}];
      if (source) {
        caption.push(
          {type: 'text', value: ' ('},
          {
            type: 'link',
            url: `${REPO_URL}/${source}`,
            children: [{type: 'text', value: 'full file'}],
          },
          {type: 'text', value: ')'}
        );
      }
      caption.push({type: 'text', value: ':'});
      return [{type: 'paragraph', children: caption}, ...children()];
    }
    case 'Code':
      return [codeElement(node)];
    case 'Callout': {
      const type = String(attribute(node, 'type') ?? 'note');
      const label = `${type[0]?.toUpperCase()}${type.slice(1)}:`;
      return [{type: 'blockquote', children: labelled(label, children()) as BlockContent[]}];
    }
    case 'Table':
      return [table(node, pathname)];
    case 'PhaseFlow':
      return [phaseList(node)];
    default:
      throw new Error(
        `No Markdown for <${node.name}>. Add it to convertElement in lib/markdown.ts.`
      );
  }
}

function isElement(node: RootContent, name: string): node is JsxElement {
  return (
    (node.type === 'mdxJsxFlowElement' || node.type === 'mdxJsxTextElement') && node.name === name
  );
}

/** `<ForLanguage lang="python,typescript">` as "Python, TypeScript". */
function languageLabels(node: JsxElement): string {
  return String(attribute(node, 'lang'))
    .split(',')
    .map(id => getLanguage(id.trim())?.label ?? id.trim())
    .join(', ');
}

/** Put a bold label in front of the first paragraph, or above the content. */
function labelled(label: string, children: RootContent[]): RootContent[] {
  const strong: PhrasingContent = {type: 'strong', children: [{type: 'text', value: label}]};
  const [first, ...rest] = children;
  if (first?.type === 'paragraph') {
    return [{...first, children: [strong, {type: 'text', value: ' '}, ...first.children]}, ...rest];
  }
  return [{type: 'paragraph', children: [strong]}, ...children];
}

/** `<Code language="sh">{`...`}</Code>`: the code is the expression inside. */
function codeElement(node: JsxElement): Code {
  const expression = findExpression(node.children as RootContent[]);
  if (!expression) {
    throw new Error('<Code> needs its code as a {`...`} expression');
  }
  return {
    type: 'code',
    lang: attribute(node, 'language') as string | undefined,
    value: String(evaluate(expressionOf(expression.data?.estree))),
  };
}

function findExpression(
  nodes: RootContent[]
): Extract<RootContent, {type: 'mdxFlowExpression' | 'mdxTextExpression'}> | undefined {
  for (const node of nodes) {
    if (node.type === 'mdxFlowExpression' || node.type === 'mdxTextExpression') {
      return node;
    }
    const found = 'children' in node ? findExpression(node.children as RootContent[]) : undefined;
    if (found) {
      return found;
    }
  }
  return undefined;
}

function table(node: JsxElement, pathname: string): Table {
  const columns = attribute(node, 'columns') as string[];
  const rows = attribute(node, 'rows') as string[][];
  const row = (cells: string[]) => ({
    type: 'tableRow' as const,
    children: cells.map(cell => ({type: 'tableCell' as const, children: inline(cell, pathname)})),
  });
  return {type: 'table', children: [row(columns), ...rows.map(row)]};
}

function phaseList(node: JsxElement): List {
  const phases = attribute(node, 'phases') as Array<{
    command: string;
    description: string;
    title: string;
  }>;
  return {
    type: 'list',
    ordered: true,
    spread: false,
    children: phases.map(phase => ({
      type: 'listItem',
      spread: false,
      children: [
        {
          type: 'paragraph',
          children: [
            {type: 'strong', children: [{type: 'text', value: phase.title}]},
            {type: 'text', value: ' ('},
            {type: 'inlineCode', value: phase.command},
            {type: 'text', value: `): ${phase.description}`},
          ],
        },
      ],
    })),
  };
}

/** Parse a table cell's Markdown, like `` `--case NAME` ``, into inline nodes. */
function inline(text: string, pathname: string): PhrasingContent[] {
  const [first] = cellParser.parse(text).children;
  const children = first?.type === 'paragraph' ? (first as Paragraph).children : [];
  return convert(children, pathname);
}

/** Links to other pages point at their Markdown, as absolute URLs. */
function absoluteUrl(url: string, pathname: string): string {
  if (url.startsWith('#')) {
    return `${markdownUrl(pathname)}${url}`;
  }
  if (!url.startsWith('/')) {
    return url;
  }
  const [path = '', hash] = url.split('#');
  const target = PAGES.some(page => page.href === path) ? markdownUrl(path) : `${SITE_URL}${path}`;
  return hash ? `${target}#${hash}` : target;
}

function attribute(node: JsxElement, name: string): unknown {
  const attr = node.attributes.find(
    candidate => candidate.type === 'mdxJsxAttribute' && candidate.name === name
  );
  if (!attr || attr.type !== 'mdxJsxAttribute') {
    return undefined;
  }
  if (attr.value === null || attr.value === undefined) {
    return true;
  }
  if (typeof attr.value === 'string') {
    return attr.value;
  }
  return evaluate(expressionOf(attr.value.data?.estree));
}

function expressionOf(program: Program | null | undefined): Expression {
  const statement = program?.body[0];
  if (statement?.type !== 'ExpressionStatement') {
    throw new Error('Expected an expression');
  }
  return statement.expression;
}

/** The value of a literal expression, like the arrays and objects passed to <Table>. */
function evaluate(node: Expression): unknown {
  switch (node.type) {
    case 'Literal':
      return node.value;
    case 'ArrayExpression':
      return node.elements.map(element => {
        if (!element || element.type === 'SpreadElement') {
          throw new Error('Spreads and holes are not supported');
        }
        return evaluate(element);
      });
    case 'ObjectExpression':
      return Object.fromEntries(
        node.properties.map(property => {
          if (property.type !== 'Property' || property.computed) {
            throw new Error('Only plain object properties are supported');
          }
          const key =
            property.key.type === 'Identifier'
              ? property.key.name
              : String(evaluate(property.key as Expression));
          return [key, evaluate(property.value as Expression)];
        })
      );
    case 'TemplateLiteral':
      return node.quasis
        .map((quasi, index) => {
          const expression = node.expressions[index];
          return (
            (quasi.value.cooked ?? quasi.value.raw) +
            (expression ? String(evaluate(expression as Expression)) : '')
          );
        })
        .join('');
    case 'MemberExpression':
      if (
        node.object.type === 'MemberExpression' &&
        node.object.object.type === 'Identifier' &&
        node.object.object.name === 'process' &&
        node.object.property.type === 'Identifier' &&
        node.object.property.name === 'env' &&
        node.property.type === 'Identifier'
      ) {
        return ENV[node.property.name] ?? '';
      }
      throw new Error('Only `process.env.X` member expressions are supported');
    default:
      throw new Error(`Can't evaluate a ${node.type} in MDX`);
  }
}

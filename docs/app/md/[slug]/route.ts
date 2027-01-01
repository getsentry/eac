import {pageMarkdown, pageSlugs} from '@/lib/markdown';

// Each page as Markdown. next.config.ts rewrites `/<slug>.md`, and `/<slug>`
// requested with `Accept: text/markdown`, to here.

export const dynamicParams = false;

export function generateStaticParams() {
  return pageSlugs().map(slug => ({slug}));
}

export async function GET(_request: Request, ctx: RouteContext<'/md/[slug]'>) {
  const {slug} = await ctx.params;
  const page = await pageMarkdown(slug);
  if (!page) {
    return new Response(null, {status: 404});
  }
  return new Response(page.markdown, {
    headers: {'Content-Type': 'text/markdown; charset=utf-8', Vary: 'Accept'},
  });
}

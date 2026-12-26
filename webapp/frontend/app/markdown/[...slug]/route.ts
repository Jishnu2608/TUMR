import { asMarkdown, docs, markdownHref } from "@/lib/docs";

export const dynamic = "force-static";
export const dynamicParams = false;

const parts = (href: string) => href.replace("/markdown/", "").split("/");

export function generateStaticParams() {
  return docs.map((d) => ({ slug: parts(markdownHref(d)) }));
}

/** Every documentation page as plain Markdown, named in the page's head and in llms.txt. */
export async function GET(_: Request, { params }: { params: Promise<{ slug: string[] }> }) {
  const path = (await params).slug.join("/");
  const doc = docs.find((d) => parts(markdownHref(d)).join("/") === path);
  return doc
    ? new Response(asMarkdown(doc), { headers: { "Content-Type": "text/markdown; charset=utf-8" } })
    : new Response("Not found\n", { status: 404 });
}

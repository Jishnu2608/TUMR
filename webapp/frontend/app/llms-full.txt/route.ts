import { asMarkdown, docs } from "@/lib/docs";
import { faq } from "@/lib/faq";
import { site } from "@/lib/site";

export const dynamic = "force-static";

/** The guides and answers in one text file (llmstxt.org). The long references keep their own files. */
export function GET() {
  const questions = faq.map((f) => `## ${f.q}\n\n${f.a}`).join("\n\n");
  const pages = docs.filter((d) => d.group !== "Reference").map(asMarkdown);
  const text = [`# ${site.shortName}\n\n> ${site.definition}\n\n${questions}\n`, ...pages].join("\n---\n\n");
  return new Response(text, { headers: { "Content-Type": "text/plain; charset=utf-8" } });
}

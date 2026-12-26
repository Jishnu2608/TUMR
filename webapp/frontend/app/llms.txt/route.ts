import { docGroups, docs, markdownHref } from "@/lib/docs";
import { site } from "@/lib/site";

export const dynamic = "force-static";

/** The site for AI assistants (llmstxt.org): what TUMR is, and the documentation as a list. */
export function GET() {
  const lines = [
    `# ${site.shortName}`,
    "",
    `> ${site.definition} It prepares the Android toolchain, runs ${site.frameworks.join(", ")} and web apps on an emulator or a USB phone, and gives AI coding agents the screen, the errors and the controls over MCP.`,
    "",
    `It works with ${site.agents.join(", ")} and other MCP clients. The command line tool is \`${site.command}\`.`,
    "",
    ...docGroups.flatMap((g) => [
      `## ${g}`,
      "",
      ...docs.filter((d) => d.group === g).map((d) => `- [${d.title}](${site.url}${markdownHref(d)}): ${d.search?.description ?? d.description}`),
      "",
    ]),
    "## Everything in one file",
    "",
    `- [Guides and answers](${site.url}/llms-full.txt)`,
    "",
    "## Get it",
    "",
    `- [Download](${site.url}/download/): installer, portable version and checksums`,
    `- [Source code](${site.repository})`,
    `- [Security](${site.url}/security/)`,
    `- [Privacy](${site.url}/privacy/)`,
    "",
  ];
  return new Response(lines.join("\n"), { headers: { "Content-Type": "text/plain; charset=utf-8" } });
}

import { site } from "@/lib/site";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import GithubSlugger from "github-slugger";

/** One documentation page: where its text comes from and where it sits in the navigation. */
export type DocPage = {
  slug: string[];
  title: string;
  description: string;
  /** Title and text for search results and shared links, where they say more than the page's own. */
  search?: { title?: string; description?: string };
  group: "Start" | "Guides" | "Questions" | "Reference" | "Help";
  /** generated = a copy of a repository document (content/generated); site = written for the site. */
  source: { kind: "generated" | "site"; file: string; format: "md" | "mdx" };
};

/** RD-4, AP-15: Mate's guide joins the site with its first release (`mate-v…` on GitHub): then `true`. */
export const mateIsOut: boolean = process.env.NEXT_PUBLIC_MATE_PREVIEW === "1"; // a look at it before the release

const all: DocPage[] = [
  {
    slug: ["which-path"],
    title: "Which path is for you",
    description: "Desktop app, VS Code, your coding agent or a terminal: what to install, and what only a person can do.",
    search: { description: "TUMR as a desktop app, in VS Code, through your coding agent or in a terminal: what to install for each, and what only a person can do." },
    group: "Start",
    source: { kind: "generated", file: "which-path.md", format: "md" },
  },
  {
    slug: ["getting-started"],
    title: "Getting started",
    description: "Install, run the setup wizard, run your first app and connect your coding agent.",
    search: { title: "Getting started on Windows 11", description: "Install TUMR on Windows 11, let it prepare the Android toolchain, run your first app and connect Claude Code, Codex or another coding agent." },
    group: "Start",
    source: { kind: "generated", file: "getting-started.md", format: "md" },
  },
  {
    slug: ["requirements"],
    title: "Requirements",
    description: "What your PC needs, what the runtime installs for you, and what it never changes.",
    search: { title: "System requirements", description: "What your Windows 11 PC needs for the Android emulator and builds, what TUMR installs for you, and what it never changes." },
    group: "Start",
    source: { kind: "site", file: "requirements.mdx", format: "mdx" },
  },
  {
    slug: ["concepts"],
    title: "How it works",
    description: "The Runtime Core, its clients, sessions, devices and where files go.",
    search: { title: "How it works", description: "How TUMR runs your Android app for an AI agent: the Runtime Core, its clients, sessions, devices and where files go." },
    group: "Start",
    source: { kind: "site", file: "concepts.mdx", format: "mdx" },
  },
  {
    slug: ["guides", "create-project"],
    title: "Create a new project",
    description: "A new Expo, React Native, Flutter, Kotlin or Java project with the official tools, connected to your coding agent.",
    group: "Guides",
    source: { kind: "generated", file: "create-project.md", format: "md" },
  },
  {
    slug: ["guides", "kotlin-java"],
    title: "Kotlin and Java (Gradle)",
    description: "Run an Android Studio project through its own Gradle wrapper.",
    search: { title: "Run Kotlin and Java Android apps", description: "Run a Kotlin or Java Android project from your editor, terminal or AI agent, through its own Gradle wrapper, on an emulator or a USB phone." },
    group: "Guides",
    source: { kind: "site", file: "guide-kotlin-java.mdx", format: "mdx" },
  },
  {
    slug: ["guides", "flutter"],
    title: "Flutter",
    description: "Hot reload, hot restart and full rebuilds on the emulator or your phone.",
    search: { title: "Run Flutter apps with hot reload", description: "Run a Flutter app on an Android emulator or a USB phone on Windows: hot reload, hot restart and full rebuilds, for you and your AI agent." },
    group: "Guides",
    source: { kind: "site", file: "guide-flutter.mdx", format: "mdx" },
  },
  {
    slug: ["guides", "react-native-expo"],
    title: "React Native and Expo",
    description: "Expo Go, Expo dev builds and bare React Native with Metro.",
    search: { title: "Run React Native and Expo apps on Windows", description: "Run Expo Go projects, Expo dev builds and bare React Native apps on an Android emulator or a USB phone, with Metro and Fast Refresh." },
    group: "Guides",
    source: { kind: "site", file: "guide-react-native.mdx", format: "mdx" },
  },
  {
    slug: ["guides", "agents"],
    title: "Coding agents (MCP)",
    description: "Connect Claude Code, Codex or another MCP client; tools and permissions.",
    search: { title: "Connect Claude Code, Codex and other agents (MCP)", description: "Give Claude Code, Codex or another MCP client an Android emulator: run the app, see the screen, read errors, tap and type. Setup, tools and permissions." },
    group: "Guides",
    source: { kind: "generated", file: "agents.md", format: "md" },
  },
  {
    slug: ["guides", "vscode"],
    title: "VS Code",
    description: "The extension: run on the emulator or your phone, the preview in a panel, problems, Copilot agent mode.",
    search: { title: "VS Code extension with Android preview", description: "Run your app on an Android emulator or phone from VS Code: the phone in a panel beside your code, build errors and crashes as problems, Copilot agent mode." },
    group: "Guides",
    source: { kind: "generated", file: "vscode.md", format: "md" },
  },
  {
    slug: ["guides", "phones"],
    title: "Your phone over USB",
    description: "Run, preview and debug your app on a real Android phone connected by USB.",
    search: { title: "Run your app on an Android phone over USB", description: "Run, preview and debug your app on a real Android phone connected by USB, on Windows, with live changes and its screen beside your code." },
    group: "Guides",
    source: { kind: "generated", file: "phones.md", format: "md" },
  },
  {
    slug: ["guides", "tumr-mate"],
    title: "TUMR Mate",
    description: "Open your projects on your phone without installing each one, over a cable or Wi-Fi, with live changes.",
    search: { title: "TUMR Mate: open your projects on your Android phone", description: "TUMR Mate opens your projects on an Android phone or emulator in seconds, over USB or Wi-Fi, with live changes, and makes demos that run without your PC." },
    group: "Guides",
    source: { kind: "generated", file: "tumr-mate.md", format: "md" },
  },
  {
    slug: ["guides", "web-apps"],
    title: "Web apps",
    description: "A web app (Vite, Next.js, plain HTML) in Chrome on the emulator or your phone, with its errors as problems.",
    search: { title: "Test web apps in Chrome on Android", description: "Open a Vite, Next.js or plain HTML app in Chrome on an Android emulator or phone, with JavaScript errors as problems at file and line." },
    group: "Guides",
    source: { kind: "generated", file: "web-apps.md", format: "md" },
  },
  {
    slug: ["guides", "versions"],
    title: "Supported versions",
    description: "The versions of Flutter, Expo, React Native, Kotlin and web frameworks tested with TUMR.",
    search: { title: "Supported framework versions", description: "Which versions of Flutter, Expo, React Native, Kotlin, the Android Gradle Plugin, Vite and Next.js are tested with TUMR on Android." },
    group: "Guides",
    source: { kind: "generated", file: "versions.md", format: "md" },
  },
  {
    slug: ["guides", "phone-testing"],
    title: "Help test on your phone",
    description: "Phones tested so far, and the checks volunteers can run on theirs.",
    search: { description: "Android phones tested with TUMR so far, by maker and Android version, and the checks volunteers can run on theirs." },
    group: "Guides",
    source: { kind: "generated", file: "phone-testing.md", format: "md" },
  },
  {
    slug: ["guides", "device-profiles"],
    title: "Device profiles",
    description: "Phone, foldable and tablet sizes, and switching between them.",
    search: { title: "Phone, foldable and tablet emulator sizes", description: "Test your app on compact, standard and large phones, a fold, a flip and a tablet, and switch between the sizes while it runs." },
    group: "Guides",
    source: { kind: "site", file: "guide-devices.mdx", format: "mdx" },
  },
  {
    slug: ["answers", "claude-code-android-emulator"],
    title: "How do I give Claude Code an Android emulator?",
    description: "Install TUMR on Windows 11 and add its plugin to Claude Code. Claude can then run your Android app on an emulator, see its screen, tap, type and read errors.",
    search: { title: "Give Claude Code an Android emulator" },
    group: "Questions",
    source: { kind: "site", file: "answer-claude-code-android-emulator.mdx", format: "mdx" },
  },
  {
    slug: ["answers", "codex-android-app"],
    title: "How do I let Codex run and test an Android app?",
    description: "Connect Codex to TUMR on Windows 11 with one command. Codex can then build your Android app, run it on an emulator or USB phone, and fix errors it sees.",
    search: { title: "Let Codex run and test an Android app" },
    group: "Questions",
    source: { kind: "site", file: "answer-codex-android-app.mdx", format: "mdx" },
  },
  {
    slug: ["answers", "flutter-ai-agent-windows"],
    title: "How do I run a Flutter app from an AI agent on Windows?",
    description: "Use TUMR: it installs the Flutter SDK your project asks for, runs the app on an Android emulator or phone, and gives your AI agent hot reload, screen and errors.",
    search: { title: "Run a Flutter app from an AI agent" },
    group: "Questions",
    source: { kind: "site", file: "answer-flutter-ai-agent-windows.mdx", format: "mdx" },
  },
  {
    slug: ["answers", "react-native-expo-ai-agent"],
    title: "How do I run a React Native or Expo app from an AI agent on Windows?",
    description: "Use TUMR: it starts Metro, runs the app on an Android emulator or USB phone, and gives your AI agent Fast Refresh, the screen and errors with file and line.",
    search: { title: "Run a React Native or Expo app from an AI agent" },
    group: "Questions",
    source: { kind: "site", file: "answer-react-native-expo-ai-agent.mdx", format: "mdx" },
  },
  {
    slug: ["answers", "ai-agent-real-android-phone"],
    title: "How can an AI agent test my app on a real Android phone?",
    description: "Connect the phone by USB, allow USB debugging and approve it in TUMR. Your AI agent can then install the app, see its screen, use it and read its errors.",
    search: { title: "Let an AI agent test on a real Android phone" },
    group: "Questions",
    source: { kind: "site", file: "answer-ai-agent-real-android-phone.mdx", format: "mdx" },
  },
  {
    slug: ["answers", "mcp-server-for-android"],
    title: "Is there an MCP server that lets an AI agent run Android apps?",
    description: "Yes. TUMR includes a local MCP server for Android on Windows 11: it builds and runs apps on emulators and USB phones and gives agents the screen, input and errors.",
    search: { title: "An MCP server for Android apps" },
    group: "Questions",
    source: { kind: "site", file: "answer-mcp-server-for-android.mdx", format: "mdx" },
  },
  {
    slug: ["reference", "cli"],
    title: "tumr command reference",
    description: "Every tumr command and option, generated from the program's own help.",
    search: { title: "tumr command-line reference" },
    group: "Reference",
    source: { kind: "generated", file: "cli-reference.md", format: "md" },
  },
  {
    slug: ["reference", "mcp"],
    title: "MCP tool reference",
    description: "Every tool the tumr MCP server offers, with its arguments, generated from the product.",
    group: "Reference",
    source: { kind: "site", file: "reference-mcp.mdx", format: "mdx" },
  },
  {
    slug: ["reference", "agent-clients"],
    title: "Agent client reference",
    description: "Where Claude Code, Codex, Grok Build, Claude Desktop and VS Code read their MCP servers, and what tumr writes for each.",
    group: "Reference",
    source: { kind: "generated", file: "agent-clients.md", format: "md" },
  },
  {
    slug: ["troubleshooting"],
    title: "Troubleshooting",
    description: "Problems by category: symptoms, likely cause, how to check and how to fix.",
    search: { description: "Fix Android emulator, build, phone and agent problems with TUMR: symptoms, likely cause, how to check and how to fix." },
    group: "Help",
    source: { kind: "generated", file: "troubleshooting.md", format: "md" },
  },
  {
    slug: ["uninstall"],
    title: "Uninstall and your data",
    description: "What is installed where, what uninstalling removes and what it keeps.",
    search: { description: "What TUMR installs and where, what uninstalling removes, what it keeps, and how to delete the downloaded Android tools too." },
    group: "Help",
    source: { kind: "generated", file: "uninstall-and-data.md", format: "md" },
  },
];

export const docs = all.filter((d) => mateIsOut || d.slug.at(-1) !== "tumr-mate");

export const docGroups = ["Start", "Guides", "Questions", "Reference", "Help"] as const;

export function docHref(d: DocPage) {
  return `/docs/${d.slug.join("/")}/`;
}

export function findDoc(slug: string[]) {
  return docs.find((d) => d.slug.join("/") === slug.join("/"));
}

const contentRoot = join(process.cwd(), "content");

export function readSource(d: DocPage): string {
  const dir = d.source.kind === "generated" ? "generated" : "docs";
  let text = readFileSync(join(contentRoot, dir, d.source.file), "utf8");
  // the page renders its own title: drop the document's first h1
  text = text.replace(/^# .*\n+/, "");
  return text;
}

export function readGenerated(file: string): string {
  return readFileSync(join(contentRoot, "generated", file), "utf8").replace(/^# .*\n+/, "");
}

export type TocItem = { depth: 2 | 3; text: string; id: string };

/** h2 / h3 of a markdown text, with the ids rehype-slug will give them. */
export function toc(markdown: string): TocItem[] {
  const slugger = new GithubSlugger();
  const items: TocItem[] = [];
  let fenced = false;
  for (const line of markdown.split("\n")) {
    if (line.startsWith("```")) fenced = !fenced;
    if (fenced) continue;
    const m = /^(#{2,3}) (.+)$/.exec(line);
    if (m) {
      const text = m[2].replace(/`/g, "").replace(/\[(.*?)\]\(.*?\)/g, "$1").trim();
      items.push({ depth: m[1].length as 2 | 3, text, id: slugger.slug(text) });
    }
  }
  return items;
}

/** Repository-relative markdown links → site routes. */
const linkMap: Record<string, string> = {
  "README.md": "/docs/",
  "getting-started.md": "/docs/getting-started/",
  "which-path.md": "/docs/which-path/",
  "requirements.md": "/docs/requirements/",
  "agents.md": "/docs/guides/agents/",
  "create-project.md": "/docs/guides/create-project/",
  "vscode.md": "/docs/guides/vscode/",
  "clients.md": "/docs/reference/agent-clients/",
  "troubleshooting.md": "/docs/troubleshooting/",
  "privacy-and-security.md": "/privacy/",
  "uninstall-and-data.md": "/docs/uninstall/",
  "phones.md": "/docs/guides/phones/",
  "web-apps.md": "/docs/guides/web-apps/",
  "versions.md": "/docs/guides/versions/",
  // before its first release Mate's guide is read in the repository
  "tumr-mate.md": mateIsOut ? "/docs/guides/tumr-mate/" : `${site.repository}/blob/main/docs/user/tumr-mate.md`,
  "phone-testing.md": "/docs/guides/phone-testing/",
  "cli-reference.md": "/docs/reference/cli/",
  "SECURITY.md": "/security/",
  "CONTRIBUTING.md": "/open-source/#contributing",
  "CODE_OF_CONDUCT.md": "/open-source/#code-of-conduct",
  "THIRD_PARTY_NOTICES.md": "/licences/",
};

export function rewriteHref(href: string | undefined): string | undefined {
  if (!href || /^[a-z]+:/i.test(href) || href.startsWith("#") || href.startsWith("/")) return href;
  const [path, hash] = href.split("#");
  const base = path.split("/").filter(Boolean).pop() ?? "";
  if (base === "" || base === "security") return "/security/";
  // licences are read in the repository; TUMR Mate has its own
  if (base === "LICENSE") return `${site.repository}/blob/main/${path}`;
  const target = linkMap[base];
  if (!target) return href;
  return hash && !target.includes("#") ? `${target}#${hash}` : target;
}

/** The address of a page's text as plain Markdown, for AI assistants and coding agents. */
export function markdownHref(d: DocPage) {
  return `/markdown/${d.slug.join("/")}.md`;
}

/** A page as plain Markdown: the site's own components become headings and quotes, links are whole. */
export function asMarkdown(d: DocPage): string {
  const whole = (href: string) => {
    const to = rewriteHref(href) ?? href;
    return to.startsWith("/") ? `${site.url}${to}` : to.startsWith("#") ? `${site.url}${docHref(d)}${to}` : to;
  };
  let fenced = false;
  const text = readSource(d)
    .split("\n")
    .map((line) => {
      if (line.startsWith("```")) fenced = !fenced;
      if (fenced || d.source.format === "md") return line;
      return line
        .replace(/^<Step title="([^"]*)">$/, "### $1")
        .replace(/^<Callout[^>]*title="([^"]*)"[^>]*>$/, "**$1**")
        .replace(/^<\/?(Steps|Step|Callout)[^>]*>$/, "")
        .replace(/^<McpToolTable \/>$/, `The list with every argument: ${site.url}/docs/reference/mcp/`)
        .replace(/^<VirtualizationDiagram \/>$/, "");
    })
    .join("\n")
    // tables made of data: their rows as a list
    .replace(/<RequirementTable[\s\S]*?\/>/g, (t) =>
      [...t.matchAll(/\{([^{}]*)\}/g)].map((m) => [...m[1].matchAll(/:\s*"((?:[^"\\]|\\.)*)"/g)].map((v) => v[1]).join(": ")).filter(Boolean).map((r) => `- ${r}`).join("\n"),
    )
    .replace(/(!?)\[([^\]]*)\]\(([^)\s]+)\)/g, (_, img, label, href) => (img ? (label ? `(Picture: ${label})` : "") : `[${label}](${whole(href)})`))
    .replace(/\n{3,}/g, "\n\n")
    .trim();
  return `# ${d.title}\n\n> ${d.description}\n\nSource: ${site.url}${docHref(d)}\n\n${text}\n`;
}

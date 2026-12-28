import { CursorGlow } from "@/components/motion/CursorGlow";
import type { Metadata, Viewport } from "next";
import { geistMono, geistSans } from "./fonts";
import "./globals.css";
import { ThemeScript } from "@/components/theme/ThemeScript";
import { SiteHeader } from "@/components/site/SiteHeader";
import { SiteFooter } from "@/components/site/SiteFooter";
import { site } from "@/lib/site";
import { latestStable, loadManifest } from "@/lib/releases";

// Search engines may list the site (DEC-045, owner 2026-12-24); also app/robots.ts and app/sitemap.ts.
export const metadata: Metadata = {
  // the short name: it is what people search for, and search results cut titles after about 60 letters
  title: { default: `${site.shortName}: Android runtime for AI coding agents on Windows`, template: `%s · ${site.shortName}` },
  description:
    "See and test your Android app while Claude Code, Codex or another AI agent writes it: emulator or USB phone beside your code, errors sent back. Free, open source.",
  applicationName: site.name,
  metadataBase: new URL(site.url),
  alternates: { canonical: "./" }, // each page names its own address
  // search results want an icon above 48 px at an address that never changes; app/favicon.ico adds itself
  icons: {
    icon: [
      { url: "/icon-192.png", sizes: "192x192", type: "image/png" },
      { url: "/icon.svg", sizes: "any", type: "image/svg+xml" },
    ],
    apple: { url: "/apple-icon.png", sizes: "180x180", type: "image/png" },
  },
  // shared links: title and text are the page's own, the picture is app/opengraph-image.png
  openGraph: { type: "website", siteName: site.shortName, locale: "en_GB", url: "./" },
  twitter: { card: "summary_large_image" },
  verification: {
    google: site.verification.google ?? undefined,
    other: site.verification.bing ? { "msvalidate.01": site.verification.bing } : undefined,
  },
};

export const viewport: Viewport = {
  themeColor: [
    { media: "(prefers-color-scheme: light)", color: "#ffffff" },
    { media: "(prefers-color-scheme: dark)", color: "#1b1f24" },
  ],
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  const hasRelease = latestStable(loadManifest()) !== null;
  return (
    <html lang="en" className={`${geistSans.variable} ${geistMono.variable}`} suppressHydrationWarning>
      <head>
        <ThemeScript />
      </head>
      <body className="min-h-dvh flex flex-col">
        <a
          href="#main"
          className="sr-only focus:not-sr-only focus:fixed focus:left-4 focus:top-4 focus:z-[100] focus:rounded-sm focus:bg-highlight focus:px-4 focus:py-2.5 focus:font-semibold focus:text-highlight-ink"
        >
          Skip to content
        </a>
        <SiteHeader hasRelease={hasRelease} />
        <main id="main" className="flex-1" tabIndex={-1}>
          {children}
        </main>
        <SiteFooter />
        <CursorGlow />
      </body>
    </html>
  );
}

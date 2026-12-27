"use client";

import { useLayoutEffect } from "react";
import { PageError } from "@/components/site/PageError";
import { Wordmark } from "@/components/site/Wordmark";
import { site } from "@/lib/site";
import { geistMono, geistSans } from "./fonts";
import "./globals.css";

/** The layout itself failed (header, footer, theme): this replaces the whole document. */
export default function GlobalError({ error }: { error: unknown; retry: () => void }) {
  // the script in <head> that picks the theme does not run again here
  useLayoutEffect(() => {
    let saved: string | null = null;
    try {
      saved = localStorage.getItem("theme");
    } catch {
      /* storage blocked: the system's theme */
    }
    const dark = saved === "dark" || (saved !== "light" && matchMedia("(prefers-color-scheme: dark)").matches);
    document.documentElement.setAttribute("data-theme", dark ? "dark" : "light");
  }, []);
  return (
    <html lang="en" className={`${geistSans.variable} ${geistMono.variable}`} suppressHydrationWarning>
      <body className="flex min-h-dvh flex-col">
        <title>{`Page error · ${site.name}`}</title>
        <header className="wrap pt-6" role="img" aria-label={site.name}>
          <Wordmark />
        </header>
        <main id="main" className="flex-1">
          <PageError error={error} />
        </main>
      </body>
    </html>
  );
}

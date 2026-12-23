import localFont from "next/font/local";

/**
 * Self-hosted variable fonts (no font CDN, dev_plan §11.1): Geist and Geist Mono, SIL OFL 1.1.
 * Shared by the layout and the page that replaces it (global-error).
 */
export const geistSans = localFont({
  src: "../node_modules/geist/dist/fonts/geist-sans/Geist-Variable.woff2",
  variable: "--font-geist-sans",
  weight: "100 900",
  display: "swap",
});
export const geistMono = localFont({
  src: "../node_modules/geist/dist/fonts/geist-mono/GeistMono-Variable.woff2",
  variable: "--font-geist-mono",
  weight: "100 900",
  display: "swap",
});

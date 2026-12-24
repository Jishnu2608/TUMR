import type { MetadataRoute } from "next";
import { docHref, docs } from "@/lib/docs";
import { site } from "@/lib/site";

export const dynamic = "force-static";

/** Every page for people; `scripts/smoke.mjs` compares the list with the built pages. */
const pages = ["/", "/download/", "/releases/", "/docs/", "/security/", "/privacy/", "/licences/", "/open-source/"];

export default function sitemap(): MetadataRoute.Sitemap {
  return [...pages, ...docs.map(docHref)].map((p) => ({ url: `${site.url}${p}` }));
}

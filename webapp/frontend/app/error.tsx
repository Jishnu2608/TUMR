"use client";

import { PageError } from "@/components/site/PageError";

/** A script of a page failed: header and footer stay, the page is replaced. */
export default function RouteError({ error }: { error: unknown; retry: () => void }) {
  return <PageError error={error} />;
}

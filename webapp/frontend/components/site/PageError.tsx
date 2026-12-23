"use client";

import { useEffect, useRef } from "react";
import { ArrowRight, RotateCw } from "lucide-react";

/**
 * What a visitor sees when a script on the page fails; the same layout as the 404 page.
 * Both ways out load the page anew: the site keeps no state, and after an update of the site an
 * open page may ask for files that are gone, which only a fresh load cures.
 */
export function PageError({ error }: { error: unknown }) {
  const title = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    console.error(error);
    title.current?.focus(); // the content was replaced: screen readers start here
  }, [error]);
  return (
    <div className="wrap grid min-h-[60dvh] content-center pb-24 pt-16">
      <p className="eyebrow">Page error</p>
      <h1 ref={title} tabIndex={-1} className="t-page mt-5 max-w-2xl outline-none">
        Something went wrong on this page
      </h1>
      <p className="t-lead mt-5 max-w-xl">
        A script on the page stopped. Loading it again usually helps; the downloads and the documentation are not affected.
      </p>
      <ul className="mt-10 flex flex-wrap gap-3">
        <li>
          <button type="button" className="btn btn-primary" onClick={() => window.location.reload()}>
            Try again
            <RotateCw aria-hidden className="size-4" />
          </button>
        </li>
        <li>
          {/* a plain link on purpose: a full load, not a step of the router that just failed */}
          {/* eslint-disable-next-line @next/next/no-html-link-for-pages */}
          <a href="/" className="btn btn-secondary">
            Go to the home page
            <ArrowRight aria-hidden className="btn-icon size-4" />
          </a>
        </li>
      </ul>
    </div>
  );
}

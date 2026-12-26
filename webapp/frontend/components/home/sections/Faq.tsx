import { Reveal } from "@/components/motion/Reveal";
import { SectionHead } from "./SectionHead";
import { faq } from "@/lib/faq";

/**
 * R4: questions set as type, not boxes: large questions on hairlines, answers at reading measure.
 * R10: answers open and close with a short height transition where the browser supports
 * ::details-content (CSS only, no script; instant elsewhere and under reduced motion), and the
 * question shows a clear focus ring for keyboard users.
 */
export function Faq() {
  return (
    <section aria-labelledby="faq-title" className="section border-t border-line">
      <Reveal className="wrap grid gap-10 lg:grid-cols-12">
        <div className="min-w-0 lg:col-span-4">
          <SectionHead id="faq-title" label="Questions" title="Before you install" />
        </div>
        <div className="divide-y divide-line border-y border-line-strong lg:col-span-8">
          {faq.map((f) => (
            <details key={f.q} className="faq-item group" data-reveal>
              <summary className="faq-q flex min-h-16 cursor-pointer list-none items-center justify-between gap-6 py-5 text-[1.1875rem] font-medium tracking-[-0.01em] text-ink transition-colors hover:text-signal-ink [&::-webkit-details-marker]:hidden">
                {f.q}
                <span aria-hidden className="grid size-8 shrink-0 place-items-center rounded-full border border-line-strong text-ink-2 transition-transform group-open:rotate-45">
                  +
                </span>
              </summary>
              <p className="t-body max-w-[42rem] pb-6 text-ink-2">{f.a}</p>
            </details>
          ))}
        </div>
      </Reveal>
    </section>
  );
}

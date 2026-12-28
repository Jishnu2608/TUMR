import { cn } from "@/lib/cn";

/**
 * The long logo (`brand/logo.svg`, owner 2026-12-26): a phone, half real and half pixels, with its own
 * pointer, and the TUMR lettering. Inline, so it needs no extra request and follows the theme.
 * It has no name of its own: the link or heading around it says it.
 */
export function Wordmark({ className }: { className?: string }) {
  return (
    <svg viewBox="20 4 316.6 88" className={cn("block h-8 w-auto text-ink", className)} aria-hidden focusable="false">
      <path fill="currentColor" d="M43 92H34A14 14 0 0 1 20 78V18A14 14 0 0 1 34 4H43V12H34A6 6 0 0 0 28 18V78A6 6 0 0 0 34 84H43Z" />
      <path fill="currentColor" fillRule="evenodd" d="M46 4h8v8h-8ZM57 4h8v8h-8ZM68 13h8v8h-8ZM68 24h8v8h-8ZM68 35h8v8h-8Z" />
      <path fill="var(--logo-pointer)" d="M48 48L92 48L92 59L81 59L81 70L70 70L70 81L59 81L59 92L48 92Z" />
      <g transform="translate(110 20.5) scale(0.55)">
        <path fill="currentColor" d="M0 0H88V26H73.67A16.67 16.67 0 0 0 57 42.67V100H31V42.67H22.67V34.33H14.33V26H0Z" />
        <path fill="currentColor" d="M100 0H126V74H146A12 12 0 0 0 158 62V0H184V74A26 26 0 0 1 158 100H116.67V91.67H108.33V83.33H100Z" />
        <path fill="currentColor" d="M198 100V16.67H206.33V8.33H214.67V0H286A26 26 0 0 1 312 26V100H286V24H268V66H242V24H224V100Z" />
        <path fill="currentColor" fillRule="evenodd" d="M326 100V16.67H334.33V8.33H342.67V0H378A33 33 0 0 1 390 63.7L412 100H382L363 66H352V100ZM352 24V43H376A9.5 9.5 0 0 0 376 24Z" />
      </g>
    </svg>
  );
}

/** The logo of TUMR Mate (`brand/logo-mate.svg`): the same phone and lettering, and MATE in the pointer's blue. */
export function MateWordmark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 562 88" className={cn("block h-9 w-auto text-ink", className)} role="img" aria-label="TUMR Mate" focusable="false">
      <g transform="translate(-20 -4)">
        <path fill="currentColor" d="M43 92H34A14 14 0 0 1 20 78V18A14 14 0 0 1 34 4H43V12H34A6 6 0 0 0 28 18V78A6 6 0 0 0 34 84H43Z" />
        <path fill="currentColor" d="M46 4h8v8h-8ZM57 4h8v8h-8ZM68 13h8v8h-8ZM68 24h8v8h-8ZM68 35h8v8h-8Z" />
        <path fill="var(--logo-pointer)" d="M48 48L92 48L92 59L81 59L81 70L70 70L70 81L59 81L59 92L48 92Z" />
      </g>
      <g fill="currentColor" fillRule="evenodd" transform="translate(90 16.5) scale(.55)">
        <path d="M0 0H88V26H73.67A16.67 16.67 0 0 0 57 42.67V100H31V42.67H22.67V34.33H14.33V26H0Z" />
        <path d="M0 0H26V74H46A12 12 0 0 0 58 62V0H84V74A26 26 0 0 1 58 100H16.67V91.67H8.33V83.33H0Z" transform="translate(100 0)" />
        <path d="M0 100V16.67H8.33V8.33H16.67V0H88A26 26 0 0 1 114 26V100H88V24H70V66H44V24H26V100Z" transform="translate(198 0)" />
        <path d="M0 100V16.67H8.33V8.33H16.67V0H52A33 33 0 0 1 64 63.7L86 100H56L37 66H26V100ZM26 24V43H50A9.5 9.5 0 0 0 50 24Z" transform="translate(326 0)" />
      </g>
      <g fill="var(--logo-pointer)" fillRule="evenodd" transform="translate(338.6 16.5) scale(.55)">
        <path d="M0 100V16.67H8.33V8.33H16.67V0H88A26 26 0 0 1 114 26V100H88V24H70V66H44V24H26V100Z" />
        <path d="M0 100V16.67H8.33V8.33H16.67V0H62A26 26 0 0 1 88 26V100H62V70H26V100ZM26 24V46H62V34A10 10 0 0 0 52 24Z" transform="translate(128 0)" />
        <path d="M0 0H88V26H73.67A16.67 16.67 0 0 0 57 42.67V100H31V42.67H22.67V34.33H14.33V26H0Z" transform="translate(228 0)" />
        <path d="M0 0H78V24H26V38H68V62H26V76H78V100H16.67V91.67H8.33V83.33H0Z" transform="translate(328 0)" />
      </g>
    </svg>
  );
}

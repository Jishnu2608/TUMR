import type { Metadata } from "next";
import { PageShell, DocSection } from "@/components/site/PageShell";
import { readGenerated } from "@/lib/docs";
import { renderMarkdown } from "@/lib/mdx";

export const metadata: Metadata = {
  title: "Privacy",
  description: "What the runtime, TUMR Mate and this website collect: no account, no telemetry, no trackers and no cookies.",
};

export default async function PrivacyPage() {
  const app = await renderMarkdown(readGenerated("privacy-and-security.md"), "md");
  return (
    <PageShell
      eyebrow="Privacy"
      title="Privacy of the runtime, of TUMR Mate and of this site"
      lead="Neither the runtime, nor TUMR Mate, nor this website has an account, an analytics service or a cookie. Here is what each one stores and where."
    >
      <DocSection id="runtime" title="The runtime">
        {app}
      </DocSection>
      <DocSection id="mate" title="TUMR Mate, the Android app">
        <p>TUMR Mate opens your own projects on your phone, sent by TUMR on your PC.</p>
        <ul>
          <li>
            <strong>No account, no telemetry, no advertising.</strong> TUMR Mate collects nothing about you and sends nothing to the
            developer or to anybody else.
          </li>
          <li>
            <strong>It talks to your PC.</strong> Over a USB cable, or over your Wi-Fi after you scanned a code and confirmed it. The
            Wi-Fi connection is encrypted and tied to the certificate of your PC; a code works once, for five minutes. On the phone you
            can disconnect or forget the PC, on the PC you can forget the phone.
          </li>
          <li>
            <strong>What stays on the phone.</strong> The projects you opened, the data they saved, and the pairing with your PC, in the
            app&apos;s private storage. &ldquo;Forget project&rdquo; deletes a project with its data; uninstalling TUMR Mate deletes all of
            it. Android&apos;s cloud backup is switched off for it.
          </li>
          <li>
            <strong>Permissions belong to your projects.</strong> Camera, microphone, location, Bluetooth, NFC and notifications are there
            so that a project can ask for them. Android asks you each time as usual, and TUMR Mate itself uses none of them. Projects share
            one app: a permission you allow counts for all of them, and a project can read the files of the others, so open only projects you
            trust.
          </li>
          <li>
            <strong>Your projects are your own.</strong> What a project sends over the internet is decided by its code. The same goes for
            the libraries in it.
          </li>
          <li>
            <strong>Problems go to your PC.</strong> When a project fails, its error message goes to TUMR on your PC, where you and your
            coding agent see it.
          </li>
        </ul>
      </DocSection>
      <DocSection id="website" title="This website">
        <ul>
          <li>
            <strong>No trackers, no analytics, no cookies.</strong> The site loads no third-party script, font or image. Fonts are served
            from the site itself.
          </li>
          <li>
            <strong>One setting in your browser.</strong> If you choose light or dark, the choice is kept in your browser&apos;s local
            storage under the key <code>theme</code>. It never leaves your browser. Clear it to go back to your system setting.
          </li>
          <li>
            <strong>Search runs in your browser.</strong> The search box downloads one index file from this site and searches it locally.
            What you type is not sent anywhere.
          </li>
          <li>
            <strong>The page behind a pairing code.</strong> The address in the code carries the key after a <code>#</code>, which browsers
            keep to themselves. The page hands it to TUMR Mate on the same phone and sends it nowhere.
          </li>
          <li>
            <strong>Operating system check.</strong> The download page reads your browser&apos;s platform hint to say whether this computer
            can run the runtime. The result is shown to you and not stored or sent.
          </li>
          <li>
            <strong>No analytics.</strong> The site collects no usage data, uses no trackers and sets no cookies.
          </li>
        </ul>
      </DocSection>
    </PageShell>
  );
}

import { Hero } from "@/components/home/Hero";
import { ShowcaseStage } from "@/components/home/HeroShowcase";
import { DeviceLab } from "@/components/home/DeviceLab";
import { VsCode } from "@/components/home/VsCode";
import { Pillars } from "@/components/home/sections/Pillars";
import { HowItWorks } from "@/components/home/sections/HowItWorks";
import { FixLoop } from "@/components/home/FixLoop";
import { Mate } from "@/components/home/sections/Mate";
import { Frameworks } from "@/components/home/sections/Frameworks";
import { Agents } from "@/components/home/sections/Agents";
import { ArchitectureSection } from "@/components/home/sections/ArchitectureSection";
import { Privacy } from "@/components/home/sections/Privacy";
import { OpenSource } from "@/components/home/sections/OpenSource";
import { Faq } from "@/components/home/sections/Faq";
import { Close } from "@/components/home/sections/Close";
import { loadTools } from "@/components/docs/McpToolTable";
import { JsonLd } from "@/components/site/JsonLd";
import { latestStable, loadManifest } from "@/lib/releases";
import { faq } from "@/lib/faq";
import { site } from "@/lib/site";

export default function Home() {
  const tools = loadTools().map((t) => ({ name: t.name, annotations: { readOnlyHint: t.annotations.readOnlyHint } }));
  const release = latestStable(loadManifest());
  const hasRelease = release !== null;
  return (
    <>
      <JsonLd
        data={{
          "@context": "https://schema.org",
          "@graph": [
            { "@type": "WebSite", name: site.shortName, alternateName: [site.name, site.domain], url: `${site.url}/`, inLanguage: "en" },
            {
              "@type": "SoftwareApplication",
              name: site.shortName,
              alternateName: site.name,
              description: site.definition,
              applicationCategory: "DeveloperApplication",
              operatingSystem: "Windows 11",
              offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
              license: `${site.repository}/blob/main/LICENSE`,
              url: `${site.url}/`,
              image: `${site.url}/images/share.png`,
              sameAs: [site.repository, site.vscode.marketplace.url, site.vscode.openVsx.url],
              ...(release && { softwareVersion: release.version, datePublished: release.date, downloadUrl: `${site.url}/download/` }),
            },
            {
              "@type": "FAQPage",
              mainEntity: faq.map((f) => ({ "@type": "Question", name: f.q, acceptedAnswer: { "@type": "Answer", text: f.a } })),
            },
          ],
        }}
      />
      <Hero hasRelease={hasRelease} showcase={<DeviceLab poster={<ShowcaseStage />} />} />
      <Pillars />
      <HowItWorks />
      <Mate />
      <FixLoop />
      <Frameworks />
      <Agents tools={tools} />
      <VsCode />
      <ArchitectureSection />
      <Privacy />
      <OpenSource />
      <Faq />
      <Close hasRelease={hasRelease} />
    </>
  );
}

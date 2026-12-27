import type { Metadata } from "next";
import { PageShell } from "@/components/site/PageShell";
import { PairPhone } from "@/components/site/PairPhone";

export const metadata: Metadata = {
  title: "Connect to your PC",
  description: "The page behind the code that connects TUMR Mate on your phone to TUMR on your PC.",
  robots: { index: false, follow: false },
};

export default function PairPage() {
  return (
    <PageShell
      eyebrow="TUMR Mate"
      title="Connect to your PC"
      lead="TUMR Mate on this phone opens the projects of your PC over the same Wi-Fi."
    >
      <PairPhone />
    </PageShell>
  );
}

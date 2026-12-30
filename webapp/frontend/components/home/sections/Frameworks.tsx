import Link from "next/link";
import { Reveal } from "@/components/motion/Reveal";
import { FrameworkTabs } from "../FrameworkTabs";
import { SectionHead } from "./SectionHead";
import { Versions } from "./Versions";

/**
 * R4: split heading. R7: the comparison became one tab per framework with a panel of plain,
 * neutral facts (language, detection, installs, build and run, after you save, problems, limits),
 * all from the framework guides; readable without script (FrameworkTabs).
 */
export function Frameworks() {
  return (
    <section aria-labelledby="frameworks-title" className="section border-t border-line">
      <Reveal className="wrap">
        <SectionHead
          id="frameworks-title"
          label="Frameworks"
          layout="split"
          title="Kotlin, Java, Flutter, React Native and Expo"
          lead="One adapter per toolchain: Gradle for Kotlin and Java, Flutter, and React Native for React Native and Expo. Each uses the framework's own tools, so a project that builds in Android Studio or the Flutter CLI builds here."
        />
        <div className="mt-14" data-reveal>
          <FrameworkTabs />
        </div>
        <Versions />
        {/* release builds, new in 0.1.40 */}
        <div className="mt-12 grid gap-x-10 gap-y-3 border-t border-line pt-8 lg:grid-cols-12" data-reveal>
          <h3 className="t-sub lg:col-span-5">Ready to share? Build the release files</h3>
          <div className="min-w-0 lg:col-span-6 lg:col-start-7">
            <p className="t-body text-ink-2">
              One command makes the release APK and the AAB for Google Play, for all five frameworks. They are signed as your project says, and TUMR
              tells you how each file is signed.
            </p>
            <p className="mt-4 font-mono text-[0.9375rem] text-ink">tumr build --release</p>
          </div>
        </div>
        <p className="t-desc mt-8" data-reveal>
          Framework guides:{" "}
          <Link className="link" href="/docs/guides/kotlin-java/">Kotlin and Java</Link>,{" "}
          <Link className="link" href="/docs/guides/flutter/">Flutter</Link>,{" "}
          <Link className="link" href="/docs/guides/react-native-expo/">React Native and Expo</Link>.
        </p>
      </Reveal>
    </section>
  );
}

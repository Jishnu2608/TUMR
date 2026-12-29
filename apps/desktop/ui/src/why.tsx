// One line per wizard stage: why the developer should care about it (shown under each heading and
// as the step bar's tooltip).
import type { Step } from "./api";

export const STEP_WHY: Record<Step, string> = {
  scan: "Finds what this PC already has (JDK, Android SDK, Node, Flutter, virtualization), so nothing is installed twice. It changes nothing.",
  target: "On your own phone, on an emulator, or both. TUMR then installs only what that needs.",
  project: "Pick the folder of your app. TUMR reads it to learn the framework and the exact tool versions it needs.",
  plan: "TUMR looked at your PC and your project. What you have is used again, the rest it installs for you.",
  licences: "The Android SDK, the JDK and other tools come with their own terms; you accept them yourself before they are installed.",
  install: "Downloads and verifies each tool into the runtime's own folder; your PATH, JAVA_HOME and Android Studio stay untouched.",
  ready: "Checks that every installed tool actually works, so a later build cannot fail for a toolchain reason.",
  run: "TUMR builds your app and opens it in the phone window. From then on, saving a file is enough.",
  agents: "It gets your app's screen, errors and controls. When something breaks, it hears about it with the file and the line, and keeps fixing.",
};

export function Why({ step }: { step: Step }) {
  return <p className="why">{STEP_WHY[step]}</p>;
}

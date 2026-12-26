import { site } from "@/lib/site";

/** The questions on the homepage, also given to search engines as data (FAQPage). */
export const faq: { q: string; a: string }[] = [
  { q: "What is TUMR?", a: `${site.definition} TUMR stands for Toolchain Universal Mobile Runtime. It prepares the Android tools a project needs, builds and runs Kotlin, Java, Flutter, React Native, Expo and web apps, shows them live beside your code, and gives the agent the screen, the errors and the controls over MCP.` },
  { q: "Is TUMR free?", a: "Yes. TUMR is free and open source under the Apache License 2.0, also for commercial work. It has no account and no paid plan. Your coding agent keeps its own plan." },
  { q: "Does it replace Android Studio?", a: "No. It runs next to it. It uses its own adb server and its own SDK folder, so Android Studio and your existing SDKs keep working as before." },
  {
    q: "Does it work in VS Code?",
    // R4: the store sentence was out of date (the extension is published since 0.1.5).
    a: "Yes. The Toolchain Universal Mobile Runtime extension runs your app on the emulator or your USB phone from the Command Palette, shows the phone in a Mobile Preview panel beside your code, puts build errors and crashes in the Problems panel and connects Copilot's agent mode. It is on the VS Code Marketplace and Open VSX, and also installs from a .vsix file. It needs the runtime installed.",
  },
  { q: "Can it run my app on my own phone?", a: "Yes. Connect an Android phone (Android 10 or newer) by USB, run tumr device list, then tumr run --device <id>. Saved changes reach the phone live and its screen appears in the preview." },
  { q: "Does it run web apps?", a: "Yes. Vite, Next.js, other Node dev servers and plain HTML folders open in Chrome on the emulator or your phone, with JavaScript errors and failed requests as problems at file and line." },
  { q: "Can it build my app for Google Play?", a: "Yes. tumr build --release makes the release APK and the AAB, the file Google Play takes, for Kotlin, Java, Flutter, React Native and Expo. They are signed as your project says, and TUMR tells you how each file is signed. Uploading to Google Play stays with you." },
  { q: "Can it run iOS apps?", a: "The runtime is built for Android apps on Windows 11 x64. iOS apps need macOS and Xcode, Apple's own tools." },
  { q: "Which coding agents does it work with?", a: "Claude Code, Codex, Grok Build, Antigravity, Claude Desktop and VS Code each connect with one command, tumr agent setup, and tumr agent doctor checks the connection. Any other MCP client can start tumr mcp by hand. The claude.ai website and mobile app cannot reach a program on your PC." },
  { q: "Does my code leave my machine?", a: "No. The runtime has no cloud service. It downloads tools from their official publishers and nothing else, unless you run tumr update." },
  { q: "What does it need from my PC?", a: "Windows 11 x64, virtualisation turned on in the firmware, and room for the toolchain and one phone image. The requirements page lists each level." },
  { q: "How do I remove it?", a: "Uninstall it from Windows Settings. The uninstall guide lists every folder it created and how to remove the downloaded tools too." },
];

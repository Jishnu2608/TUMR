<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/logo-dark.svg" />
    <img src="brand/logo.svg" width="360" alt="TUMR, Toolchain Universal Mobile Runtime" />
  </picture>
</h1>

<p align="center">
  <strong>See and test your Android app while an AI coding agent builds it.</strong><br />
  A live emulator beside your code, errors your agent can act on, and a toolchain that sets itself up.
</p>

<p align="center">
  Windows 11 · Kotlin · Java · Flutter · React Native · Expo · Web apps · Claude Code · Codex · Grok Build · Antigravity · VS Code
</p>

<p align="center">
  <a href="https://www.tumr.workers.dev/"><strong>Website</strong></a> ·
  <a href="https://www.tumr.workers.dev/download/"><strong>Download</strong></a> ·
  <a href="https://www.tumr.workers.dev/docs/getting-started/"><strong>Getting started</strong></a>
</p>

<p align="center">
  <a href="docs/media/tumr.mp4"><img src="docs/media/tumr.webp" width="840" alt="Your agent changes the code, TUMR builds it and runs it on the phone over USB, an error comes back with file and line and is fixed. Then the agent's tool calls to TUMR, and the same app in the desktop window and on the phone." /></a><br />
  <sub>From your agent's code to a real device. <a href="docs/media/tumr.mp4">Watch with sound</a></sub>
</p>

---

**TUMR** (Toolchain Universal Mobile Runtime) is a free, open source runtime for Windows 11 that connects AI coding agents, such as Claude Code and Codex, to Android emulators and real phones. It builds and runs your app, shows it live and sends every error back to the agent.

## Why Toolchain Universal Mobile Runtime

AI coding agents write mobile code quickly, but they cannot see the app they are building, and setting up Android tooling by hand takes hours. Toolchain Universal Mobile Runtime closes that gap.

Open a project and run it. The runtime installs exactly what the project needs, boots an Android emulator or uses your phone over USB, builds and launches your app, and shows it live in a phone frame beside your editor. Your coding agent gets the same view you have: the screen, the errors with file and line, and the controls to tap, reload and check its own work.


## Use TUMR with your coding agent

Install the runtime first and open it once. Then:

| Agent | Install |
|---|---|
| Claude Code | `/plugin marketplace add Jishnu2608/TUMR`, then `/plugin install tumr@tumr` |
| Codex | `codex plugin marketplace add Jishnu2608/TUMR`, then install **tumr** in the app's Plugins directory |
| Grok Build | `tumr agent setup grok-build` in your project folder; as a plugin: see `plugins/cursor/README.md` |
| Antigravity | `tumr agent setup antigravity --plugin` |
| VS Code (Copilot) | Extension `tumr.tumr-vscode` (VS Code Marketplace or Open VSX), then **Connect Copilot (agent mode)** |
| Claude Desktop | The `.mcpb` file from the release page |
| Any MCP client | `tumr agent setup <agent>`, or `io.github.Jishnu2608/tumr` in the MCP Registry |

Details: [docs/user/agents.md](docs/user/agents.md).

## Highlights

- **Setup from your project.** It reads the project and installs only what is missing — JDK, Android SDK, emulator image, Flutter, Node.js, Git — from the official publishers, each download verified. Your existing tools and settings are never changed.
- **Your own Android phone over USB.** Plug it in, `tumr device list`, then `tumr run --device <id>`: Kotlin, Java, Flutter, React Native and Expo apps run on your phone, with saved changes applied live and the phone's screen in the preview ([guide](docs/user/phones.md)).
- **A phone frame beside your code.** A live, interactive emulator in a phone frame with a punch-hole camera and an in-display fingerprint sensor. Click and type in it like on a phone, rotate it, switch between phone, foldable and tablet sizes.
- **Every framework, one workflow.** Kotlin, Java, Flutter, React Native / Expo, and web apps in the device's Chrome, each built with its own tools. Saved files apply themselves: hot reload for Flutter, Fast Refresh for React Native, a quick rebuild for Kotlin and Java.
- **Web apps too, as a phone shows them.** Vite, Next.js, any Node dev server or a plain HTML folder, opened in Chrome on the emulator or your phone, with JavaScript errors and failed requests as problems ([guide](docs/user/web-apps.md)).
- **Problems your agent can act on.** Build errors, runtime errors and crashes are classified, de-duplicated and located at file and line — and marked as your code or the environment.
- **Agents that check their own work.** Claude Code, Codex, Grok Build, Antigravity, Claude Desktop and VS Code connect in one command. When an agent finishes, the runtime hands back any error it left, so it fixes it before stopping.
- **Built for VS Code too.** Run on the emulator or your phone from the Command Palette, see the phone in a panel beside your code, and find runtime problems in the Problems panel.
- **Private by design.** Everything runs on your computer. No account, no cloud service, no telemetry.

## Next to Android Studio

Android Studio is Google's complete IDE. TUMR is a small runtime that brings the running app to the editor and the coding agent you already use. They work side by side on one PC: TUMR keeps its tools in its own folder.

| | TUMR | Android Studio |
|---|---|---|
| Windows installer | **7.7 MB** | 1.5 GB |
| What it is | A runtime beside your own editor and agent | A complete IDE with editor, designer and profilers |
| PC memory | 8 GB with your own phone, 16 GB with the emulator | 8 GB, or 16 GB with the emulator; 32 GB recommended |
| Free disk space with the emulator | 20 GB | 16 GB; 32 GB or more recommended |
| Android tools | Reads your project and installs what it needs | Setup wizard and SDK Manager |
| Projects | Kotlin, Java, Flutter, React Native, Expo and web apps, one workflow | Native Android at its core, more through plugins |
| Coding agents | Claude Code, Codex, Grok Build, Antigravity, Copilot and any MCP client | Gemini's agent mode built in, with support for MCP servers |
| Runs on | Windows 11 | Windows, macOS, Linux and ChromeOS |

<sub>As of 29 December 2026: TUMR 0.1.40 and Android Studio Rabbit 3 (2026.2.3 Patch 1), from Google's [download page](https://developer.android.com/studio) and [system requirements](https://developer.android.com/studio/install). Both download the Android SDK and an emulator image after the installation. TUMR's own figures below were measured on one Windows 11 PC with the current development version.</sub>

### Built in Rust

The runtime, the command line and the desktop app's core are written in Rust, about 110,000 lines including the tests. For you that means:

- **Small.** The installer is about 200 times smaller than Android Studio's, and the installed app takes about 30 MB.
- **Light in the background.** The service uses about 22 MB of memory while it waits for your next run.
- **Quick to answer.** A command such as `tumr device list` typically returns in about 30 ms, so your agent spends its time on your code.
- **Native.** The programs are compiled for Windows and start directly. The desktop window uses the WebView2 that is part of Windows 11.
- **Memory-safe by design.** Rust's compiler rules out whole classes of memory errors in safe code, which suits a service that works beside you all day.

Your app itself is built by its own official tools, such as Gradle, Flutter and Metro, so the result is the same one you ship.

## Get started

1. **Install** — download the installer and run it. It installs for your Windows user, without administrator rights.
2. **Set up** — the setup wizard scans your PC, lets you choose your app's folder, and shows exactly what will be installed before anything downloads.
3. **Run** — one click (or `tumr run`) boots the emulator, builds your app and opens the live preview.
4. **Connect your agent** — one click (or `tumr agent setup claude-code`) gives your coding agent the runtime's tools.

```powershell
tumr run                          # build, launch and preview the app in this folder
tumr agent setup claude-code      # or codex, cursor, claude-desktop, vscode
```

The full walk-through is in the **[getting-started guide](docs/user/getting-started.md)**.

## Requirements

| | |
|---|---|
| Operating system | Windows 11 x64 (build 22000 or later) |
| Processor | Virtualization (VT-x / AMD-V) turned on in the firmware |
| Memory | 16 GB recommended, 8 GB minimum |
| Disk | About 30 MB for the app; 20 GB free for the Android tools and one emulator image |

The app tells you if anything is missing and turns on Windows Hypervisor Platform for you when needed. Details: [requirements](docs/user/requirements.md).

## Try it with the samples

[`sample-app/`](sample-app) contains six small apps to try it with: [Halden](sample-app/Halden-Kotlin), a watch and world clock (Kotlin), [Orrin](sample-app/Orrin-Flutter), a music player (Flutter), [Maison Vale](sample-app/Maison-Vale-React_Native), a furniture shop (React Native), [Tern](sample-app/Tern-Expo), personal finance (Expo), [Pois](sample-app/Pois-Web), a magazine (web), and [Alba](sample-app/Alba-Java), a weather station (Java). Open one and run it to see the runtime at work.

## Documentation

| Guide | |
|---|---|
| [Which path is for you](docs/user/which-path.md) | Desktop app, VS Code, your agent or a terminal: what to install |
| [Getting started](docs/user/getting-started.md) | Install, set up, run your first app and connect an agent |
| [Coding agents](docs/user/agents.md) | Connecting Claude Code, Codex, Grok Build, Antigravity and other MCP clients; tools and permissions |
| [VS Code](docs/user/vscode.md) | The extension: run on the emulator, phone preview panel, Problems panel, Copilot |
| [Troubleshooting](docs/user/troubleshooting.md) | Common problems and how to fix them |
| [Privacy and security](docs/user/privacy-and-security.md) | What the runtime does on your computer, and what it never does |
| [Command reference](docs/user/cli-reference.md) | Every `tumr` command |
| [Uninstall and your data](docs/user/uninstall-and-data.md) | Where everything is kept and how to remove it |

## Privacy and security

The runtime has no account and no telemetry, and it goes online only to download the tools you approved and to check for updates. Toolchains live in their own folder; your `PATH`, `JAVA_HOME`, `ANDROID_HOME` and Android Studio stay untouched. Agents get their own limited permissions, ask you before running a new folder, and every call is recorded.

Found a vulnerability? Please report it privately as described in [SECURITY.md](SECURITY.md).

## Contributing

Contributions are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build the project, run the checks and propose a change.

**No coding needed:** if you have an Android phone, you can help by running a few checks on it — see [Help test TUMR on your phone](docs/user/phone-testing.md) for the phones tested so far and how to report yours.

## Licence

Toolchain Universal Mobile Runtime is licensed under the [Apache License, Version 2.0](LICENSE); see also [NOTICE](NOTICE). The Android app **TUMR Mate** (folder `apps/tumr-mate`) has [its own licence](apps/tumr-mate/LICENSE): use the app freely and read its source; copying, changing or passing it on needs permission. If you use the project or build on it, a mention with a link back to this repository would be greatly appreciated. That is a request, not a condition of the licence. The name and logo follow the [trademark policy](TRADEMARKS.md).

Third-party components and their licences are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Android SDK components, the emulator, the JDK, Flutter and Node.js are downloaded from their publishers at your request and are never redistributed.

Android is a trademark of Google LLC. This project is not affiliated with or endorsed by Google.

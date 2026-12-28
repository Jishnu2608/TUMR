# Toolchain Universal Mobile Runtime for VS Code

> **Install the runtime first.** This extension drives Toolchain Universal Mobile Runtime, a free Windows app that sets up the Android tools and runs the emulator. Download `Toolchain-Universal-Mobile-Runtime_<version>_x64-setup.exe` from the [latest release](https://github.com/Jishnu2608/TUMR/releases/latest), install it (no admin rights needed) and open it once. Windows x64 only.

**Run your Android app on an emulator or your own phone without leaving VS Code** — for Kotlin, Java, Flutter (Dart) and React Native / Expo.

Toolchain Universal Mobile Runtime builds your app, boots an Android emulator and shows the running app in a phone frame beside your code. Saved files apply themselves, build errors and crashes land in the Problems panel, and Copilot's agent mode can see the screen and check its own changes.

## Features

**Run on Emulator.** One command from the Command Palette or the status bar checks the toolchain, boots the emulator, builds, installs and launches the app in the open folder. The first run asks you to trust the folder, because building runs the project's own scripts.

**Open in TUMR Mate.** TUMR Mate is an Android app that opens your projects without installing each one: choose the emulator or your phone, over the cable or Wi-Fi, and saved changes show up there. The Mobile Preview has a tab for it with three steps: get the app, connect, open the project.

**Run on Phone.** Plug in your Android phone by USB and run the app on it from the same menu; the phone's screen appears in the Mobile Preview (needs the runtime 0.1.39 or later).

**Mobile Preview.** The live phone screen in a panel beside your editor: click and type like on a phone, rotate it, take screenshots, switch between phone, foldable and tablet sizes, and stop the app. On the lock screen, or when your app asks for a fingerprint, an in-display fingerprint sensor appears — hold it to touch the sensor.

**Saved files apply themselves.** Flutter hot reload and React Native Fast Refresh in under 2 s; an incremental Gradle rebuild for Kotlin and Java.

**Problems where you look for them.** Build errors, runtime errors and crashes of the running app appear in the Problems panel with file and line, next to your compiler's own.

**Tests and release files.** Run the project's unit tests, or build the release APK and the AAB for Google Play, from the same menu.

**See what takes what.** *Memory and Processor Use* shows what the runtime, the emulator and the build tools take of your PC.

**Copilot agent mode.** *Connect Copilot* gives VS Code's agent the runtime's tools: status, problems, screenshots, taps, reloads and the fingerprint sensor, so it can test what it builds.

## Requirements

- **Windows 11 x64** with CPU virtualization turned on.
- **Toolchain Universal Mobile Runtime** installed on the same PC. It sets up the Android toolchain for your project and runs the emulator. Get it from the [latest release](https://github.com/Jishnu2608/TUMR/releases/latest); without it, the status bar shows **Mobile: install the runtime**, which opens that page.

The extension finds `tumr.exe` on `PATH` or in the default install folder. Elsewhere, run **Toolchain Universal Mobile Runtime: Locate tumr.exe** or set `tumr.path`.

## Getting started

1. Open your app's folder.
2. Click **Mobile** in the status bar, then **Run on Emulator**.
3. The phone appears in the **Mobile Preview** panel. Edit, save and watch it update.

| Command | |
|---|---|
| Toolchain Universal Mobile Runtime: Run on Emulator | Build, install and launch the app in the open folder |
| Toolchain Universal Mobile Runtime: Run on Phone… | Build, install and launch the app on your USB phone |
| Toolchain Universal Mobile Runtime: Open in TUMR Mate… | Open the project in TUMR Mate on the emulator or your phone |
| Toolchain Universal Mobile Runtime: Open Mobile Preview | The live phone beside the editor |
| Toolchain Universal Mobile Runtime: Reload (hot) · Restart the App · Rebuild and Reinstall · Stop the App | Apply changes or stop the app |
| Toolchain Universal Mobile Runtime: Run the Tests · Build the Release Files | Unit tests; release APK and AAB |
| Toolchain Universal Mobile Runtime: Memory and Processor Use | What takes how much of your PC |
| Toolchain Universal Mobile Runtime: Connect Copilot (agent mode) | Give Copilot the runtime's tools |
| Toolchain Universal Mobile Runtime: Locate tumr.exe | Point the extension at the runtime |

## Settings

| Setting | Default | |
|---|---|---|
| `tumr.path` | empty | Full path of `tumr.exe` |
| `tumr.openPreviewOnRun` | `true` | Open the Mobile Preview when a run starts |
| `tumr.problems` | `true` | Show the runtime's problems in the Problems panel |

## Privacy

Everything runs on your computer. The extension talks only to the Toolchain Universal Mobile Runtime on this PC; the preview streams over a local connection with a single-use token. No telemetry.

## Support

Questions and bug reports: [GitHub issues](https://github.com/Jishnu2608/TUMR/issues). Full guide: [VS Code](https://github.com/Jishnu2608/TUMR/blob/main/docs/user/vscode.md).

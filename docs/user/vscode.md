# VS Code

The **Toolchain Universal Mobile Runtime** extension runs your Android app on the emulator or on a phone connected by USB from VS Code: the live phone in a panel beside your code, build errors and crashes in the Problems panel, and the runtime's tools for Copilot's agent mode. It works the same for Kotlin, Java, Flutter (Dart), React Native / Expo, and web apps shown in the device's Chrome.

## Install
1. Install the Toolchain Universal Mobile Runtime itself (see [Getting started](getting-started.md)).
2. Install the extension from the [VS Code Marketplace](https://marketplace.visualstudio.com/items?itemName=tumr.tumr-vscode): in VS Code open **Extensions**, search **Toolchain Universal Mobile Runtime** and press **Install**, or run `code --install-extension tumr.tumr-vscode`. VS Code keeps it up to date. In Grok Build, Windsurf, VSCodium and other editors that use Open VSX, install it from [Open VSX](https://open-vsx.org/extension/tumr/tumr-vscode) the same way (search **Toolchain Universal Mobile Runtime**). The `tumr-vscode.vsix` file on each release works too (**Extensions › … › Install from VSIX…**).
3. Open your app's folder. The extension starts when the folder holds an Android, Flutter or React Native project; a **Mobile** item appears in the status bar (bottom left).

It finds `tumr.exe` on `PATH` or in `%LOCALAPPDATA%\Toolchain Universal Mobile Runtime`. Elsewhere: set **tumr.path**, or run **Toolchain Universal Mobile Runtime: Locate tumr.exe**. Inside this repository it also uses the newest `target\release` or `target\debug` build, so the samples work straight from a checkout.

The extension does not run in a workspace VS Code does not trust: running a project builds it with its own scripts.

## Use it
| Command (Command Palette › *Toolchain Universal Mobile Runtime*) | What it does |
|---|---|
| **Run on Emulator** | `tumr run` for the open folder in VS Code's terminal: checks the toolchain, boots the emulator, builds, installs, launches. The first time it asks to trust the folder. Opens the Mobile Preview |
| **Run on Phone…** (extension 0.1.10 or later, with TUMR 0.1.39 or later) | Lists the Android phones connected by USB (model and `d-` id) and runs the app on the one you pick, with the phone in the Mobile Preview. A phone waiting for "Allow USB debugging?" gets the steps; no phone → a connection check (`tumr device doctor`). See [Your phone over USB](phones.md) |
| **Open in TUMR Mate…** (extension 0.1.12) | Choose the emulator, a phone on the cable or one over Wi-Fi: the project opens in [TUMR Mate](tumr-mate.md) there, without being installed (`tumr mate start`). **Connect a phone over Wi-Fi…** shows the code to scan |
| **Open Mobile Preview** | The live phone beside the editor: click and type like on a phone, rotate, screenshot, reload, problems and logs (☰ / ⚠), the device menu, and the in-display fingerprint sensor on the lock screen. Its TUMR Mate tab has the same three steps as the desktop window: get the app, connect, open your project |
| **Reload (hot)** · **Restart the App** · **Rebuild and Reinstall** · **Stop the App** | The same as `tumr reload hot / restart / full` and `tumr run --stop` |
| **Run the Tests** · **Build the Release Files** (extension 0.1.12) | `tumr test` and `tumr build --release` for the open folder |
| **Memory and Processor Use** (extension 0.1.12) | `tumr status`: what the runtime, the emulator and the build tools take of your PC |
| **Connect Copilot (agent mode)** | `tumr agent setup vscode`: writes `.vscode/mcp.json` and the agent instructions (shows the changes first), so Copilot's agent mode can read the status and problems, take screenshots, tap, reload and use the fingerprint sensor |

Saved files apply themselves while the app runs: Flutter hot reload, React Native Fast Refresh, an incremental Gradle rebuild and reinstall for Kotlin and Java (under 40 s).

The **Problems** panel lists the running app's build errors, runtime errors and crashes with file and line, marked *Toolchain Universal Mobile Runtime*; problems of the toolchain or the device say *(environment)*. The status bar names your project and says when it is building, installing or starting; click it for all actions.

## Settings
| Setting | Default | What it does |
|---|---|---|
| `tumr.path` | empty | Full path of `tumr.exe` |
| `tumr.openPreviewOnRun` | `true` | Open the Mobile Preview when a run starts |
| `tumr.problems` | `true` | Show the runtime's problems in the Problems panel |

## Samples
`sample-app/` in the repository has six small apps, each with its own README: `Halden-Kotlin` (a watch and world clock), `Orrin-Flutter` (a music player), `Maison-Vale-React_Native` (a furniture shop), `Tern-Expo` (personal finance, an Expo dev build), `Pois-Web` (a magazine, a web app in the device's Chrome) and `Alba-Java` (a weather station). Open one folder in VS Code and run **Run on Emulator**. `Hardware Scan` is different: a light desktop terminal in Kotlin that tests a real phone's hardware (camera, sensors, Bluetooth …), for **Run on Phone…**.

## How it talks to the runtime
The extension starts `tumr rpc --stdio` and sends JSON requests through it to the local Runtime Core. Only preview, run, reload, stop and problem calls pass: no installs, no project trust, no agent administration. The preview frames come from the Core's socket on `127.0.0.1`, opened with a single-use token; the Core accepts it from VS Code's web view and the desktop app only.

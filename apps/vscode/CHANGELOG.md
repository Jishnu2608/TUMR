# Changelog

## 0.1.12

Needs the next version of Toolchain Universal Mobile Runtime (after 0.1.40).

- **Open in TUMR Mate…** in the menu and the Command Palette: choose the emulator, a phone on the cable or one over Wi-Fi, and the project opens there without being installed.
- **Run the Tests** runs your project's unit tests in the terminal, and **Build the Release Files** makes the release APK and the AAB for Google Play.
- **The status bar follows along:** it names your project and says when it is building, installing, starting or applying your change.
- **Memory and Processor Use** in the menu shows what the runtime, the emulator and the build tools take of your PC.
- **TUMR Mate in the Mobile Preview:** a second tab opens your folder on your phone without installing it: get the app, connect the phone, open the project. Each button runs a `tumr` command in the terminal, where you see it and answer its questions.
- **The Mobile Preview takes VS Code's theme:** light, dark or high contrast, whatever Windows is set to.
- **From the runtime:** the emulator plays the sound of your app, a run is finished when your app is on the screen, and Flutter's hot reload reaches a phone over Wi-Fi in about half a second.

## 0.1.11

- The Mobile Preview's size menu shows each device size next to its name and offers **Your own size…**: a fast size on the standard emulator, or an exact one with an emulator of its own (needs Toolchain Universal Mobile Runtime 0.1.40).
- While a phone is on screen, the size menu says "USB phone", with the emulator sizes in a list of their own.
- Notes such as "The phone's screen is off" go away with the next picture.

## 0.1.10

- **Run on Phone…**: a new command (also in the Mobile status-bar menu) lists the Android phones connected by USB — by model and id, never by serial number — and runs your app on the one you pick, with the phone in the Mobile Preview. A phone waiting for "Allow USB debugging?" gets the steps; when no phone is found it offers a connection check. Needs Toolchain Universal Mobile Runtime 0.1.38 or newer.

## 0.1.9

- The Mobile Preview can show a real Android phone connected by USB (with Toolchain Universal Mobile Runtime 0.1.38): the phone's screen live, with touch, keyboard, back / home / recents, volume and power; screens an app protects (banking apps, the fingerprint prompt) are explained instead of shown black, and the preview waits instead of freezing when the phone is unplugged.

## 0.1.8

- The Mobile Preview keeps working on PCs without WebGL2 (basic display driver, remote desktop, blocked graphics drivers): it draws with a plain 2D canvas instead of showing an error, and it restores itself after a graphics driver reset instead of freezing.
- With Toolchain Universal Mobile Runtime 0.1.37, the emulator in the preview recovers on its own when it stops drawing the app (restart, then software graphics if needed).

## 0.1.7

- Problems from the runtime now show what to do when the cause and the fix are known. For example, a React Native native build that hits Windows' 260-character path limit says to move the project to a shorter folder, delete `android\app\.cxx` and run again (that hint needs Toolchain Universal Mobile Runtime 0.1.36).

## 0.1.6

- New look: the Studio / Signal colours of Toolchain Universal Mobile Runtime. The icon keeps its shape (a phone showing an agent's prompt) on an ink tile with a blue prompt, and the Mobile Preview uses Signal Blue for actions and focus, coral for build progress and sage for a healthy connection, in light and dark themes.

## 0.1.5

- The Mobile Preview opens to the right of your code again, without taking the focus from the editor (0.1.4 tried to move it to the left).
- Without Toolchain Universal Mobile Runtime on the PC, the extension now says so and offers **Download the runtime**, which opens the latest release; the status bar shows **Mobile: install the runtime** and opens the same page.
- New command: Toolchain Universal Mobile Runtime: Download the Runtime.

## 0.1.4

- The Mobile Preview opens to the left of your code. Move it anywhere afterwards; it stays there.
- Connect Copilot now also adds the error loop: when Copilot's agent finishes a task and the app still has a build error, crash or runtime error, it is sent back to fix it (a long Gradle build is waited for first).
- Licensed under Apache-2.0.
- Needs Toolchain Universal Mobile Runtime 0.1.33 or later.

## 0.1.3

- New name: Toolchain Universal Mobile Runtime. The extension is now `tumr.tumr-vscode` and runs `tumr.exe` (the old `umr-vscode` extension can be uninstalled). Commands start with `tumr.`.
- Needs Toolchain Universal Mobile Runtime 0.1.32 or later.

## 0.1.2

- Foldable phones: each half turns on the hinge as you open or close it (fold like a book, flip like a laptop), with posture steps at 180°, 120°, 90°, 60° and 30° and the cover screen when closed.
- Front camera and side fingerprint key placed as on current foldables.
- Phone frame now fits the screen exactly, so the picture has no thin black bars.
- The preview needs Toolchain Universal Mobile Runtime 0.1.27 or later for the foldable controls.

## 0.1.1

- Mobile Preview uses the runtime's colours, light or dark as Windows is set.
- Clear toolbar icons (back, home, recent apps, rotate, screenshot, reload, self-test, problems) and a red Stop button that stops the app while the emulator stays on.
- In-display fingerprint sensor and phone frame as in the desktop app.

## 0.1.0

- First version: Run on Emulator, Mobile Preview panel (live screen, input, phone body, fingerprint sensor), reload / restart / rebuild / stop, runtime problems in the Problems panel, status bar, Connect Copilot.

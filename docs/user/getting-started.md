# Getting started

From nothing to your app in the preview with an agent fixing a bug.

## 1. Install
1. Download `Toolchain-Universal-Mobile-Runtime_<version>_x64-setup.exe` (or the portable ZIP).
2. Check the file: `Get-FileHash .\Toolchain-Universal-Mobile-Runtime_<version>_x64-setup.exe` must print the SHA-256 published with the release.
3. Run it: welcome, licence, folder, done. The last page opens the app and links to this guide. It installs for your Windows user only (no administrator rights) into `%LOCALAPPDATA%\Toolchain Universal Mobile Runtime` and adds a Start menu entry.

> Until releases are code-signed, Windows SmartScreen shows "Windows protected your PC". Choose **More info → Run anyway** only if the checksum matched.

The installer contains the desktop app and the `tumr` command line tool, with the Runtime Core that runs in the background and owns devices and sessions. The installer does not change your `PATH`. To use `tumr` from any terminal, tick **Use `tumr` in any terminal** on the app's Home screen, or run this once in PowerShell:

```powershell
& "$env:LOCALAPPDATA\Toolchain Universal Mobile Runtime\tumr.exe" path add
```

`tumr path remove` takes it out again. Only your user `PATH` changes, and only terminals opened afterwards see it. Until then, `tumr` prints commands with its full path, so you can copy them as they are.

## 2. First setup
Start **Toolchain Universal Mobile Runtime** from the Start menu. The path to your running app is at the side, from top to bottom: **Project**, **Device**, **Tools**, **Run**, **Agent**. Each step says what is set for your project and gets a tick when it is done, and a button at the end of each page takes you to the next one.

1. **Project.** Pick **I have a project** and choose its folder: TUMR finds out what it is (Kotlin/Java, Flutter, React Native, Expo, or a web app shown in the device's Chrome: see [Web apps](web-apps.md)). Or pick **Start a new one**, and TUMR makes it with you: see [Create a new project](create-project.md).
2. **Device.** On your phone, a project opens in **TUMR Mate** (one app for all projects, by cable or Wi-Fi) or is installed **as its own app**, the way your users get it (by cable). Or take the emulator, or both. Each choice shows its pros and cons first. With a phone, the page shows how to switch on USB debugging and tells you when the phone is ready. A phone-only setup leaves out the emulator and its system image, about 2.7 GB less to download (a Kotlin project then needs about 0.5 GB). Change it here at any time; **Tools** then brings what is missing. On the command line: `tumr plan --target phone|emulator|both` and `tumr install --target …`.

   ![Device: each choice shows what is good about it and what to keep in mind](images/wizard-runon.png)

3. **Tools.** TUMR looks at your PC (Windows build, virtualization, memory, disk, JDKs, SDKs, Node, Flutter, Git) and shows only what the project still needs, with sizes. Existing installs are reused, read-only.

   ![Tools: what will be installed, what is reused, and how big it is](images/wizard-plan.png)

   You accept each third-party **licence** (Android SDK, JDK …), then TUMR **installs**, resumable, verifying every download (and the publisher's signature on the JDK, Node.js, Git and Android tools). If Windows Hypervisor Platform is off, it asks once for administrator approval and a restart, then continues where it stopped. At the end it checks every installed tool.
4. **Run.** Starts the emulator (or uses your phone, if you chose it), builds and installs the project, and opens the live preview. The first build of a project can take several minutes.

   ![Run after a successful first start](images/wizard-run.png)

5. **Agent.** Lists the coding agents on your PC (Claude Code, Codex, Grok Build, Claude Desktop, VS Code, Antigravity) and connects the one you choose, showing every file it changes first (see step 4 below). It can also open the agent in your project.

**Home** holds all your projects, each with its own app icon. Pin up to three to keep them in front, and press **Rename** to call one what you like. Right-click a project for more: open its folder, **Remove from Home** (the folder stays on your PC) or **Delete project** (it goes to the Windows Recycle Bin). Pick one and press **Run**, and the phone on the right fills up while your app builds; one line below always says what to do next.

![Home with a project picked, ready to run](images/home.png)

The logo opens a page that shows how TUMR works. **Help** has the guide for the step you were on, all other guides, and a short description of your PC to copy when you report a problem. **Settings** also shows what TUMR found on your PC and how much of it TUMR takes now. The window fits beside your editor, at half a screen or as a narrow strip, and **Break** at the side opens three small games (Snake, Bricks, Sand) for the time a first build takes; the game stops by itself when your app is up.

Every step has a link to the part of this guide that explains it.

The same works with commands: `tumr doctor`, `tumr plan <folder>`, `tumr install <folder>`. **Prefer commands?** at the end of each step shows them for your project, ready to copy, and **Open PowerShell** opens PowerShell in the project folder with `tumr` ready to use.

## 3. Your first app
No app yet? **Create a new project** on the home screen (or `tumr create`) makes an empty Expo, React Native, Flutter, Kotlin or Java project and connects your agent to it: see [Create a new project](create-project.md).

**Run** at the side of the TUMR window does this for you. In a terminal, inside your project folder:

```powershell
tumr trust .        # once per folder: allows its build scripts to run
tumr run            # builds, boots a phone, installs, launches, opens the preview
```

The preview docks on the right of your screen, inside a phone body with thin bezels and a punch-hole front camera. Click and type in it like on a phone; the toolbar has back, home, recents, rotate, screenshot, reload, and **☰ / ⚠** for problems and logs.

Working in VS Code? The [VS Code extension](vscode.md) does the same from the Command Palette and shows the phone in a panel beside your code.

Saved files reload by themselves: Flutter hot reload, Metro Fast Refresh, and for Kotlin/Java an incremental Gradle rebuild and reinstall (under 40 s). `tumr reload full` forces a rebuild.

Using Google sign-in, Firebase or Maps? `tumr key show` prints the SHA-1 and SHA-256 fingerprints to register. `tumr key use studio` signs this project's builds with Android Studio's debug key, so both tools update the same installed app. In the TUMR window: Settings, **Signing key and fingerprints**.

`tumr build` makes the debug APK of a Kotlin or Java project and prints its path, with no device needed. `tumr build --release` makes the release APK and AAB of every Android project (Flutter, React Native and Expo too), signed as your project says; add `--debug-key` to try the release build on a device. In the TUMR window: Run, **Make a file of your app**.

`tumr test` runs a project's unit tests on your PC, with no device needed, and lists each failed test with its file and line. It works for Kotlin and Java (Gradle), Flutter (`flutter test`), and React Native, Expo and web projects (the `test` script of `package.json`, with Jest or Vitest). In the TUMR window: Run, **Run its tests**.

![The Problems panel of the preview window, with a "How to fix" link for each category](images/preview-problems.png)

`tumr session follow` prints the session's state each time it changes (device, app, problems) until you press Ctrl+C.

Other phone sizes: `tumr run --profile large` (or `compact`, `standard`, `fold`, `flip`, `tablet`), or the device menu in the preview.

## 4. Connect your agent
```powershell
tumr agent setup claude-code     # or: codex, grok-build, claude-desktop, vscode, antigravity
```
It shows exactly what it will write (the MCP server entry and short instructions for the agent) and asks first. **Agent** at the side of the TUMR window does the same with buttons:

![The Agent step: Connect shows the files it will change before anything is written](images/wizard-agent.png)
 Start your agent in the project folder; for Claude Code, approve the `tumr` MCP server when asked (`/mcp` lists it).

Claude Code, Codex, Grok Build, Antigravity and VS Code (GitHub Copilot) also get a **stop hook**: when the agent says it is done, the runtime waits for the rebuild its last saves started and, if the app does not build or crashed, hands the error (file, line, message) back to the agent so it fixes it before stopping. See [Agents](agents.md#problems-go-back-to-the-agent).

Then ask your agent something like: *"The app is running in the Toolchain Universal Mobile Runtime preview. Tapping the + button does nothing — find the problem with the tumr tools, fix it and check the screen."* The agent will read the runtime status, open the problem, edit the code, reload and look at a screenshot. See [Agents](agents.md).

## 5. When something goes wrong
`tumr problems` lists what failed, classified and with file and line; `tumr logs -f` follows the app's log. The [troubleshooting guide](troubleshooting.md) has the common causes; in the preview window's Problems panel, **How to fix** opens its section for that kind of problem.

## Updates
`tumr update --check` tells you whether a newer version exists; `tumr update` downloads it, checks its checksum and installs it. The app checks when it starts and every 8 hours while it is open. A toast in the app and in the phone window offers three ways to update: **Update now** (installs and reopens the app), **Update from the terminal** (copies `tumr update` for PowerShell) or **Download the installer** (opens the release page). **Later** hides it until the next version. When the app is minimised or behind other windows, a Windows notification says so once per version. The `tumr` command line checks at most once a day and, in a terminal, prints one line such as "Update available: 0.1.36 → 0.1.37. Run `tumr update` to install it." (never for scripts, agents or piped output). Nothing is installed without your click. Copies older than 0.1.34 cannot check: update them once with the installer. The check reads the release list of the project's GitHub Releases; set `manifest_url = "off"` under `[update]` in `%USERPROFILE%\.tumr\config.toml` to turn it off, or another URL for your own channel.

## When you take a break

Ten minutes after the last use TUMR saves the emulator and ends it, so your PC gets its memory back. An open phone window, a build, a saved file or a coding agent at work counts as use. Your apps and their data stay. When you go on, save a file or run the project: the emulator and your app start again by themselves. `tumr stop` ends everything at once.

## Fingerprint login on the emulator
When the phone shows its lock screen, or your app asks for a fingerprint (`BiometricPrompt`), an in-display fingerprint sensor appears near the bottom of the screen. Hold it with the mouse to put a finger on the sensor; it lights up while touched and disappears again once the phone is unlocked. To test fingerprint login in your app:

1. Set a screen lock on the emulator (Settings › Security & privacy › Device unlock › Screen lock, a PIN is enough).
2. Settings › Device unlock › Fingerprint: each time it says *Touch the sensor*, hold the sensor in the preview (or run `tumr device fingerprint`). Three touches enrol finger 1.
3. Lock the phone (power key) or open your app's fingerprint prompt, then touch the sensor: it unlocks or passes authentication.

`tumr device auth` shows whether the phone is locked, whether something waits for a finger, and how many are enrolled; `tumr device fingerprint down` / `up` hold the finger. Agents use the `fingerprint` tool. The emulator's own image keeps its sensor "on the back of the phone" in Settings texts; the preview draws it on the screen, as on current phones.

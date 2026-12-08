# Changelog

Release notes of Toolchain Universal Mobile Runtime. The **Release build** workflow takes the
section whose heading is the version in `Cargo.toml` (`## 0.1.34`) as the notes of the GitHub
release it drafts, so add that section before you run it. Changes not released yet go under
`## Unreleased` until then.

## Unreleased

### Web apps in the mobile preview (new)

- `tumr run` (and the agents' `run_project`) runs web apps: Vite, Next.js, Create React App and other Node dev servers, or a plain HTML folder. The page opens in Chrome on the emulator or on a USB phone, in TUMR's phone preview, never in a desktop browser. Guide: `docs/user/web-apps.md`; sample: `sample-app/sample-web`.
- JavaScript errors, `console.error` and failed requests of the page are problems with file and line (source maps from the dev server). Saved files reload the page, or the framework's own hot reload applies them.
- On a phone, agents read the screen only while the run's own Chrome tab is in front; DevTools goes through TUMR's adb, with no port opened on the PC.

### Agents and Code Mode

- Every MCP tool declares an output schema and returns structured results; failures carry a stable error code (`declined`, `approval_timeout`, `unavailable`, `busy`, `invalid_input`, ...).

## 0.1.38

**New: your app on a real Android phone over USB.** Includes VS Code extension 0.1.9 (phone in the Mobile Preview).

### Your phone over USB (new)

- **Run on a real Android phone** (Android 10 or newer) connected by USB: `tumr device list`, then
  `tumr run --device <id>`. Kotlin, Java, Flutter, React Native and Expo development builds; saved
  changes reach the phone (hot reload, Fast Refresh, quick rebuild). Phones are shown by an id
  (`d-…`), never by serial number, and are only used when you choose them.
- **Live preview of the phone** with touch, keyboard, back / home / recents, volume and power;
  protected screens (banking apps, fingerprint prompt, incognito) are explained instead of black.
- **Connection help:** `tumr device doctor` names why a phone is not seen (charge-only cable,
  USB debugging off, another adb holding it); `tumr device authorize` guides "Allow USB
  debugging?". Sessions reattach after unplugging, USB-mode changes and reboots.
- **Device log:** `tumr device logs` (filters, follow, sanitised export, delete), kept for the
  current and previous run (7 days, size limit), file contents / places / nearby device addresses
  masked before writing. Problems now say which phone and run they happened on.
- **App tools:** `tumr app stop|restart|clear|uninstall|info|perf|permissions`;
  `tumr device capabilities` (the hardware a phone reports). `tumr app permissions` names denied,
  permanently denied, not declared, restricted and "granted but failing" permissions with a fix.
- **Coding agents:** new MCP tools `list_devices`, `device_info`, `device_capabilities`,
  `build_status`, `device_logs`, `app_permissions`, `app_perf`, `select_device`, `start_app`,
  `restart_app`, `clear_app_data`, `uninstall_app`. Deleting asks you every time; agents see a
  phone's screen only while your app is in front.
- TUMR never changes a phone setting, never grants permissions, never uses root, and uses its own
  adb server (port 5137) so Android Studio and your adb keep theirs.
- Guide: [Your phone over USB](docs/user/phones.md). Help test more phones:
  [docs/user/phone-testing.md](docs/user/phone-testing.md).

### Security

- API methods without an explicit permission level now need admin (fail closed); every answer to
  an agent is sanitised; agents read project files only in trusted or granted folders.
- `tumr` commands that delete data, trust a folder, answer approvals, manage agent clients or run
  administrator steps need a person at a terminal (agents' piped commands are refused).

### Fixes

- An emulated x64 TUMR on an Arm PC now recognises the Arm PC.
- The website's MCP tool list is built from the newest `tumr.exe`.

## 0.1.37

**If you are on 0.1.36 or older, update once with `tumr update` in PowerShell, or with the
installer from the release page.** The **Update now** button in those versions does not install
anything (fixed below); from 0.1.37 on it works.

### Updates

- **Update now installs again.** Up to 0.1.36, **Update now** downloaded and checked the
  new version, closed the app, and then nothing was installed: the hidden helper that runs the
  installer was started in a way Windows PowerShell does not run at all. It now runs the installer,
  waits for it and opens the app again. Updating with `tumr update` in a terminal, or with the
  downloaded installer, was not affected.
- **A failed update says so.** Every update attempt is recorded. If an update did not install
  (the installer did not run, ended with an error, or left the old files), the update toast and
  `tumr update` say what happened instead of offering the same version again. Details are in
  `%USERPROFILE%\.tumr\logs\update.log`.

### Graphics and the emulator

- **A black app screen fixes itself.** When the emulator stops drawing the app (the app runs,
  but the screen stays black), TUMR restarts the emulator and the app. If the screen is black
  again right away, it switches to software graphics (slower) and says so in Problems. Also
  when the emulator's screen stays black at start, TUMR starts it again with software graphics.
  A graphics mode you chose yourself (`--gpu` or `config.toml`) is never replaced; `tumr run
  --gpu host` goes back to the graphics card.
- **Choose the emulator's graphics mode with `tumr run --gpu`.** On PCs where the app's screen
  stays black, `tumr run --gpu swiftshader` runs the emulator with software graphics
  (slower). The mode is remembered for later runs, and `tumr run --gpu host` switches back to the
  graphics card. A running emulator in another mode restarts. `gpu` under `[device]` in
  `config.toml` sets it permanently. `tumr run` says when the emulator does not use the graphics card.
- **Software graphics is now called `swiftshader`.** The current Android Emulator no longer
  lists `swiftshader_indirect` and `angle_indirect`, and treats both as SwiftShader software
  graphics (`angle_indirect` no longer uses Direct3D). The old names still work and mean the same.
- **TUMR knows your graphics card.** `tumr doctor` lists the active graphics adapters with their
  driver versions. On a PC without a graphics driver (Microsoft Basic Display Adapter) the
  emulator starts with software graphics right away. After a graphics driver update, the
  emulator's saved quick-start state is not reused (a fresh start instead), which avoids black
  screens.
- **The preview works without WebGL2.** On PCs whose graphics driver offers no WebGL2 (basic
  display driver, remote desktop, blocked drivers) the preview window now draws with a plain 2D
  canvas instead of showing an error. After a graphics driver reset (update, sleep, unplugged
  graphics card) it restores itself instead of freezing.
- **The emulator fits smaller PCs.** It gets half of the PC's processor threads (at least 2, at
  most 4) instead of always 4; PCs with 8 or more threads are unchanged.

### Your PC, explained

- **`tumr doctor` shows what your PC's hardware allows.** A new "Hardware" section lists the
  processor, the graphics adapters and drivers, whether TUMR runs under Windows' emulation, the
  emulator's graphics mode and why, and for each capability (building, the emulator, graphics,
  software fallback, preview, physical phones) whether it works here and the reason. It also
  shows the last emulator start and drawing checks with the renderer the emulator really used,
  which helps when reporting a problem. `tumr doctor --json` has the same under
  `environment.capabilities`.
- **Clearer answer when Hyper-V blocks the emulator.** If only the Android Emulator hypervisor
  driver (AEHD) is installed while Hyper-V, WSL 2, Windows Sandbox or Memory integrity keep
  Windows' own hypervisor running, `tumr doctor`, `tumr plan` and the setup wizard now say so and
  point to `tumr admin enable-whpx`, which works alongside them.
- **Arm PCs get a clear answer.** On a PC with an Arm processor (such as Snapdragon), `tumr
  doctor`, `tumr plan` and the setup wizard say that the Android Emulator does not run there, and
  `tumr install` downloads nothing, instead of offering x64 tools and a Windows setting that
  would not help.
- **Requirements say what was tested.** The requirements page lists the processor and graphics
  needs, what TUMR was tested on (Intel Core Ultra with Intel Arc graphics), and what it does on
  its own about graphics; troubleshooting has new entries for a black app screen and for a slow
  preview or software graphics.

## 0.1.36

- **Create a new project (TUMR Create).** Start from nothing: **Create a new project** in the app,
  or `tumr create` in PowerShell, makes an empty Expo, React Native, Flutter, Kotlin or Java
  project with each framework's official tool (Kotlin through Google's Android CLI, Java from
  TUMR's own template with the official Gradle wrapper). You get a minimal starting point, never a
  sample app. TUMR checks the tools the framework needs first and offers to install a missing one,
  and it checks the new project before it trusts it. If anything fails or you cancel, everything
  it made is removed. Projects can go in a new folder or an existing empty one; paths with spaces
  work. Guide: [Create a new project](https://github.com/Jishnu2608/TUMR/blob/main/docs/user/create-project.md).
- **Your agent, connected and opened.** Pick Claude Code, Codex, Cursor, Google Antigravity or
  GitHub Copilot (VS Code) for the new project. TUMR adds the `tumr` server to the agent's own
  settings once, if it is not there yet, plus the project's instructions. It shows every change
  first and backs up each file it changes. It can then open the agent in the project and say
  what it saw: app launched, folder opened, MCP connected, first tool call. It never shows
  something as done that it could not see. New commands: `tumr agent connect` and
  `tumr agent open`; `tumr agent clients` now shows each agent's state (ready, not configured,
  not installed, unsupported).
- **Update toast with your choice of how to update.** When a newer version is out, a small toast
  shows in the app and in the phone window: "Version X is available (you have Y)", a link to
  what's new, and three ways to update: **Update now** (as before: download, checksum check,
  install, reopen), **Update from the terminal** (copies `tumr update` to paste in PowerShell), or
  **Download the installer** (opens it on the release page). **Later** hides it until the next
  version. An open app checks again every 8 hours, not only at start. When the app is minimised
  or behind other windows, a Windows notification says a new version is out (once per version).
  The `tumr` command line tells you too, at most once a day, after a command run in a terminal;
  scripts, agents and `--json` output never see it, and `manifest_url = "off"` turns it off.
- **GPG signature checks for the JDK and Node.js.** On top of the checksum and the Windows
  publisher signature, the Temurin JDK download is checked against Eclipse Adoptium's GPG
  signature, and Node's checksum list against the Node.js release managers' signatures. A
  signature that does not match stops the install. A signature by a key this version does not
  know yet (for example a new Node releaser) installs with a warning.
- **Expo dev builds open straight into your app.** A development build now opens from Metro
  through its development link, at first launch and on restart, instead of stopping at the dev
  launcher. A missing Expo native module becomes one problem naming the package, with the
  `npx expo install` fix. A black emulator screen after a start or reload (a broken GPU session) is
  detected and reported with the fix. Warnings from dependencies go to the logs instead of the
  problems list.
- **Faster native rebuilds.** Gradle runs with its build cache (a clean rebuild of the Expo sample
  went from 96 s to 50 s). A full reload no longer leaves the old Metro running, and stopping
  cancels a reload in progress.
- **Windows path limit recognised.** When a React Native native module's C++ build fails with
  ninja's "Filename longer than 260 characters", the problem is now an environment problem (not
  your code) and comes with the fix: move the project to a shorter folder, delete
  `android\app\.cxx` and run again. The fix shows in the app, VS Code, `tumr problems` and in
  what your agent receives.
- The emulator no longer pops up "Screenshot taken with bug report" a while after it boots (the
  system image's virtual UWB chip filed a bug report; TUMR now switches UWB off).
- **VS Code extension 0.1.7:** problems from the runtime show what to do when the fix is known.
- Copies older than 0.1.34 have no update channel: update them once by hand with the installer
  from the release page.

## 0.1.35

- **New look: Studio / Signal.** The app icon, installer and Start menu icon, the desktop app,
  the VS Code extension and the agent plugins use the new colours: warm porcelain and ink, Signal
  Blue for actions and focus, coral for build progress and warnings, sage for a healthy connection.
  The logo keeps its shape (a phone showing an agent's prompt) on an ink tile with a blue prompt.
- **VS Code extension 0.1.6:** the new icon and the new colours in the Mobile Preview.
- The MCP bundle and the agent plugins carry the new icon.

## 0.1.34

- **Updates find you.** The app now checks the project's GitHub Releases when it starts and
  offers **Update now**; nothing is installed without your click, and only the small release list
  is downloaded. Turn it off with `manifest_url = "off"` under `[update]` in
  `%USERPROFILE%\.tumr\config.toml`. From this version on, new releases reach you by themselves.
- **Phone on the right.** When a coding agent starts the app, the phone window docks to the right
  of the screen, the same as `tumr run`.
- **VS Code extension 0.1.5:** offers **Download the runtime** when the runtime is not installed,
  and the Mobile Preview opens to the right of the code. Now on the VS Code Marketplace and Open VSX.
- Emulators made before the rename to `tumr` are renamed reliably even when Windows briefly holds
  their folder.
- The MCP bundle and the agent plugins link the latest release.

## 0.1.33

First public release (preview, Windows 11 x64).

- Installer (per user, no administrator rights), portable ZIP and command-line ZIP.
- MCP bundle (`.mcpb`) for Claude Desktop and the official MCP Registry.
- VS Code extension (`.vsix`), also on the VS Code Marketplace and Open VSX.
- Agent plugins for Claude Code, Codex, Cursor and Antigravity; the problem loop sends build
  errors, crashes and runtime errors back to the agent until the app is clean.
- Licensed under Apache-2.0.

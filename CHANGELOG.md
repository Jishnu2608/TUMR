# Changelog

Release notes of Toolchain Universal Mobile Runtime. The **Release build** workflow takes the
section whose heading is the version in `Cargo.toml` (`## 0.1.34`) as the notes of the GitHub
release it drafts, so add that section before you run it. Changes not released yet go under
`## Unreleased` until then.

## Unreleased

- **A new TUMR window:** the way to your running app is at the side, step by step: Project, Device, Tools, Run, Agent. Each step shows what is set for your project and what comes next, for a project you have and for a new one. Home holds all your projects, with a phone made of pixels that fills up while your app builds. Click the logo to see how TUMR works. Help brings the right guide for the step you are on, and every step also shows its commands, with a button that opens PowerShell in your project. The window works at full size, beside your editor or as a narrow strip. Pin up to three projects to keep them in front, and take a break with Snake, Bricks or Sand while a build runs: the game stops when your app is up.
- **The window works without a mouse:** Tab reaches everything with a clear ring, the arrow keys move through choices, Escape closes a question and brings you back, and the first Tab jumps past the side bar. Screen readers hear each page, its headings and what is done. Ctrl and + makes everything larger, the moving story has a pause button, and Windows' contrast themes are supported.
- **A new logo:** a phone, half real and half pixels, with its own pointer and the TUMR lettering. The desktop window, the installer, the Windows icons, TUMR Mate, the agent plugins, the website and the README show it. In the window's heading, the taskbar, the browser tab and TUMR Mate the symbol follows your dark or light theme, and it is drawn for each size, so it stays sharp.
- **The emulator starts reliably beside builds, scans and coding agents:** TUMR sees how busy your PC is and gives Android the time it needs, so a good quick start is kept and your graphics card stays in use. While you use the emulator it goes before builds, and Windows no longer moves it to a processor's slow cores.
- **Quick starts you can count on:** TUMR saves an emulator only when Android has come to rest, so it comes back the way you left it. After this update each emulator starts fresh once.
- **Your own screen sizes, better:** the phone window takes exactly their shape, also for wide ones, and coding agents tap at the right place on every size and on a closed foldable.
- **Touch works on a turned phone:** clicks in the phone window and an agent's taps land where you see them, also in landscape, on every size and on a closed Fold.
- **"System UI isn't responding" goes away by itself:** TUMR answers the dialog, and when Android keeps asking, it restarts Android's user interface. Your app stays open.
- **Every start shows a picture:** TUMR looks at the emulator's screen again after the first app, and starts it fresh when nothing is drawn.
- **A file of your app, from the window:** the Run page makes an APK to share, or the release files for a store, and shows them in their folder. It also runs your project's tests and names the file and line of what failed.
- **You see what you allowed, and take it back:** Settings lists the folders you trust. The Agent page shows what each coding agent may do, which permissions you gave for good, and what it did.
- **Everyday steps without a command:** stop the emulator or free its memory, start your app fresh, clear its data or uninstall it, copy the fingerprints of your signing key, and repair or remove a tool. Each place also shows its command.
- **Restart the emulator with one click:** when the screen stays black or freezes, TUMR says so in the phone window and offers "Restart the emulator". It starts fresh, your apps and their data stay, and your project opens again. The same button is always in the bar above the phone.
- **Stop an emulator, and it is back in a second:** a stopped emulator sleeps for 15 minutes without using your processor. Start it again, and your phone is there at once. It makes room by itself when your PC needs the memory, and `tumr device stop <size> --now` ends it right away.
- **Quick starts are quicker and take less memory:** a saved emulator is ready sooner and loads only the parts of its memory that it needs. Stopping it writes far less to your disk, and your own app is what TUMR checks the picture with.
- **The TUMR window rests with you:** its moving phone is lighter and stands still when nobody is at the window, so your PC stays quiet and your battery lasts.
- **Half-open foldables fit the window:** Fold and Flip stay fully visible at every angle.
- **Tidy up Home with a right-click:** run, rename or pin a project, open its folder or copy its path. "Remove from Home" takes it off the list and leaves its folder alone; "Delete project" asks first and moves the folder to the Windows Recycle Bin.
- **TUMR's logo in Task Manager:** its background program is now called "TUMR Runtime Core" there.
- **TUMR notices an emulator that hangs:** at a start it tries again by itself, and while you work it says so and names the command for a fresh start.
- **A React Native app that lost the screen while loading is opened again** after a few seconds, with a word about it.
- **Flutter apps start on an emulator that is still busy:** TUMR waits until the app is there instead of giving up early.
- **TUMR Mate where you look for your phone:** choose it in the setup, switch to it in the phone window's own tab, or start it from the home screen. Each place shows the code for the app, the connection and your project.
- **An Expo project as its own app, in one step:** TUMR offers to make the `android` folder it needs, says what changes in the project, and goes on after your yes. Coding agents now always ask you before they install a project as its own app.
- **Tap a project in TUMR Mate's list and it opens:** TUMR starts it on your PC by itself. A React Native or Expo project you closed a moment ago is back in seconds, because its dev server stays ready for ten minutes.
- **All your devices on one shelf:** phone, foldable and tablet stand side by side in their shape, lit when they are here. Their order decides where a project opens, and you can rename, reorder or forget each one. Two devices with the same name both stay paired.
- **One project on all your devices at once:** choose "All together", and phone, foldable and tablet show the same project side by side, with every saved change on all of them.
- **Flutter saves stay hot reloads:** folders that Flutter's own tool touches no longer start a full build.
- **TUMR Mate stays connected behind other apps:** put the phone aside, and a project you run on the PC still opens on it. After a longer pause it connects at once when you open it.
- **Your apps with their own icons:** the project list in TUMR and in TUMR Mate shows each project's icon, read from its files. Rename a project in TUMR, and the new name shows everywhere.
- **News about updates, for TUMR and TUMR Mate:** one small card tells you when either has a new version, and updates TUMR Mate on each of your phones. Say "Later", and the side bar keeps it at hand.
- **Uninstall TUMR Mate in Settings:** every device that has it is listed there, and TUMR asks before it removes anything.
- **Pair once, work anywhere:** TUMR Mate finds your PC again in another network, on your phone's own hotspot, and over USB tethering.
- **Tap twice, open once:** a second tap in TUMR Mate's list lets the project go on starting, and what starts now stands at the bottom, so the list stays where it is.
- **The right line, also after other changes:** a React Native error in a file you did not touch keeps its own line while you edit others. Expo 54 errors name file and line, and Next.js names the line each time the same error comes back.
- **A web page is ready when you can see it:** `tumr run` ends when the page has been drawn, so the first screenshot shows it.
- **A failed download is called one:** when Gradle cannot be downloaded, TUMR says so and that your project is fine.
- **An emulator that has grown gets a fresh start:** TUMR notices how much memory the emulator takes over its starts, gives it back with a full start when it is worth it, and keeps your apps and data.
- **A quick fix always shows:** when you repair a React Native error in the moment it appears, the error screen goes by itself, and live changes go on.
- **TUMR Mate in VS Code:** the Mobile Preview has a TUMR Mate tab with the same three steps: get the app, connect, open your project.
- **Update Flutter whenever you like:** TUMR notices another Flutter, gets the packages again and builds the app anew, so the first start fits. With several Flutter versions of its own, TUMR takes the newest.
- **Newest Flutter in TUMR Mate:** TUMR Mate opens projects built with Flutter 3.50.4.
- **Your PC stays yours while TUMR builds:** while you are at the keyboard, builds leave a quarter of the processors to your other programs. When you are away, they use the whole PC.
- **Build memory that fits your PC:** on PCs with less than 28 GB of memory, Gradle and Kotlin get a limit that suits the PC, and your project's files stay as they are. A project that needs more gets its own value back by itself.
- **Battery mode:** without the charger, nothing starts that you did not ask for. One click in the settings turns it off.
- **Memory back after ten minutes:** Gradle and Kotlin end ten minutes after the last build, sooner when memory is short. TUMR runs its own Gradle and leaves the one of Android Studio alone.
- **Back on your feet sooner:** when the emulator hangs at its start, TUMR notices it in about half a minute and starts it again by itself.
- **Your phone tells you when it is its turn:** when an install waits for a tap on the phone, TUMR says so.
- **Stop means stop:** a start in progress ends at once with `tumr run --stop` or `tumr mate stop`, whatever it was waiting for.
- **Phones stay connected on a busy PC:** TUMR gives its adb server more time under full load and brings a missing phone back by itself.
- **Expo plans are complete:** the Build-Tools version of Expo's own libraries is part of the plan.
- **Web errors arrive every time:** with Vite and Next.js an error shows up however quickly you save, and Vite's name the right line.
- **A white or stuck emulator screen repairs itself:** TUMR compares the emulator's display with what Android draws, starts the emulator again when they differ, and opens your project where you were.
- **The right Flutter for TUMR Mate with one yes:** TUMR offers to install the Flutter version that TUMR Mate carries beside an older one.
- **Supported versions in the guide:** which versions of each framework are tested with TUMR and open in TUMR Mate.
- **The emulator rests when you do:** ten minutes after the last use TUMR saves the emulator and ends it, which gives back its memory. Save a file or run your project, and both are there again.
- **See what takes what:** `tumr status`, the settings of the window and the VS Code menu show the memory and processor use of TUMR, the emulator and the build tools.
- **PCs with 8 GB:** setup recommends your phone, which leaves about 7 GB of memory free.
- **One after the other on smaller PCs:** a build waits until a freshly started emulator is calm, and up to a minute when hardly any memory is free.
- **Space back by itself:** a TUMR Mate that was built for your own projects goes when it was not used for 30 days.
- **Crashes with file and line, also without a cable:** when a project crashes in TUMR Mate over Wi-Fi, TUMR names the place in your code.
- **Hear your app:** the emulator plays the sound of your app on this PC.
- **Flutter's hot reload without a cable:** a saved change reaches your phone over Wi-Fi in about half a second, and the app keeps its state.
- **Your own videos and songs in TUMR Mate:** a Flutter project plays the media files it brings along.
- **Your notifications stay yours:** while a message or a call lies over your app on the phone, or you are switching to another app, an agent gets no picture and no text of the screen, and its taps wait.
- **"Ready" means visible:** a run is finished when your app is on the screen, so an agent's first picture shows it.
- **Six new samples:** a watch and world clock (Kotlin), a music player (Flutter), a furniture shop (React Native), personal finance (Expo), a magazine (web) and a weather station (Java) take the place of the calculators.
- **Hardware Scan:** the hardware test app is now a light desktop terminal with a key and a lamp for each piece of hardware. One key scans everything.
- **TUMR Mate tells you why a connection ended:** when you forget the phone on the PC, or a pairing code is too old, Mate says so in plain words.
- **TUMR Mate's licence, version 1.2:** what you may do stays the same. It now names the copyright holder, holds in every country, and has an address for commercial requests.
- **An installer that looks like TUMR:** the logo on each page, what setup does and what comes later in plain words, the Apache licence, and a link to the getting started guide at the end. Silent installs and updates work as before.
- **Removing TUMR from the command line is silent:** `winget uninstall` now takes TUMR off without opening a window, and your data stays.
- **Claude Desktop after an update:** when Claude Desktop was open while TUMR was installed or updated, the home screen, `tumr agent clients` and `tumr agent doctor` ask you to start it again, so its chats reach TUMR.
- **Your agent always knows what a long build does:** `run_project` answers after 50 seconds with the current step and the time, and `wait_for_app` goes on from there until the app runs. When a run ends early, `wait_for_app` says why.
- **Warnings stay warnings:** a running app with only build warnings lets your agent finish. The Problems panel still lists them, and **Send to agent** hands one over.
- **`tumr trust` clears its own message:** "not trusted yet" leaves the problem list as soon as the folder is trusted.
- **The emulator keeps Android quick:** when its Bluetooth service restarts again and again, TUMR switches Bluetooth off and on by itself.
- **The phone window finds the emulator again by itself:** it waits in plain words while the emulator stops, starts or restarts, and the picture comes back without a click.
- **A slow emulator is named as one:** when Android itself stops answering right after the emulator starts, TUMR says that the device was overloaded and leaves your app out of it.
- **Your app stays open when Android itself was slow:** TUMR answers Android's "isn't responding" message only while the message is on the screen.
- **Your agent reads screens that move:** `ui_tree` and `tumr ui` now describe a page with a running animation too, such as the start page of a new Expo project.
- **Quick starts you can rely on:** after a quick start TUMR looks whether apps are really drawn, and starts the emulator fresh by itself if they are not.
- **Web projects keep their port:** each project gets the same address at every start, so what the page has saved in the browser is there again.
- **Errors in Next.js server code come with file and line:** TUMR reads them from the dev server and points to your own source.
- **`flutter pub get` gets a second try:** when it stops answering, TUMR starts it again by itself.
- **The Desktop app runs projects on your phone from its home screen:** choose the emulator or the connected phone above your recent projects.
- **A missing package in an Expo project comes with the command that installs it.**
- **When Metro does not start, you see why:** TUMR shows the error itself, such as a missing package, with the command that repairs it.
- **`--cold` always starts fresh:** `tumr device use standard --cold` and `tumr run --cold` now also restart an emulator that is already running.
- **TUMR frees itself from a frozen adb:** when its own adb server stops answering, TUMR restarts it within a minute.
- **Quicker installs on phones:** some phones compile a whole app while they install it, which took minutes with large test builds. TUMR asks them to leave that out.
- **A repaired crash leaves the list:** when Android restarts the old app while your fix is being built, that second crash no longer counts against the fix.
- **Your phone appears when you plug it in:** the device menu of the phone window lists phones on the USB cable within seconds. Choose one, and your running app moves to it. A phone that still waits for "Allow USB debugging?" says so.
- **`tumr test` runs your unit tests:** one command for Kotlin, Java, Flutter, React Native, Expo and web projects, with no device needed. Each failed test comes with its file and line, and your agent gets the same with the `run_tests` tool.
- **The emulator is yours sooner:** a fresh start ends as soon as the emulator is ready; TUMR keeps its quick-start state at the first stop.
- **Web projects are "running" as soon as the page is open,** and they use the Android image you already have.
- **Quick starts after web work too:** TUMR closes Chrome on the emulator before it keeps the state.
- **Setup does two things at once:** the next part loads while the last one is unpacked.
- **Saves reach Flutter apps faster:** a single changed file is applied after 150 ms of quiet.
- **No save gets lost in heavy writing:** after an `npm install` or a build TUMR compares your files itself.
- **Back to the project before, and still warm:** with enough free memory its build tools stay ready for ten minutes.
- **Phone and emulator keep their own build:** going back to the other device needs no new build when nothing changed.
- **Less work for Android and your PC:** the phone window draws only when a new picture comes, and TUMR asks the emulator only when there is news about your app.
- **See where the time goes:** `tumr run --timings` shows each stage of a run.
- **See which project uses what:** `tumr components` names the projects behind each part, and `tumr clean --leftovers` frees emulator states that are never used.
- **Your agent can look while it waits:** logs, screenshots and the build's state answer while a long tool runs, and a cancelled wait ends at once.

## 0.1.40

The short version: your agent keeps fixing until the app is clean, also in the Codex app; the emulator starts in seconds with your apps and data still there; and TUMR now makes the release files for the store.

### Your agent finishes the job

- **The fix loop knows when to stop:** the loop belongs to your prompt and runs until the task is done and the app is clean. Your agent also stops when it ends its turn without changing a file or goes in circles, and the home screen says why. Your next prompt starts fresh. This replaces the fix budget (`--budget`).
- **A fix loop for the Codex app and for `grok` in the terminal:** `wait_for_app` tells the agent whether the task is done or what to fix next, also with the Codex Windows sandbox on. Your **Auto / Ask me / Off** setting applies.
- **Your agent hears about a crash before it stops:** after a rebuild TUMR looks at the device once more, so an app that closes right after its start goes back to the agent. A crash that is fixed leaves the list.
- **Agents hear that the app is on its way:** during the first build `wait_for_app` answers `busy` and what is running.
- **A notification when your agent waits for you:** when a request needs your answer and you work in another window, Windows shows a notification.
- **Clearer approval card:** "Always" appears where the answer is remembered, and each new card takes clicks after a short moment, so your answer goes to the request you read.

### Release files (new)

- **`tumr build --release`** makes the release APK and AAB of Kotlin, Java, Flutter, React Native and Expo projects, signed as your project says, and tells you how each file is signed. `--debug-key` signs them for a try on a device.
- **`tumr build`** makes the debug APK of a Kotlin or Java project, with no device needed.
- **`tumr key show`** prints the fingerprints that Google sign-in, Firebase and Maps ask for. **`tumr key use studio`** signs a project's builds with Android Studio's debug key, so both tools update the same app.

### Emulator

- **Your apps and their data stay:** TUMR saves the emulator's state when it stops, so the next start is quick and everything is still there.
- **Quick starts you can rely on:** TUMR saves the state once the disk is at rest, keeps a spare and notices within seconds when a state does not answer; then it starts from the spare.
- **It heals by itself:** a screen that stops responding wakes up again, and an emulator that hangs during an install starts fresh and runs your app again.
- **Your own device sizes:** `tumr device size add <name> <width>x<height> --density <dpi>`, or **Your own size…** in the preview's size menu. Fast sizes switch in seconds; exact ones get an emulator with exactly that screen. Every size list shows the size next to the name.
- **`tumr clean` frees quick-start states you do not use:** those of emulators not started for 14 days; apps and their data stay. The setup window lists each one with its size and has a **Clean up** button.
- **Smaller downloads:** an emulator image that is already installed is used when your app runs on it, and quick-start states are packed.
- The emulator has cameras (a test picture), front and back.

### Kotlin, Java and Flutter

- **Running the same project again is much faster:** Gradle stays warm between runs. The Kotlin sample after a one-line change: 8.7 s on the emulator, 4.5 s on a phone.
- **Choose the app module:** `tumr run --module <name>`; TUMR remembers it for the folder.
- **Older projects build:** TUMR picks a JDK that the project's Gradle version runs on.
- A crash names its source file with its path in the project, and logs, crashes and memory cover every process of the app.
- Flutter: changes in the app's Kotlin and Java code always reach the device, also when you switch between phone and emulator, and a run whose start message is lost finds the app all the same.

### React Native and Expo

- **A syntax error in a saved file is reported at once, with file and line,** to you and to your agent.
- **A runtime error names the line that threw it,** with the functions that led there. Two errors with the same message in two files are two problems.
- **A runtime error stays listed until its own file changes.** After you save another file it is marked "may still happen", in the Problems panel, in `tumr problems` and for your agent.
- **Fast Refresh keeps your app's state:** when an installed React Native version (0.81 to 0.89.0) would reset the screen at each saved change, TUMR says so once and names the fix.
- **Projects in deep folders build:** TUMR uses a short link, so Windows' 260-character path limit does not stop the build. Nothing is copied or moved.
- A saved `babel.config.js` or `metro.config.js` applies to the whole app: Metro starts again with an empty cache.
- An Expo app is in view from its first start: Expo's developer menu stays closed until you open it.

### Web apps and web pages

- **`tumr serve <folder>`** starts another project's dev server next to the running app, for an app that hosts other projects.
- Your agent sees a page's buttons, fields and texts with their positions, on phones too.
- Errors of a web page inside your app (WebView) are problems, at the source line.

### Phones

- **Phones of more makers:** your agent can see, tap and photograph your app on vivo and AI+ phones.
- **The device log is complete:** `tumr device logs` finds every line of your app, also on very busy phones and minutes later, in one file per session.
- **Installed apps and their data stay:** when another tool installed the same app with its own debug key, TUMR names both keys and leaves the app as it is.
- **Only your app:** on a phone, TUMR reads the screen and sends input while the run's own app is in front. `--any-app` is your own switch; agents cannot use it.
- The preview's size menu says "USB phone" while your phone is on screen.

### Runs and problems

- **Every run starts with a clean list:** a crash from just before the run belongs to the run before.
- **A run that cannot stand ends with the reason:** an app that crashes right at its start is listed with file and line. An app you close yourself, or that Android closes because you changed a permission, is shown as stopped.
- **Stopping during a build is just that:** the problem list stays clean and your agent has nothing to fix.
- The failure itself comes first when a build also printed warnings, and a project in a subfolder is named with the command that runs it.
- Problems and the newest log lines are still there after TUMR's background program starts again.
- Installs and builds work behind a company proxy, with Windows' own proxy setting.
- Tools that TUMR starts get a working OpenSSL configuration, also when other software left a broken `OPENSSL_CONF`.

### Connecting agents

- **Claude Code is connected privately by default:** `tumr agent setup claude-code` uses Claude Code's local scope, so the project's `.mcp.json` stays free of this PC's paths. `--scope project` and `--scope user` remain, existing connections stay as they are, and an update repairs outdated `tumr.exe` paths in all three scopes.
- **Cursor is Grok Build now, and TUMR says so:** existing connections go on working, and `tumr agent setup grok-build` connects the desktop app and `grok` in the terminal.
- **`runtime_status` works in every agent:** agents that check answers strictly, such as Grok Build, get it at any time, also right after a reload.
- **One-click install on the website:** the agents guide has a button for VS Code and one for Grok Build (Cursor); your editor shows the `tumr` server and asks before adding it.

### VS Code extension 0.1.11

- The Mobile Preview's size menu shows each size, offers **Your own size…**, and says "USB phone" while a phone is on screen.
- Notes such as "The phone's screen is off" go away with the next picture.

## 0.1.39

### Web apps in the mobile preview (new)

- `tumr run` (and the agents' `run_project`) runs web apps: Vite, Next.js, Create React App and other Node dev servers, or a plain HTML folder. The page opens in Chrome on the emulator or on a USB phone, in TUMR's phone preview, never in a desktop browser. Guide: `docs/user/web-apps.md`; sample: `sample-app/sample-web`.
- JavaScript errors, `console.error` and failed requests of the page are problems with file and line (source maps from the dev server). Saved files reload the page, or the framework's own hot reload applies them.
- On a phone, agents read the screen only while the run's own Chrome tab is in front; DevTools goes through TUMR's adb, with no port opened on the PC.

### Agents and Code Mode

- Every MCP tool declares an output schema and returns structured results; failures carry a stable error code (`declined`, `approval_timeout`, `unavailable`, `busy`, `invalid_input`, ...).

- **Agent fix loop under your control:** per agent, **Auto** (sent back by itself, at most 10 times in a row), **Ask me each time** (Allow / Deny in the TUMR window) or **Off**; and a **fix budget** in tokens (Claude Code, Codex) or send-backs (others), with a question at 90 %. In the Agents screen or `tumr agent loop <agent> --mode … --cap … --budget …`.
- Plugins: without TUMR installed, the agent sees a `tumr_not_installed` tool that says how to install it (instead of a silent "MCP server failed"). The agents' instructions say what to do when `run_project` reports `tools_missing`.
- **Antigravity:** `tumr agent setup antigravity --plugin` installs the plugin (no separate repository needed); `--remove --plugin` takes it out.
- **Codex with the plugin:** `tumr agent setup codex --hook-only` adds only the stop hook, so the plugin's server stays in use.
- `press_key` also offers the volume keys. `tumr approvals` names the agent.

### Phone or emulator: you choose (new)

- Setup asks **where you will run your app**: your phone, the emulator, or both, with the pros and cons of each. A phone-only setup leaves out the emulator and its system image: a Kotlin project needs about 0.5 GB instead of about 3 GB. Change it later in **Settings**, which offers to install what is missing. `tumr plan|install --target phone|emulator|both`.

### Smaller, truer downloads

- Download sizes are now the real archive sizes (they were the installed sizes, about 4–5 GB too high): about 3.0 GB for Kotlin/Java, 4.7 GB Flutter, 3.8 GB React Native, 2.9 GB Expo Go. The free-space check keeps the installed size plus room to unpack.
- An install now plans again after its first part, so on a fresh PC Flutter's own Android platform and NDK are installed in the same run (they were left for Gradle to fetch).
- Plans say what the first build downloads by itself (about 3.5 GB of libraries; for Expo without `node_modules`, Android packages too), measured on clean Windows machines.
- `tumr.exe` and `tumr-core.exe` are about 27 % smaller (size-optimised build; the live preview's path keeps full speed).
- A folder that is not a project gets no install plan (it proposed gigabytes of downloads).

### Desktop app

- Home starts with **Your next step**; a run refused for missing tools offers **Set up this project**.
- The project step checks a typed path by itself; Create shows what each framework still needs to download, and remembers the last parent folder; licences are accepted with one **Accept and install**.
- The Pocket panel starts hidden on smaller screens; approvals show the agent's name; **Connect** is off for agents not on this PC.
- Preview window: **Reload** rebuilds Kotlin/Java apps (it reported "done" without doing anything) and shows the real result; phone keys are off while no device is connected; Stop's tooltip names the phone or the emulator.

### Runs and messages

- On a USB phone, the emulator's "stopped drawing" recovery no longer runs: it ended the build and hid its errors.
- React Native / Expo: build errors point at the right file (Expo's generated `android/` files get their full path and are not "your code"); a failed full reload no longer leaves Metro stuck as "already running".
- Hot reload says whether Metro bundled the change; reloads are named one way (`hot`, `restart`, `full`); `tumr run` says the Runtime Core keeps watching after it ends; `tumr logs` hides the app's lines below warning unless you ask (`--source logcat`).
- `tumr doctor` reports USB phones as supported (and lists the ones it sees) on x64 PCs.
- Hints name a command you can run: while `tumr` is not on `PATH`, they give its full path. `tumr create` points to `tumr install` (run does not offer installs).
- The installer refuses Windows 10 (build below 22000) with a clear message before copying anything.

### VS Code extension 0.1.10

- **Run on Phone…** (needs TUMR 0.1.39 or later).
- **Run on Emulator** offers **Set up the Android tools** when the project still needs them, and an older TUMR is asked to update.
- Starts for React Native and web app folders too.

### Docs and website

- New **Which path is for you** page; requirements list every component with real sizes per framework.
- Website: downloads follow the newest release automatically when one is published; clearer file cards, SmartScreen steps, no tick-box gate.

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

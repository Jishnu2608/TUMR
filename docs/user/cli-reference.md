# `tumr` command reference

Generated from `tumr --help` by `scripts/cli-reference.ps1` - do not edit by hand.

```text
Toolchain Universal Mobile Runtime — run and preview mobile apps next to your coding agent

Usage: tumr <COMMAND>

Commands:
  create      TUMR Create: a new, minimal Expo, React Native, Flutter, Kotlin or Java project. Asks for what the flags leave out (in a terminal). Exit codes: 0 created, 1 failed (rolled back), 2 invalid input, 3 cancelled, 4 a creation tool is missing
  status      Show whether the Runtime Core is running
  start       Start the Runtime Core in the background (no-op if already running)
  stop        Stop the Runtime Core
  doctor      Check this machine (starts the Runtime Core if needed)
  plan        Show what a project needs and what would be installed (installs nothing, changes nothing)
  install     Install what `tumr plan` lists into the managed folder (asks before anything is installed)
  components  List installed components, check that they work, and show disk usage
  remove      Remove one component the product installed (id from `tumr components`)
  repair      Remove broken components; with a project folder, install them again
  project     Show what kind of project a folder is, with the evidence, and whether it is trusted
  trust       Trust a project folder so its build scripts may run (or `--revoke` the trust)
  device      Devices seen by the product's adb server
  build       Build a project without a device: the debug APK (Kotlin, Java), or with --release the APK and AAB for a store (every framework), signed as the project says. Prints the files. Nothing is installed or started. Exit codes: 0 built, 1 failed
  test        Run a project's unit tests on this PC, without a device: Gradle (Kotlin, Java), `flutter test`, or the `test` script of package.json (React Native, Expo, web). Lists each failed test with file and line. Exit codes: 0 passed, 1 failed
  key         The debug key that signs a project's builds: fingerprints, and the choice of another
  serve       Start another project's dev server (web, React Native, Expo) next to the running app and link it to the same device, without building, installing or opening anything. For developing an app that hosts other projects, such as TUMR Mate
  run         Build, install and launch a project on the session's device (Kotlin/Java via Gradle, Flutter, React Native / Expo, web apps in the device's Chrome) and open the preview. The folder must be trusted and its toolchain installed
  preview     The live preview window (docked beside your terminal), its status and the latency self-test
  problems    Problems of the current run, classified (build, runtime, crash, environment, device, network) and deduplicated; `tumr problems show <fingerprint>` for one with its stack
  logs        Log lines of the current run: tool output, progress and the app's device log
  mcp         MCP server for an AI coding agent on stdin/stdout (the agent starts it; see `tumr agent setup`)
  agent       Connect AI coding agents: setup, clients, grants, audit log
  approvals   Requests from agents waiting for your answer (running a new project folder, switching the device)
  reload      Apply code changes to the running app: hot (default), restart or full
  adapter     Framework adapters
  session     The current runtime session (device and app)
  app         Install, launch, stop or uninstall an app on the current device
  screenshot  Save a screenshot of the current device (PNG)
  ui          Show the UI tree of the current screen (text, ids, bounds, clickable elements)
  input       Send input to the current device
  update      Check for a newer version and install it (installed copies; portable copies get a link)
  clean       Delete the download cache, old logs and the quick-start states of emulators not started for 14 days (their apps and data stay)
  path        The install folder on your user PATH, so `tumr` works in any new terminal (off by default): `status`, `add`, `remove`. `restore` (the installer) adds it back only if you chose it
  admin       Run one administrator action through a Windows UAC prompt: `enable-whpx`, `enable-long-paths` or `allow-phones` (Windows Firewall, for TUMR Mate without a cable)
  help        Print this message or the help of the given subcommand(s)

Options:
  -h, --help     Print help
  -V, --version  Print version
```

## tumr create

```text
TUMR Create: a new, minimal Expo, React Native, Flutter, Kotlin or Java project. Asks for what the flags leave out (in a terminal). Exit codes: 0 created, 1 failed (rolled back), 2 invalid input, 3 cancelled, 4 a creation tool is missing

Usage: tumr create [OPTIONS]

Options:
      --framework <FRAMEWORK>    expo, react-native, flutter, kotlin or java
      --name <NAME>              The project's name (also the new folder's name with --parent)
      --package-id <PACKAGE_ID>  Android application id; default com.example.<name>
      --path <PATH>              An existing, empty folder that becomes the project
      --parent <PARENT>          A folder in which TUMR creates a new folder named after the project (default: the current folder)
      --agent <AGENT>            claude-code, codex, grok-build, antigravity, copilot or none
      --no-trust                 Do not trust the new folder (its build scripts then need `tumr trust` first)
      --install                  Install a missing creation tool without asking first (licences are still shown)
      --open                     Open the agent in the project afterwards
      --no-open                  Do not open the agent
      --yes                      Never ask: values with a default take it (package id, a new folder in the current folder, trust, no agent), confirmations are given. --framework and --name are needed
      --json                     Machine-readable result; never asks
  -h, --help                     Print help
```

## tumr status

```text
Show whether the Runtime Core is running

Usage: tumr status [OPTIONS]

Options:
      --json  Print machine-readable JSON
  -h, --help  Print help
```

## tumr start

```text
Start the Runtime Core in the background (no-op if already running)

Usage: tumr start

Options:
  -h, --help  Print help
```

## tumr stop

```text
Stop the Runtime Core

Usage: tumr stop

Options:
  -h, --help  Print help
```

## tumr doctor

```text
Check this machine (starts the Runtime Core if needed)

Usage: tumr doctor [OPTIONS]

Options:
      --json  Print machine-readable JSON
  -h, --help  Print help
```

## tumr plan

```text
Show what a project needs and what would be installed (installs nothing, changes nothing)

Usage: tumr plan [OPTIONS] [PATH]

Arguments:
  [PATH]  Project folder (default: current folder)

Options:
      --rescan           Scan the environment again instead of using the last scan
      --target <TARGET>  Where you run your apps: `emulator`, `phone` (USB phone only: no emulator or system image) or `both`. Default: the choice saved by setup, else `emulator` [possible values: emulator, phone, both]
      --json             Print machine-readable JSON
  -h, --help             Print help
```

## tumr install

```text
Install what `tumr plan` lists into the managed folder (asks before anything is installed)

Usage: tumr install [OPTIONS] [PATH]

Arguments:
  [PATH]  Project folder (default: current folder)

Options:
      --yes              Skip the final confirmation (licences are still shown and must be accepted)
      --target <TARGET>  Where you run your apps: `emulator`, `phone` (no emulator or system image) or `both`. Saved as this PC's choice. Default: the saved choice, else `emulator` [possible values: emulator, phone, both]
  -h, --help             Print help
```

## tumr components

```text
List installed components, check that they work, and show disk usage

Usage: tumr components [OPTIONS]

Options:
      --json  Print machine-readable JSON
  -h, --help  Print help
```

## tumr remove

```text
Remove one component the product installed (id from `tumr components`)

Usage: tumr remove [OPTIONS] <ID>

Arguments:
  <ID>  

Options:
      --force  Remove even if other components need it
      --yes    Do not ask for confirmation
  -h, --help   Print help
```

## tumr repair

```text
Remove broken components; with a project folder, install them again

Usage: tumr repair [OPTIONS] [PATH]

Arguments:
  [PATH]  

Options:
      --yes   Skip the final install confirmation
  -h, --help  Print help
```

## tumr project

```text
Show what kind of project a folder is, with the evidence, and whether it is trusted

Usage: tumr project [OPTIONS] [PATH]

Arguments:
  [PATH]  

Options:
      --json  Print machine-readable JSON
  -h, --help  Print help
```

## tumr trust

```text
Trust a project folder so its build scripts may run (or `--revoke` the trust)

Usage: tumr trust [OPTIONS] [PATH]

Arguments:
  [PATH]  

Options:
      --revoke  
      --yes     Do not ask for confirmation
  -h, --help    Print help
```

## tumr device

```text
Devices seen by the product's adb server

Usage: tumr device <COMMAND>

Commands:
  list          List devices and emulators (starts the product's private adb server if needed)
  authorize     Wait until a phone's "Allow USB debugging?" prompt is accepted, with what to do
  select        Make one device the active one (app, screenshot and input commands go to it)
  logs          The device log (logcat) of the session's device, sanitised; filters, follow, clear the view, sanitised export, delete retained logs (asks first)
  watch         Show device changes as they happen (plug, unplug, authorisation, offline) until Ctrl+C
  doctor        Find out why a phone does not work over USB (read-only)
  capabilities  Show the hardware a device reports (camera, sensors, Bluetooth, NFC…) and whether it is on
  info          Show details of one device (model, Android version, screen, battery, storage)
  profiles      Show the device size classes (compact, standard, large, fold, flip, tablet) and your own
  size          Your own device sizes, shown on the standard emulator (switching takes seconds). Use one with `tumr run --profile custom-<name>`
  create        Create the emulator (AVD) for a size class from the product's own hardware definition
  boot          Boot the emulator for a size class headless (creates it if needed). Warm boots from the product's snapshot when the GPU mode still matches; checks that the screen renders
  stop          Stop an emulator the product started. It sleeps for some minutes first, so that it is back within seconds when you start it again
  use           Start a session on a size class: boot it (switching from another device), optionally install and launch an app. A phone's ID (`d-…` from `tumr device list`) starts the session on that phone instead
  rotate        Rotate the emulator 90° (left or right)
  posture       Fold or unfold a foldable emulator while it runs: a posture (closed, half-opened, opened) or `--angle` in degrees (0 closed, 90 half open, 180 open flat). Closed, the app moves to the cover screen. Without either it shows the hinge as it is
  fingerprint   Touch the emulator's fingerprint sensor: unlocks the lock screen and answers an app's biometric prompt once a finger is enrolled (Settings, with a screen lock set). `down` / `up` hold the finger, e.g. while Settings enrols it
  auth          Lock screen and fingerprint state: locked, sensor waiting for a finger, fingers enrolled
  help          Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

### tumr device list

```text
List devices and emulators (starts the product's private adb server if needed)

Usage: tumr device list [OPTIONS]

Options:
      --json  Print machine-readable JSON
  -h, --help  Print help
```

### tumr device authorize

```text
Wait until a phone's "Allow USB debugging?" prompt is accepted, with what to do

Usage: tumr device authorize [OPTIONS] <ID>

Arguments:
  <ID>  Device ID from `tumr device list` (`d-…`)

Options:
      --timeout <TIMEOUT>  Seconds to wait (at most 300; 0 only reports the state) [default: 60]
      --json               Print machine-readable JSON
  -h, --help               Print help
```

### tumr device select

```text
Make one device the active one (app, screenshot and input commands go to it)

Usage: tumr device select [OPTIONS] [ID]

Arguments:
  [ID]  Device ID from `tumr device list` (`d-…`, or an emulator name)

Options:
      --clear  Clear the selection
  -h, --help   Print help
```

### tumr device logs

```text
The device log (logcat) of the session's device, sanitised; filters, follow, clear the view, sanitised export, delete retained logs (asks first)

Usage: tumr device logs [OPTIONS] [ID]

Arguments:
  [ID]  Device ID (`d-…`); default: the session's device

Options:
  -f, --follow             Keep printing new lines until Ctrl+C
      --package <PACKAGE>  Only lines of this app
      --pid <PID>          
      --level <LEVEL>      Lowest level: V D I W E F
      --tag <TAG>          
      --grep <GREP>        Text (or tag) to search for
      --minutes <MINUTES>  Only the last N minutes
      --clear              Empty TUMR's view of the log (the phone's log and retained files stay)
      --export             Write a sanitised copy of the retained logs (current and previous run)
      --delete             Delete the retained logs of this device (`--all`: every device); asks first
      --all                
      --yes                Do not ask (for scripts)
      --json               
  -h, --help               Print help
```

### tumr device watch

```text
Show device changes as they happen (plug, unplug, authorisation, offline) until Ctrl+C

Usage: tumr device watch [OPTIONS]

Options:
      --seconds <SECONDS>  Stop after this many seconds (default: run until Ctrl+C)
  -h, --help               Print help
```

### tumr device doctor

```text
Find out why a phone does not work over USB (read-only)

Usage: tumr device doctor [OPTIONS]

Options:
      --json  Print machine-readable JSON
  -h, --help  Print help
```

### tumr device capabilities

```text
Show the hardware a device reports (camera, sensors, Bluetooth, NFC…) and whether it is on

Usage: tumr device capabilities [OPTIONS] <ID>

Arguments:
  <ID>  Device ID from `tumr device list` (`d-…`)

Options:
      --json  Print machine-readable JSON
  -h, --help  Print help
```

### tumr device info

```text
Show details of one device (model, Android version, screen, battery, storage)

Usage: tumr device info [OPTIONS] <ID>

Arguments:
  <ID>  Device ID from `tumr device list` (`d-…`)

Options:
      --json  Print machine-readable JSON
  -h, --help  Print help
```

### tumr device profiles

```text
Show the device size classes (compact, standard, large, fold, flip, tablet) and your own

Usage: tumr device profiles [OPTIONS]

Options:
      --json  Print machine-readable JSON
  -h, --help  Print help
```

### tumr device size

```text
Your own device sizes, shown on the standard emulator (switching takes seconds). Use one with `tumr run --profile custom-<name>`

Usage: tumr device size <COMMAND>

Commands:
  add     Add (or replace) a size: `tumr device size add nba-test 1080x2340 --density 400`
  remove  Delete one of your sizes
  help    Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

### tumr device create

```text
Create the emulator (AVD) for a size class from the product's own hardware definition

Usage: tumr device create [OPTIONS] <PROFILE>

Arguments:
  <PROFILE>  

Options:
      --api <API>  API level of the system image (default: newest installed)
  -h, --help       Print help
```

### tumr device boot

```text
Boot the emulator for a size class headless (creates it if needed). Warm boots from the product's snapshot when the GPU mode still matches; checks that the screen renders

Usage: tumr device boot [OPTIONS] <PROFILE>

Arguments:
  <PROFILE>  

Options:
      --api <API>  
      --cold       Ignore the warm snapshot and boot cold
      --window     Show the emulator's own window (debugging)
      --gpu <GPU>  GPU mode: `host` (default), or `swiftshader` (software graphics)
      --json       Print machine-readable JSON
  -h, --help       Print help
```

### tumr device stop

```text
Stop an emulator the product started. It sleeps for some minutes first, so that it is back within seconds when you start it again

Usage: tumr device stop [OPTIONS] <PROFILE>

Arguments:
  <PROFILE>  

Options:
      --api <API>  
      --now        End it at once: frees its memory (about 5 GB)
  -h, --help       Print help
```

### tumr device use

```text
Start a session on a size class: boot it (switching from another device), optionally install and launch an app. A phone's ID (`d-…` from `tumr device list`) starts the session on that phone instead

Usage: tumr device use [OPTIONS] <PROFILE>

Arguments:
  <PROFILE>  Size class, or a phone's ID (`d-…`)

Options:
      --api <API>          
      --cold               
      --apk <APK>          APK to install and launch after boot
      --package <PACKAGE>  Package to launch (already installed, or the APK's package)
      --json               
  -h, --help               Print help
```

### tumr device rotate

```text
Rotate the emulator 90° (left or right)

Usage: tumr device rotate [DIRECTION]

Arguments:
  [DIRECTION]  [default: left]

Options:
  -h, --help  Print help
```

### tumr device posture

```text
Fold or unfold a foldable emulator while it runs: a posture (closed, half-opened, opened) or `--angle` in degrees (0 closed, 90 half open, 180 open flat). Closed, the app moves to the cover screen. Without either it shows the hinge as it is

Usage: tumr device posture [OPTIONS] [POSTURE]

Arguments:
  [POSTURE]  

Options:
      --angle <ANGLE>    Hinge angle in degrees, 0–180
      --target <TARGET>  
  -h, --help             Print help
```

### tumr device fingerprint

```text
Touch the emulator's fingerprint sensor: unlocks the lock screen and answers an app's biometric prompt once a finger is enrolled (Settings, with a screen lock set). `down` / `up` hold the finger, e.g. while Settings enrols it

Usage: tumr device fingerprint [OPTIONS] [TOUCH]

Arguments:
  [TOUCH]  tap (default), down or up [default: tap]

Options:
      --finger <FINGER>  Enrolled finger, 1-10 [default: 1]
      --target <TARGET>  
  -h, --help             Print help
```

### tumr device auth

```text
Lock screen and fingerprint state: locked, sensor waiting for a finger, fingers enrolled

Usage: tumr device auth [OPTIONS]

Options:
      --target <TARGET>  
  -h, --help             Print help
```

## tumr build

```text
Build a project without a device: the debug APK (Kotlin, Java), or with --release the APK and AAB for a store (every framework), signed as the project says. Prints the files. Nothing is installed or started. Exit codes: 0 built, 1 failed

Usage: tumr build [OPTIONS] [PATH]

Arguments:
  [PATH]  Project folder [default: .]

Options:
      --module <MODULE>  App module, when the project has more than one
      --release          The release APK and AAB
      --debug-key        Sign the release with the debug key, to try it on a device (stores refuse it)
      --json             
  -h, --help             Print help
```

## tumr test

```text
Run a project's unit tests on this PC, without a device: Gradle (Kotlin, Java), `flutter test`, or the `test` script of package.json (React Native, Expo, web). Lists each failed test with file and line. Exit codes: 0 passed, 1 failed

Usage: tumr test [OPTIONS] [PATH]

Arguments:
  [PATH]  Project folder [default: .]

Options:
      --module <MODULE>  Gradle projects: only this module's tests (e.g. `core:data`)
      --json             
  -h, --help             Print help
```

## tumr key

```text
The debug key that signs a project's builds: fingerprints, and the choice of another

Usage: tumr key <COMMAND>

Commands:
  show  Show TUMR's and Android Studio's debug keys with their fingerprints (for Google sign-in, Firebase and Maps), and which one signs the project's builds
  use   Sign the project's builds with another debug key. The key is read where it is
  help  Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

### tumr key show

```text
Show TUMR's and Android Studio's debug keys with their fingerprints (for Google sign-in, Firebase and Maps), and which one signs the project's builds

Usage: tumr key show [OPTIONS] [PATH]

Arguments:
  [PATH]  Project folder [default: .]

Options:
      --json  
  -h, --help  Print help
```

### tumr key use

```text
Sign the project's builds with another debug key. The key is read where it is

Usage: tumr key use <KEY> [PATH]

Arguments:
  <KEY>   `studio` (Android Studio's on this PC), `tumr` (the default: the project's own key, else TUMR's) or the path of a debug keystore
  [PATH]  Project folder [default: .]

Options:
  -h, --help  Print help
```

## tumr serve

```text
Start another project's dev server (web, React Native, Expo) next to the running app and link it to the same device, without building, installing or opening anything. For developing an app that hosts other projects, such as TUMR Mate

Usage: tumr serve [OPTIONS] [PATH]

Arguments:
  [PATH]  Project folder (default: the current one; with --stop: all dev servers)

Options:
      --stop  Stop the folder's dev server, or all of them
  -h, --help  Print help
```

## tumr run

```text
Build, install and launch a project on the session's device (Kotlin/Java via Gradle, Flutter, React Native / Expo, web apps in the device's Chrome) and open the preview. The folder must be trusted and its toolchain installed

Usage: tumr run [OPTIONS] [PATH]

Arguments:
  [PATH]  Project folder (default: current folder)

Options:
      --profile <PROFILE>  Device size class (default: standard)
      --device <DEVICE>    Run on a phone instead of an emulator: its ID from `tumr device list` (`d-…`)
      --cold               Boot the device cold
      --gpu <GPU>          Emulator GPU mode: `host` (graphics card), or `swiftshader` (software graphics) when the app shows a black screen. Kept for later runs; a running emulator in another mode restarts
      --module <MODULE>    The app module to build when the project has several (for example `wear`); kept for the folder's later runs. Default: `app`, else the first app module
      --stop               Stop the running app and its tools instead
      --no-watch           Do not reload on saved files
      --no-preview         Do not open the preview window
      --timings            Show how long each stage took: checks, device, build, install, start
      --json               
  -h, --help               Print help
```

## tumr preview

```text
The live preview window (docked beside your terminal), its status and the latency self-test

Usage: tumr preview [OPTIONS] [COMMAND]

Commands:
  status    Frames, windows and the time the runtime adds
  selftest  Touch-to-screen latency and frame rate on the device; taps the home screen
  help      Print this message or the help of the given subcommand(s)

Options:
      --dock <DOCK>  Where the window sits: right (default), left or float [default: right]
  -h, --help         Print help
```

### tumr preview status

```text
Frames, windows and the time the runtime adds

Usage: tumr preview status [OPTIONS]

Options:
      --json  
  -h, --help  Print help
```

### tumr preview selftest

```text
Touch-to-screen latency and frame rate on the device; taps the home screen

Usage: tumr preview selftest [OPTIONS]

Options:
      --taps <TAPS>  [default: 20]
      --json         
  -h, --help         Print help
```

## tumr problems

```text
Problems of the current run, classified (build, runtime, crash, environment, device, network) and deduplicated; `tumr problems show <fingerprint>` for one with its stack

Usage: tumr problems [OPTIONS] [COMMAND]

Commands:
  show  One problem with its stack
  help  Print this message or the help of the given subcommand(s)

Options:
      --category <CATEGORY>  Only this category
      --json                 
  -h, --help                 Print help
```

### tumr problems show

```text
One problem with its stack

Usage: tumr problems show [OPTIONS] <FINGERPRINT>

Arguments:
  <FINGERPRINT>  

Options:
      --json  
  -h, --help  Print help
```

## tumr logs

```text
Log lines of the current run: tool output, progress and the app's device log

Usage: tumr logs [OPTIONS]

Options:
      --source <SOURCE>  `tool`, `tumr` or `logcat`
      --level <LEVEL>    Lowest level: V, D, I, W, E or F
      --grep <GREP>      Only lines containing this text (or tag)
  -n, --lines <LINES>    How many recent lines [default: 100]
  -f, --follow           Keep printing new lines
      --json             One JSON object per line
  -h, --help             Print help
```

## tumr mcp

```text
MCP server for an AI coding agent on stdin/stdout (the agent starts it; see `tumr agent setup`)

Usage: tumr mcp [OPTIONS]

Options:
      --client <CLIENT>  The agent client whose token and permissions to use [default: claude-code]
      --list-tools       Print the tool catalogue as JSON and exit (no Core needed; used for the docs)
  -h, --help             Print help
```

## tumr agent

```text
Connect AI coding agents: setup, clients, grants, audit log

Usage: tumr agent <COMMAND>

Commands:
  setup         Connect a coding agent (claude-code, codex, cursor, claude-desktop, vscode, antigravity): creates its client, writes its MCP server entry and agent instructions (shows the changes and asks first). `--remove` disconnects it again
  hook          The agent's stop hook (written by `setup` for claude-code, codex, cursor and antigravity): reads the hook input on stdin, waits for the rebuild the agent's saves started, and keeps the agent working while the app has a build error, a new runtime error or a crash. Never blocks when nothing of this folder runs
  link          One-click install link for Grok Build or VS Code, made for this PC's tumr (creates the agent client if needed)
  repoint       Point every all-projects agent entry that runs another tumr at this one, and Claude Code's entries for single projects whose tumr is gone (the installer runs it after an install). Changes nothing else and starts nothing
  connect       Connect an agent to a new project: the `tumr` server in the agent's own settings once (if missing), plus this project's instructions. Without --yes only lists the changes (JSON)
  open          Start a coding agent in a project folder and report what TUMR could see: app launched, workspace opened, MCP config written, MCP connected, session ready
  doctor        Check each connected agent end to end: config entry, program path, token, a real MCP handshake and its last call. `--fix` repoints entries at this tumr
  add           Create an agent client with its own token (default scopes: observe, interact, control)
  clients       Coding agents on this PC (Claude Code, Codex, Grok Build, Claude Desktop, VS Code, Antigravity): installed, connected, and how to connect each one. Does not need the Core
  list          Agent clients, their scopes and grants
  remove        Remove an agent client (its token stops working)
  grant         Let an agent run a project folder (or `device:switch`) without asking each time
  ungrant       Take a grant back
  loop          How the stop hook may send an agent back to fix the app. Without options it shows the settings. `--mode auto` sends it back by itself until the app is clean (at most `--cap` times per prompt), `ask` asks you in the TUMR window first, `off` never sends it back
  audit         What agents called (newest last)
  instructions  Print the agent instructions (`skill` = Claude Code SKILL.md, `agents` = AGENTS.md section, `short` = MCP instructions)
  help          Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

### tumr agent setup

```text
Connect a coding agent (claude-code, codex, cursor, claude-desktop, vscode, antigravity): creates its client, writes its MCP server entry and agent instructions (shows the changes and asks first). `--remove` disconnects it again

Usage: tumr agent setup [OPTIONS] <AGENT>

Arguments:
  <AGENT>  claude-code, codex, grok-build, claude-desktop, vscode or antigravity

Options:
      --project <PROJECT>  Project folder (project-scope config and instruction files); default: current folder
      --scope <SCOPE>      `local` (this project, private to you; Claude Code), `project` (a file in this folder) or `user` (all projects). Default for Claude Code: the scope this project is connected in already, else local. Project for Grok Build and VS Code, user for the others
      --remove             Take the runtime out of the agent's files and revoke its token
      --print              Only print the server entry to add by hand; write nothing
      --yes                Do not ask
      --dry-run            Only show what would change
      --hook-only          Only the stop hook (Codex with the TUMR plugin: the plugin provides the MCP server, and a setup entry of the same name would hide it)
      --plugin             Antigravity: install the TUMR plugin into %USERPROFILE%\.gemini\config\plugins\tumr (with --remove: delete it again). Works without the plugin repository
      --json               Machine-readable plan / result; never asks (applies only with --yes)
  -h, --help               Print help
```

### tumr agent hook

```text
The agent's stop hook (written by `setup` for claude-code, codex, cursor and antigravity): reads the hook input on stdin, waits for the rebuild the agent's saves started, and keeps the agent working while the app has a build error, a new runtime error or a crash. Never blocks when nothing of this folder runs

Usage: tumr agent hook [OPTIONS] <AGENT>

Arguments:
  <AGENT>  claude-code, codex, grok-build or antigravity

Options:
      --after-edit  AUD-P1-32: run after a file edit inside the agent's turn (Claude Code `PostToolUse`): report problems the app already shows, without waiting for a build
  -h, --help        Print help
```

### tumr agent link

```text
One-click install link for Grok Build or VS Code, made for this PC's tumr (creates the agent client if needed)

Usage: tumr agent link [OPTIONS] <AGENT>

Arguments:
  <AGENT>  grok-build or vscode

Options:
      --json  
  -h, --help  Print help
```

### tumr agent repoint

```text
Point every all-projects agent entry that runs another tumr at this one, and Claude Code's entries for single projects whose tumr is gone (the installer runs it after an install). Changes nothing else and starts nothing

Usage: tumr agent repoint

Options:
  -h, --help  Print help
```

### tumr agent connect

```text
Connect an agent to a new project: the `tumr` server in the agent's own settings once (if missing), plus this project's instructions. Without --yes only lists the changes (JSON)

Usage: tumr agent connect [OPTIONS] <AGENT>

Arguments:
  <AGENT>  claude-code, codex, grok-build, claude-desktop, vscode or antigravity

Options:
      --project <PROJECT>  Project folder; default: current folder
      --yes                Make the changes (backed up first)
      --json               Machine-readable output (always JSON today)
  -h, --help               Print help
```

### tumr agent open

```text
Start a coding agent in a project folder and report what TUMR could see: app launched, workspace opened, MCP config written, MCP connected, session ready

Usage: tumr agent open [OPTIONS] <AGENT> [FOLDER]

Arguments:
  <AGENT>   claude-code, codex, grok-build, antigravity or copilot
  [FOLDER]  Project folder; default: current folder

Options:
      --wait <WAIT>  Seconds to watch for the agent's MCP connection [default: 20]
      --json         Machine-readable result
  -h, --help         Print help
```

### tumr agent doctor

```text
Check each connected agent end to end: config entry, program path, token, a real MCP handshake and its last call. `--fix` repoints entries at this tumr

Usage: tumr agent doctor [OPTIONS] [AGENT]

Arguments:
  [AGENT]  Only this agent

Options:
      --project <PROJECT>  Project folder whose project-scope configs are checked; default: current folder
      --fix                Rewrite entries whose program path is missing or points at another tumr
      --json               
  -h, --help               Print help
```

### tumr agent add

```text
Create an agent client with its own token (default scopes: observe, interact, control)

Usage: tumr agent add [OPTIONS] <NAME>

Arguments:
  <NAME>  

Options:
      --scopes <SCOPES>  Comma-separated: observe, interact, control
  -h, --help             Print help
```

### tumr agent clients

```text
Coding agents on this PC (Claude Code, Codex, Grok Build, Claude Desktop, VS Code, Antigravity): installed, connected, and how to connect each one. Does not need the Core

Usage: tumr agent clients [OPTIONS]

Options:
      --project <PROJECT>  Project folder whose config files are checked; default: current folder
      --json               
  -h, --help               Print help
```

### tumr agent list

```text
Agent clients, their scopes and grants

Usage: tumr agent list [OPTIONS]

Options:
      --json  
  -h, --help  Print help
```

### tumr agent remove

```text
Remove an agent client (its token stops working)

Usage: tumr agent remove <NAME>

Arguments:
  <NAME>  

Options:
  -h, --help  Print help
```

### tumr agent grant

```text
Let an agent run a project folder (or `device:switch`) without asking each time

Usage: tumr agent grant <NAME> <WHAT>

Arguments:
  <NAME>  
  <WHAT>  

Options:
  -h, --help  Print help
```

### tumr agent ungrant

```text
Take a grant back

Usage: tumr agent ungrant <NAME> <WHAT>

Arguments:
  <NAME>  
  <WHAT>  

Options:
  -h, --help  Print help
```

### tumr agent loop

```text
How the stop hook may send an agent back to fix the app. Without options it shows the settings. `--mode auto` sends it back by itself until the app is clean (at most `--cap` times per prompt), `ask` asks you in the TUMR window first, `off` never sends it back

Usage: tumr agent loop [OPTIONS] <AGENT>

Arguments:
  <AGENT>  claude-code, codex, grok-build, antigravity or vscode

Options:
      --mode <MODE>  [possible values: auto, ask, off]
      --cap <CAP>    At most this many send-backs per prompt (1 to 100)
      --json         
  -h, --help         Print help
```

### tumr agent audit

```text
What agents called (newest last)

Usage: tumr agent audit [OPTIONS]

Options:
      --client <CLIENT>  Only this agent
  -n, --lines <LINES>    [default: 30]
      --json             
  -h, --help             Print help
```

### tumr agent instructions

```text
Print the agent instructions (`skill` = Claude Code SKILL.md, `agents` = AGENTS.md section, `short` = MCP instructions)

Usage: tumr agent instructions [OPTIONS]

Options:
      --format <FORMAT>  [default: skill]
  -h, --help             Print help
```

## tumr approvals

```text
Requests from agents waiting for your answer (running a new project folder, switching the device)

Usage: tumr approvals [COMMAND]

Commands:
  allow  Allow a request
  deny   Deny a request
  help   Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

### tumr approvals allow

```text
Allow a request

Usage: tumr approvals allow [OPTIONS] <ID>

Arguments:
  <ID>  

Options:
      --always  Remember it for this agent (records a grant)
  -h, --help    Print help
```

### tumr approvals deny

```text
Deny a request

Usage: tumr approvals deny <ID>

Arguments:
  <ID>  

Options:
  -h, --help  Print help
```

## tumr reload

```text
Apply code changes to the running app: hot (default), restart or full

Usage: tumr reload [OPTIONS] [KIND]

Arguments:
  [KIND]  

Options:
      --json  
  -h, --help  Print help
```

## tumr adapter

```text
Framework adapters

Usage: tumr adapter <COMMAND>

Commands:
  check  Run the adapter contract test kit live: start, every reload kind, stop
  help   Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

### tumr adapter check

```text
Run the adapter contract test kit live: start, every reload kind, stop

Usage: tumr adapter check [OPTIONS] [PATH]

Arguments:
  [PATH]  

Options:
      --profile <PROFILE>  
      --json               
  -h, --help               Print help
```

## tumr session

```text
The current runtime session (device and app)

Usage: tumr session [COMMAND]

Commands:
  status  State, recent events, supervised processes and ports (default)
  stop    Stop the session and its emulator
  follow  Print each session change as it happens (state, device, app) until Ctrl+C. Uses `session.wait`, so nothing polls
  help    Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

### tumr session status

```text
State, recent events, supervised processes and ports (default)

Usage: tumr session status [OPTIONS]

Options:
      --json  
  -h, --help  Print help
```

### tumr session stop

```text
Stop the session and its emulator

Usage: tumr session stop

Options:
  -h, --help  Print help
```

### tumr session follow

```text
Print each session change as it happens (state, device, app) until Ctrl+C. Uses `session.wait`, so nothing polls

Usage: tumr session follow [OPTIONS]

Options:
      --json  
  -h, --help  Print help
```

## tumr app

```text
Install, launch, stop or uninstall an app on the current device

Usage: tumr app <COMMAND>

Commands:
  install      
  launch       
  stop         Stop the app gently (Android 14+: its alarms and jobs stay); `--force` force-stops
  restart      Force-stop and start the app again
  perf         A basic performance snapshot: memory, CPU, last start-up time (not a profiler). Without a package: the running project's app
  permissions  Diagnose the app's permissions (denied, permanently denied, not declared, restricted, hardware missing, granted but failing) and show which hardware it really used. Read only: never grants or revokes. Without a package: the running project's app
  info         Show the app's version, Android levels, whether it is debuggable and who installed it
  clear        Delete the app's data and cache on the device (asks first; cannot be undone)
  uninstall    Remove the app and its data from the device (asks first; cannot be undone)
  help         Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

### tumr app install

```text
Usage: tumr app install [OPTIONS] <APK>

Arguments:
  <APK>  

Options:
      --target <TARGET>  
  -h, --help             Print help
```

### tumr app launch

```text
Usage: tumr app launch [OPTIONS] <PACKAGE>

Arguments:
  <PACKAGE>  

Options:
      --activity <ACTIVITY>  Activity (`.Main` or `pkg/.Main`); default: the launcher activity
      --target <TARGET>      
  -h, --help                 Print help
```

### tumr app stop

```text
Stop the app gently (Android 14+: its alarms and jobs stay); `--force` force-stops

Usage: tumr app stop [OPTIONS] <PACKAGE>

Arguments:
  <PACKAGE>  

Options:
      --force            Force-stop (also cancels the app's alarms and jobs)
      --target <TARGET>  
  -h, --help             Print help
```

### tumr app restart

```text
Force-stop and start the app again

Usage: tumr app restart [OPTIONS] <PACKAGE>

Arguments:
  <PACKAGE>  

Options:
      --target <TARGET>  
  -h, --help             Print help
```

### tumr app perf

```text
A basic performance snapshot: memory, CPU, last start-up time (not a profiler). Without a package: the running project's app

Usage: tumr app perf [OPTIONS] [PACKAGE]

Arguments:
  [PACKAGE]  

Options:
      --target <TARGET>  
  -h, --help             Print help
```

### tumr app permissions

```text
Diagnose the app's permissions (denied, permanently denied, not declared, restricted, hardware missing, granted but failing) and show which hardware it really used. Read only: never grants or revokes. Without a package: the running project's app

Usage: tumr app permissions [OPTIONS] [PACKAGE]

Arguments:
  [PACKAGE]  

Options:
      --target <TARGET>  
  -h, --help             Print help
```

### tumr app info

```text
Show the app's version, Android levels, whether it is debuggable and who installed it

Usage: tumr app info [OPTIONS] <PACKAGE>

Arguments:
  <PACKAGE>  

Options:
      --target <TARGET>  
  -h, --help             Print help
```

### tumr app clear

```text
Delete the app's data and cache on the device (asks first; cannot be undone)

Usage: tumr app clear [OPTIONS] <PACKAGE>

Arguments:
  <PACKAGE>  

Options:
      --yes              Do not ask (for scripts)
      --target <TARGET>  
  -h, --help             Print help
```

### tumr app uninstall

```text
Remove the app and its data from the device (asks first; cannot be undone)

Usage: tumr app uninstall [OPTIONS] <PACKAGE>

Arguments:
  <PACKAGE>  

Options:
      --yes              Do not ask (for scripts)
      --target <TARGET>  
  -h, --help             Print help
```

## tumr screenshot

```text
Save a screenshot of the current device (PNG)

Usage: tumr screenshot [OPTIONS]

Options:
      --out <OUT>        Copy the PNG here as well
      --target <TARGET>  Device serial (default: the current session's device)
      --json             
      --any-app          On a phone, also when another app is in front (by default TUMR reads and touches only the app it runs, for privacy)
  -h, --help             Print help
```

## tumr ui

```text
Show the UI tree of the current screen (text, ids, bounds, clickable elements)

Usage: tumr ui [OPTIONS]

Options:
      --target <TARGET>  
      --json             
      --full             Whole texts (by default a text longer than 40 characters ends with "…")
      --any-app          On a phone, also when another app is in front (by default TUMR reads and touches only the app it runs, for privacy)
  -h, --help             Print help
```

## tumr input

```text
Send input to the current device

Usage: tumr input [OPTIONS] <COMMAND>

Commands:
  tap    Tap at device pixels
  swipe  Swipe from (x1, y1) to (x2, y2)
  text   Type text into the focused field
  key    Press a key: home, back, recents, enter, delete, tab, escape, menu, power, `volume_up`, `volume_down`, up, down, left, right
  help   Print this message or the help of the given subcommand(s)

Options:
      --target <TARGET>  
      --any-app          On a phone, also when another app is in front (by default TUMR touches only the app it runs, for privacy)
  -h, --help             Print help
```

### tumr input tap

```text
Tap at device pixels

Usage: tumr input tap [OPTIONS] <X> <Y>

Arguments:
  <X>  
  <Y>  

Options:
      --target <TARGET>  
      --any-app          On a phone, also when another app is in front (by default TUMR touches only the app it runs, for privacy)
  -h, --help             Print help
```

### tumr input swipe

```text
Swipe from (x1, y1) to (x2, y2)

Usage: tumr input swipe [OPTIONS] <X1> <Y1> <X2> <Y2>

Arguments:
  <X1>  
  <Y1>  
  <X2>  
  <Y2>  

Options:
      --ms <MS>          [default: 300]
      --target <TARGET>  
      --any-app          On a phone, also when another app is in front (by default TUMR touches only the app it runs, for privacy)
  -h, --help             Print help
```

### tumr input text

```text
Type text into the focused field

Usage: tumr input text [OPTIONS] <TEXT>

Arguments:
  <TEXT>  

Options:
      --target <TARGET>  
      --any-app          On a phone, also when another app is in front (by default TUMR touches only the app it runs, for privacy)
  -h, --help             Print help
```

### tumr input key

```text
Press a key: home, back, recents, enter, delete, tab, escape, menu, power, `volume_up`, `volume_down`, up, down, left, right

Usage: tumr input key [OPTIONS] <NAME>

Arguments:
  <NAME>  

Options:
      --target <TARGET>  
      --any-app          On a phone, also when another app is in front (by default TUMR touches only the app it runs, for privacy)
  -h, --help             Print help
```

## tumr update

```text
Check for a newer version and install it (installed copies; portable copies get a link)

Usage: tumr update [OPTIONS]

Options:
      --check     Only check, do not install
      --yes       Do not ask
      --relaunch  Open the desktop app again once the new version is installed (the app's Update now button uses this)
      --json      
  -h, --help      Print help
```

## tumr clean

```text
Delete the download cache, old logs and the quick-start states of emulators not started for 14 days (their apps and data stay)

Usage: tumr clean [OPTIONS]

Options:
      --leftovers  Only the states that the emulator wrote by itself and TUMR never loads
  -h, --help       Print help
```

## tumr path

```text
The install folder on your user PATH, so `tumr` works in any new terminal (off by default): `status`, `add`, `remove`. `restore` (the installer) adds it back only if you chose it

Usage: tumr path [OPTIONS] [ACTION]

Arguments:
  [ACTION]  [default: status]

Options:
      --keep-choice  With `remove`: keep the choice, so the next install adds it back (the uninstaller)
      --json         
  -h, --help         Print help
```

## tumr admin

```text
Run one administrator action through a Windows UAC prompt: `enable-whpx`, `enable-long-paths` or `allow-phones` (Windows Firewall, for TUMR Mate without a cable)

Usage: tumr admin [OPTIONS] <ACTION>

Arguments:
  <ACTION>  

Options:
      --yes   Do not ask for confirmation (Windows still shows its UAC prompt)
  -h, --help  Print help
```

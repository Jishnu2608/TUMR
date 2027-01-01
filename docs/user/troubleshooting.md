# Troubleshooting

Start with `tumr problems` (or ☰ in the preview window). Every problem has a **category** and an **origin**: *your code* means fix the project; *environment* means the toolchain, the device or the network.

## Build

### Compile error in your code

*Category: Build*

| Field | Details |
|---|---|
| Symptoms | `tumr problems` lists an error with a file and line from `kotlinc`, `javac`, AAPT, Dart or Babel. |
| Likely cause | The code or a resource file does not compile. |
| How to check | `tumr problems show <fingerprint>` for the full message. |
| Fix | Fix the file. Every framework rebuilds or reloads by itself after you save (Kotlin and Java: an incremental Gradle rebuild); `tumr reload full` forces one. An error under `build/`, `node_modules/` or the pub cache comes from generated or third-party code — check versions before editing those files. |


## Runtime and crash

### The app reports an error but keeps running

*Category: Runtime*

| Field | Details |
|---|---|
| Symptoms | A Flutter `EXCEPTION CAUGHT BY …`, an `Unhandled Exception` or a JavaScript error. |
| Likely cause | An exception in the app's code that the framework caught. |
| How to check | The problem's location points to the widget or the first frame in your code. |
| Fix | Fix the code at that location; the next reload clears the build problems it replaces. |


### The app closes

*Category: Crash*

| Field | Details |
|---|---|
| Symptoms | The app disappears from the screen; `tumr problems` shows a crash or an ANR. |
| Likely cause | An uncaught Java or Kotlin exception, a native crash, or the app not responding. |
| How to check | `tumr problems show <fingerprint>` shows the stack; `tumr logs --source logcat --level E` the app's last log lines. |
| Fix | Fix the frame in your own code named in the stack and save (the app rebuilds and starts again), or run `tumr reload full` / `tumr run`. |


## Environment

### SDK package missing

*Category: Environment*

| Field | Details |
|---|---|
| Symptoms | `SDK location not found`, `Failed to find target …` or `Failed to find Platform SDK …`. |
| Likely cause | An Android SDK package the project needs is not installed. |
| How to check | `tumr plan .` lists what is missing. |
| Fix | `tumr install .` |


### Licence not accepted

*Category: Environment*

| Field | Details |
|---|---|
| Symptoms | `licences have not been accepted`. |
| Likely cause | An SDK package's licence was not accepted yet. |
| How to check | `tumr plan .` lists the licences still open. |
| Fix | `tumr install .` shows each licence for you to accept. |


### Wrong JDK for the Gradle version

*Category: Environment*

| Field | Details |
|---|---|
| Symptoms | `requires Java 17` or `Unsupported class file major version`. |
| Likely cause | The JDK does not match the project's Gradle or Android Gradle Plugin. |
| How to check | `tumr plan .` shows the JDK the project needs. |
| Fix | `tumr install .` installs that JDK next to any others; nothing global changes. |


### Gradle runs out of memory

*Category: Environment*

| Field | Details |
|---|---|
| Symptoms | `Java heap space` or `Gradle build daemon disappeared unexpectedly`. |
| Likely cause | Gradle's memory limit is too low for the project. |
| How to check | Task Manager shows memory nearly full while Gradle builds. |
| Fix | Close other heavy apps, or add `org.gradle.jvmargs=-Xmx4g` to the project's `gradle.properties`. |


### The emulator has no acceleration

*Category: Environment*

| Field | Details |
|---|---|
| Symptoms | `hardware acceleration` or `WHPX` errors when the device boots. |
| Likely cause | CPU virtualization is off in the firmware, Windows Hypervisor Platform is off, or only the older Android Emulator hypervisor driver (AEHD) is installed while Hyper-V, WSL 2, Windows Sandbox or Memory integrity keep Windows' own hypervisor running (AEHD cannot run next to it). |
| How to check | `tumr doctor` names the cause under Readiness and Hardware. See the layers on the [requirements page](/docs/requirements/#how-virtualization-fits-together). |
| Fix | `tumr admin enable-whpx`, then restart Windows (Windows Hypervisor Platform works alongside Hyper-V and WSL 2). If Task Manager shows virtualization disabled, turn it on in the firmware settings. |


### The PC is slow while TUMR works

*Category: Environment*

| Field | Details |
|---|---|
| Symptoms | Other programs react late, or Task Manager shows several GB of memory for TUMR. |
| Likely cause | The emulator and a build work at the same time. Task Manager adds both up under TUMR's name; TUMR itself takes under 60 MB. |
| How to check | `tumr status` shows the memory and processor use of each part. |
| Fix | Use your own phone instead of the emulator (about 7 GB): `tumr mate start` or `tumr run --device <id>`. `tumr run --stop` ends Gradle and Kotlin at once; else they end ten minutes after the last build, sooner when memory is short. While you are at the keyboard, a build leaves a quarter of the processors to your other programs. |


### Port already in use

*Category: Environment*

| Field | Details |
|---|---|
| Symptoms | `address already in use` or port 8081 busy. |
| Likely cause | Another Metro or development server is running. |
| How to check | `tumr logs --source tool --grep EADDRINUSE`. |
| Fix | Stop the other server, then `tumr run` again. |


### Path too long

*Category: Environment*

| Field | Details |
|---|---|
| Symptoms | `filename … too long`, or `ninja: error: Stat(…): Filename longer than 260 characters` from `buildCMakeDebug`. |
| Likely cause | The Windows path limit of 260 characters. React Native native modules (for example `react-native-safe-area-context`) compile C++ files into very deep `android/app/.cxx` paths, and ninja ignores the long-paths setting. |
| How to check | Count the project path plus the deepest `node_modules`, `build` or `.cxx` folder. |
| Fix | Move the project to a shorter path (such as `C:\dev\app`), then delete `android/app/.cxx` and run again. `tumr admin enable-long-paths` helps Gradle and Node, not ninja. |


## Network

### A download or the dev server cannot be reached

*Category: Network*

| Field | Details |
|---|---|
| Symptoms | `Could not GET …`, `UnknownHostException`, `PKIX path building failed`, `ENOTFOUND` or `Could not connect to development server`. |
| Likely cause | No connection, a proxy, or a company proxy inspecting TLS. |
| How to check | Open the failing address in a browser on the same PC. |
| Fix | Fix the connection or proxy. For TLS-inspecting company proxies, their root certificate must be in the Windows certificate store; the runtime uses that store. |


## Device

### Device offline or app will not install

*Category: Device*

| Field | Details |
|---|---|
| Symptoms | `device offline`, `unauthorized`, `INSTALL_FAILED_INSUFFICIENT_STORAGE` or `INSTALL_FAILED_UPDATE_INCOMPATIBLE`. |
| Likely cause | The emulator stopped answering, is full, or holds an older copy signed with another key. |
| How to check | `tumr session` shows the device and its state. |
| Fix | `tumr device use <profile> --cold` reboots it cleanly; An app signed with Android Studio's key stays, with its data: `tumr key use studio <folder>` signs your builds with that key too. `tumr app uninstall <package>` removes the app instead. |

### The preview is slow or says "Simple drawing"

*Category: Device*

| Field | Details |
|---|---|
| Symptoms | The preview moves slowly, or shows "Simple drawing (no WebGL2 on this PC)", or the run says "Emulator GPU mode: swiftshader". |
| Likely cause | The PC has no graphics driver (Microsoft Basic Display Adapter), runs over remote desktop, or TUMR switched the emulator to software graphics after the graphics card stopped drawing. |
| How to check | `tumr doctor`: the Hardware section lists the graphics adapters, the emulator's graphics mode and why, and the last emulator start checks. |
| Fix | Install or update your graphics card's driver from its maker, then run `tumr run --gpu host` to use the graphics card again. |

### The app screen stays black

*Category: Device*

| Field | Details |
|---|---|
| Symptoms | The problem "The emulator stopped drawing the app": the app runs and Android lists its buttons, but the preview stays black. |
| Likely cause | The emulator lost its connection to the PC's graphics card, usually after a long session; some graphics drivers do this more often. |
| How to check | `tumr screenshot` is black too; the phone's home screen may still show. |
| Fix | TUMR first fixes this itself: it restarts the emulator and the app, and if the screen is black again right away it switches to software graphics and says so in Problems. For an app you opened by hand, and for a frozen screen, the phone window says so and offers **Restart the emulator**; the same button is always in the bar above the phone. It starts the emulator fresh, keeps your apps and their data, and opens your project again. In a terminal: `tumr device use <profile> --cold`. If it keeps happening, use software graphics: `tumr run --gpu swiftshader`. It is slower, and later runs keep it until you run `tumr run --gpu host`. To set it permanently, put `gpu = "swiftshader"` under `[device]` in `%USERPROFILE%\.tumr\config.toml`. |


## Phone over USB

Start with `tumr device doctor`: it reads what Windows sees on USB and what the adb servers list, and names the case below with its fix. It only reads; TUMR never changes phone settings, drivers or another program's adb.

### Windows sees no phone

*Category: Device*

| Field | Details |
|---|---|
| Symptoms | `tumr device doctor` says "Windows sees no Android phone on USB"; `tumr device list` shows no phone; the phone may still charge. |
| Likely cause | A charge-only cable, a hub or monitor port that passes no data, or a locked phone that offers USB only when unlocked. |
| How to check | File Explorer shows no phone, and Device Manager shows nothing new when you plug it in. |
| Fix | Use a data cable (the one that came with the phone works), plug into a port on the PC itself, and unlock the phone. |

### USB debugging is off

*Category: Device*

| Field | Details |
|---|---|
| Symptoms | `tumr device doctor` shows the phone with "no ADB interface" and says it "offers no USB debugging". |
| Likely cause | USB debugging is off, or the phone's USB mode is "Charging only" and the phone offers debugging only in File transfer mode. |
| How to check | On the phone: Settings → Developer options → USB debugging. |
| Fix | Turn on Developer options (Settings → About phone → tap Build number seven times), then USB debugging. Set the USB mode to File transfer from the "USB charging this device" notification. |

### "Allow USB debugging?" not accepted

*Category: Device*

| Field | Details |
|---|---|
| Symptoms | `tumr device list` shows the phone as `unauthorized`. |
| Likely cause | The prompt on the phone was not accepted, was dismissed, or the authorisations were revoked. |
| How to check | `tumr device authorize <id>` shows the steps and the start of your key's fingerprint, which the prompt on the phone also shows. |
| Fix | Unlock the phone, tick "Always allow from this computer" and tap Allow; `tumr device authorize <id>` waits until it is done. No prompt? Set the USB mode to File transfer or replug; then turn USB debugging off and on. |

### Windows driver missing

*Category: Device*

| Field | Details |
|---|---|
| Symptoms | `tumr device doctor` says "Windows has no working driver for the phone's ADB interface" with a Device Manager problem number. |
| Likely cause | No USB driver for the phone's ADB interface; Device Manager shows it with a warning sign. |
| How to check | Device Manager → the phone or "ADB Interface" has a yellow warning sign. |
| Fix | Install the phone maker's USB driver, or Google's USB driver (Android SDK package `extras;google;usb_driver`), then replug the phone. |

### Another adb has the phone

*Category: Device*

| Field | Details |
|---|---|
| Symptoms | `tumr device list` says "Another ADB server (port …) lists 1 device(s); TUMR leaves them alone", or `tumr device doctor` says the phone belongs to another adb server. |
| Likely cause | Android Studio or your own `adb` started first; on Windows only one adb server can use a phone at a time. |
| How to check | `tumr device list` names the other server's port. |
| Fix | TUMR never stops another program's adb. To use the phone in TUMR, close Android Studio or run `adb kill-server`, then unplug and replug the phone. |

### TUMR holds the phone and other tools do not see it

*Category: Device*

| Field | Details |
|---|---|
| Symptoms | `tumr device list` says "TUMR's adb server holds 1 USB phone(s) … unplug and replug the phone"; Android Studio lists no phone. |
| Likely cause | TUMR's adb started first and took the phone; adb on Windows cannot hand a phone over. |
| How to check | `tumr device list` shows the phone. |
| Fix | TUMR's adb stops 5 minutes after TUMR last needs it, or when TUMR closes. Then unplug and replug the phone; the other tool gets it. |

### The phone keeps dropping out

*Category: Device*

| Field | Details |
|---|---|
| Symptoms | The phone appears and disappears, shows `offline`, or `tumr device doctor` says it "dropped out several times in the last 10 minutes". |
| Likely cause | A worn cable, a loose port, a hub or front-panel port, or a phone that switches USB mode. |
| How to check | Wiggle the cable while `tumr device list` runs; the phone flips between states. |
| Fix | Use another cable and a port on the PC itself, then replug the phone. |

### The phone stops answering after adb was restarted

*Category: Device*

| Field | Details |
|---|---|
| Symptoms | After TUMR (or its adb server) was stopped or crashed, `tumr device list` shows the phone as `disconnected`, but `tumr device doctor` says the phone "offers USB debugging, but no adb lists it". |
| Likely cause | Some phones (seen on a OnePlus 15) stop answering adb until they are replugged when the PC's adb server goes away abruptly. |
| How to check | Device Manager still lists the phone's ADB interface. |
| Fix | Unplug and replug the phone. A running session reattaches by itself. |

### Clearing the app's data fails

*Category: Device*

| Field | Details |
|---|---|
| Symptoms | `tumr app clear` (or an agent's `clear_app_data`) says "this phone does not let USB debugging clear an app's data". |
| Likely cause | The phone refuses Android's `pm clear` over USB debugging (seen on OxygenOS). TUMR then clears the app's data through its debug access, but only for the app it built and installed in the current session. |
| How to check | Run your project with `tumr run --device <id>` first, then clear again. |
| Fix | Run the project in a session, or clear it on the phone: Settings → Apps → the app → Storage → Clear data. |

### Taps from the PC do nothing on the phone

*Category: Device*

| Field | Details |
|---|---|
| Symptoms | The preview shows the phone, but clicks, swipes and typing have no effect. |
| Likely cause | The phone blocks input from USB debugging. On Xiaomi / Redmi / POCO phones this needs **USB debugging (Security settings)** in Developer options (Xiaomi asks for a SIM card and a Mi account to turn it on). |
| How to check | The preview shows a message that input is blocked. |
| Fix | Turn on the maker's extra USB debugging switch, or use the phone directly. TUMR never changes that setting. |

### Part of the preview is black

*Category: Device*

| Field | Details |
|---|---|
| Symptoms | The preview is black or partly black while the phone shows the screen. |
| Likely cause | The app or Android protects that screen from capture (banking apps, incognito tabs, the fingerprint prompt, DRM video), or the screen is off. |
| How to check | The preview window says which of these it is. |
| Fix | Nothing to fix: protected screens are not shown on purpose. Use the phone directly for them. |

### An app feature fails although the permission is granted

*Category: Runtime*

| Field | Details |
|---|---|
| Symptoms | The camera gives black frames or the microphone records silence, without an error. |
| Likely cause | Camera or microphone access is switched off in the phone's quick settings or privacy settings (Android does not refuse the app; it hands it nothing). |
| How to check | `tumr app permissions` names it ("granted, but camera access is blocked on the phone"). |
| Fix | Turn camera / microphone access back on on the phone. |

## Agent connection

Start with `tumr agent doctor`: it checks every connected agent's config entry, the `tumr.exe` it starts, its token and a real MCP handshake, and names the fix for each problem.

### The agent does not list the tumr tools

*Category: Environment*

| Field | Details |
|---|---|
| Symptoms | `/mcp` (Claude Code, Codex), Grok Build's MCP settings, Antigravity's MCP Servers or VS Code's server list show no `tumr` server, or it is switched off. |
| Likely cause | The entry is missing, the agent has not been restarted since setup, or the project's server is waiting for your approval. |
| How to check | `tumr agent doctor <agent>` shows whether the entry is there and whether its handshake works. |
| Fix | Run `tumr agent setup <agent>`, then restart the agent. With `--scope project`, Claude Code asks once to approve the project's `.mcp.json`; approve it, or switch it on in `/mcp`. Grok Build and VS Code may ask you to enable a new server. Claude Desktop must be quit completely (also from the tray) and started again, also once after a TUMR update; TUMR's home screen tells you. |


### The tumr server starts and stops at once

*Category: Environment*

| Field | Details |
|---|---|
| Symptoms | The agent reports that the `tumr` server failed or closed; `tumr agent doctor` says *program not found*, *points at another tumr.exe* or *no token for client*. |
| Likely cause | The runtime moved (another install folder or the portable ZIP), or the agent's client was removed. |
| How to check | `tumr agent doctor <agent>` |
| Fix | `tumr agent doctor <agent> --fix` points the entry at the current `tumr.exe`. For a missing token run `tumr agent setup <agent>` again. |


### Setup refuses to edit a config file

*Category: Environment*

| Field | Details |
|---|---|
| Symptoms | `… is not plain JSON (…); comments and trailing commas are not supported, edit it by hand` |
| Likely cause | The agent's config file has comments or a syntax error. VS Code allows comments in `mcp.json`; the runtime never rewrites such a file, so your comments are not lost. |
| How to check | Open the file named in the message. |
| Fix | Remove the comments or fix the error, or add the entry yourself: `tumr agent setup <agent> --print` shows it. |


### The agent waits and then reports a time-out

*Category: Environment*

| Field | Details |
|---|---|
| Symptoms | A tool call to `run_project` or `switch_device` hangs for up to two minutes, then fails. |
| Likely cause | The runtime asks you before an agent runs a new project folder or switches the device, and nobody answered. |
| How to check | `tumr approvals` lists waiting requests; the preview window shows a banner. |
| Fix | Answer in the preview window or with `tumr approvals allow <id> [--always]`. `--always` (or `tumr agent grant <agent> <folder>`) stops it asking for that folder. |


## Creating a project

Problems while TUMR Create makes a new project (a folder that is not empty, a missing creation tool, a template download that fails, files TUMR did not expect, an agent that opened but did not connect) are listed in [Create a new project](create-project.md#troubleshooting). A failed or cancelled creation removes what it made; you can try again at once.

## Still stuck

`tumr doctor` checks the machine. When reporting a problem, attach `tumr doctor --json`, `tumr problems --json` and the newest file in `%USERPROFILE%\.tumr\logs`. Output from `tumr` is already sanitised; check raw log files before you share them.

# Your phone over USB

TUMR runs your app on a real Android phone connected by USB, the same way it runs it on its
emulator: build, install, launch, live preview with touch and keyboard, the device log, problems
with file and line, and your coding agent working on it.

TUMR never changes a setting on your phone, never grants your app's permissions (you answer
the prompts, as a user would), never uses root, and installs only what you run.

## Before you start

| What | Needed |
|---|---|
| Phone | Android 10 (API 29) or newer |
| USB debugging | Settings → About phone → tap *Build number* 7 times; then Settings → System → Developer options → *USB debugging* |
| Cable | A USB **data** cable (many cables only charge) plugged into the PC itself, not a monitor or hub port |
| Driver | Usually none: Windows installs it. If Device Manager shows the phone with a warning sign, install the maker's USB driver |

Phones tested so far, and how you can help test yours: [Help test TUMR on your phone](phone-testing.md).

## 1. Connect and allow

Plug in the phone and unlock it. It asks **Allow USB debugging?** — tick *Always allow from this
computer* and tap **Allow**.

```powershell
tumr device list
```

Your phone appears with an id that starts with `d-` (TUMR never shows the phone's serial number)
and the status `authorised`. If it says `unauthorized`, run `tumr device authorize <id>`: it shows
the steps and waits until you tap Allow. If the phone is not listed, see
[Phone over USB](troubleshooting.md#phone-over-usb) or run:

```powershell
tumr device doctor
```

It checks what Windows sees on USB and names the problem (charge-only cable, USB debugging off,
another program holding the phone, …).

`tumr device info <id>` shows the model, Android version, screen, battery and free storage;
`tumr device capabilities <id>` the hardware the phone reports (cameras, sensors, Bluetooth, NFC…)
and whether it is switched on.

## 2. Run your project on the phone

```powershell
tumr run --device <id>
```

Or choose it in the window: while an app runs, open the device menu of the phone window. Your phone stands there under
**Phone on the USB cable** within seconds after you plug it in. Choose it, and the running app moves to the phone.

TUMR checks the phone first (Android version, CPU type, free space), builds for that phone,
installs, launches and opens the preview. Saved changes then reach the phone by themselves:
Flutter hot reload, React Native / Expo Fast Refresh, and for Kotlin / Java a quick rebuild and
reinstall.

A phone is only used when you choose it (`--device`, `tumr device use <id>` or
`tumr device select <id>`); TUMR never picks one by itself.

**Expo:** a project that needs a development build is built and installed. Expo Go is never
installed by TUMR on a phone: install it from Google Play if you use it.

## 3. Live preview and input

The preview window shows the phone's screen live (about 30–40 frames a second). Click to tap,
drag to swipe, scroll with the wheel, type with the keyboard; the toolbar has back, home, recents,
volume and power. Sound keeps playing on the phone.

Some screens are protected by the app or by Android (banking apps, incognito tabs, the
fingerprint prompt): they appear black in the preview and the window says why. A locked or
switched-off screen is shown as such.

`tumr screenshot` saves a picture of the phone's screen.

## 4. Logs, problems and the app

| Command | What it does |
|---|---|
| `tumr problems` | Build errors, crashes and runtime errors with file and line — and which phone and run they happened on |
| `tumr device logs <id>` | The phone's log, read live while a session runs; filters `--package`, `--level W`, `--grep`, `--minutes`; `-f` to follow |
| `tumr device logs <id> --export` | A sanitised copy of the kept log (current and previous run; personal data masked) |
| `tumr app perf` | Memory, CPU and last start-up time of the app (a snapshot, not a profiler) |
| `tumr app permissions` | Which permissions are denied, permanently denied, not declared, restricted by the Android version, or granted but failing — with what to do; and which hardware the app really used |
| `tumr app stop` / `restart` | Stop or restart the app without rebuilding |
| `tumr app clear` / `uninstall` | Delete the app's data / remove it (asks first; cannot be undone) |

Some phones keep only a few seconds of log (TUMR tells you so); TUMR reads it live, so nothing is
lost while a session runs.

**What TUMR keeps:** the phone's log of the current and previous run, for at most 7 days and up to
a size limit (`[storage] device_logs_cap_mb`), on your PC only. File contents, places and nearby
devices' addresses are masked before anything is written. `tumr device logs <id> --delete` removes
it (asks first).

## 5. Unplugging, locking, rebooting

Unplug the phone, switch its USB mode, lock it or reboot it: the session waits and reattaches by
itself when the phone is back and unlocked. After a reboot TUMR tells you to run the project again
(Android closed the app). If the phone stays away for 10 minutes, TUMR stops waiting; start again with `tumr device use <id>`.

## 6. Your coding agent and the phone

Agents see your phone through TUMR's tools (`list_devices`, `device_info`, `device_logs`,
`app_permissions`, …) with its `d-` id, never its serial number. Things that only you can do on the
phone — accept "Allow USB debugging?", use your fingerprint or face, answer permission prompts,
unlock, replug — the agent asks you to do. Selecting a phone, clearing app data and uninstalling
always wait for your approval, and an agent can take screenshots of the phone only while your app
is in front. See [Agents](agents.md#permissions).

## Other tools and your phone

TUMR runs its own adb server (port 5137) and never touches yours (5037) or Android Studio's. One
adb server at a time can hold a USB phone: while TUMR uses it, Android Studio and your own `adb`
do not see it. TUMR lets go about 5 minutes after it last needs the phone, or when it closes; then
unplug and replug the phone for the other tool. `tumr device list` tells you when this applies.

## Not supported yet

The phone's screen and `tumr run` over Wi-Fi ([TUMR Mate](tumr-mate.md) opens your projects over Wi-Fi), more than one phone in a session, and Windows on Arm PCs for phones.

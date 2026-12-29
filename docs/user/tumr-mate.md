# TUMR Mate: your projects on your phone

TUMR Mate is an Android app that opens your projects from TUMR without installing each one. React
Native, Expo, Flutter, web, Kotlin and Java projects open in it in seconds, and what you save shows
at once. It works on the emulator and on your phone, over a cable or over Wi-Fi.

## Before you start

| What | Needed |
|---|---|
| Phone or emulator | Android 11 or newer |
| PC | TUMR, with your project set up once ([Getting started](getting-started.md)) |
| First connection | A USB cable, or the phone's camera for a code |

**In the desktop app** you find TUMR Mate in three places, each with the same steps (get the app,
connect, open your project):

- **In the setup:** choose **TUMR Mate on my phone** in the step **Run on**. Setup then leaves out
  the emulator, and **Run** opens your projects in TUMR Mate.
- **In the phone window:** the tab **TUMR Mate** beside **Emulator** moves the running project to
  your phone. **Switch back to the emulator** brings it back.
- **On the home screen:** **Use TUMR Mate**, and **Open in TUMR Mate** at each project.

## 1. Put TUMR Mate on the phone

**Over the cable:** plug the phone in ([Your phone over USB](phones.md)), then:

```powershell
tumr mate install
```

TUMR shows the version and who signed it, and asks before it installs.

**With a code:** open the **TUMR Mate** tab of the phone window, or run `tumr mate qr`, and scan the code
with the phone's camera. Android asks whether your browser may install apps; allow it, and install
TUMR Mate. The file is about 110 MB.

## 2. Open a project

In the project's folder:

```powershell
tumr mate start
```

TUMR looks at the project first and says what of it needs its own app. Then the project opens in
TUMR Mate. Save a file and the change shows: React Native, Expo and web projects take it over while
they run; Flutter, Kotlin and Java projects are built and opened again. Ctrl+C closes the project.

| Command | What it does |
|---|---|
| `tumr mate check` | What of a project works in TUMR Mate, before anything is built |
| `tumr mate start --device <id>` | On your phone (`tumr device list` shows its id) |
| `tumr mate start --full` | As its own app, next to TUMR Mate, for push messages, background services and the like. For an Expo project TUMR offers to make the `android` folder it needs, and does it after your yes |
| `tumr mate list`, `tumr mate clean` | Your projects on the device, and removing them |
| `tumr mate stop` | Close the open project |

Projects you opened stay in TUMR Mate's list. Tap one to open it again: TUMR starts it on your PC by
itself, and a project you closed a moment ago is back in seconds. The menu beside it opens its own app,
shows both side by side, or forgets the project and its data.

## 3. Work without the cable

Phone and PC in the same Wi-Fi:

1. On the PC, open the **TUMR Mate** tab of the phone window and press **Show code**, or run
   `tumr mate pair`.
2. Scan the code with the phone's camera and tap **Connect**.
3. TUMR Mate shows the name of your PC and a number of four digits. When the same number stands on
   your PC, tap **Connect**. Android 17 also asks about the local network: allow it.

The phone now stands in `tumr device list`, and `tumr mate start --device <id>` opens projects on it
as over the cable, with live changes, errors and crashes. It connects again by itself whenever
TUMR Mate is open in this Wi-Fi.

- **The code works once, for five minutes.** Show it only to your own phone. The connection is
  encrypted, and your phone accepts no other PC in its place.
- **TUMR listens in your network only while a phone is paired or a code is shown.** Windows may ask
  once whether TUMR may do that: allow it for private networks.
- `tumr mate pair --list` shows the paired phones, `--forget <phone>` ends a pairing, `--off` and
  `--on` switch Wi-Fi for all of them. On the phone, use **Disconnect** or **Forget this PC**.

Over Wi-Fi TUMR reaches TUMR Mate and the projects in it. For the phone's screen on your PC and for
following a project's own app, plug in the cable.

## 4. Show a project to somebody

```powershell
tumr mate demo
```

makes a finished copy of a web, React Native or Expo project in TUMR Mate that runs without your PC,
for a meeting or a train. It is an entry of its own, "… (demo)"; the project you work on stays
beside it. Flutter, Kotlin and Java projects run without the PC once they were opened.

A web project needs a `build` script that makes finished pages (`dist`, `build` or `out`).

## When a project needs more than TUMR Mate has

- **A native module that TUMR Mate does not have:** `tumr mate build` makes a TUMR Mate with the
  modules of your projects, as an app of its own beside the standard one. TUMR says first how much
  space the build needs; about 1 GB stays on your PC. **Setup → Ready → Where the GB go** and
  `tumr components` list these, and you remove one there. One that opened no project for 30 days goes by
  itself; the app on your phone stays.
- **Something only an app of its own can do:** a card on the phone says so while the project runs,
  with **Run as its own app**.

## Versions

<!-- versions: scripts/versions.py --pages -->
| Framework | Opens directly | With a TUMR Mate built on your PC |
|---|---|---|
| Flutter | 3.50.4 | – |
| Expo SDK | 58 and 57 | 55 to 56 |
| React Native | 0.88 and 0.86 | 0.83 to 0.87 |
| Kotlin | All tested versions | Not needed |
| Next.js | All tested versions | Not needed |
| Vite | All tested versions | Not needed |
<!-- /versions -->

Every other version runs as its own app with `tumr mate start --full`, and TUMR Mate's list opens it
from there. For Flutter, TUMR installs the version that TUMR Mate carries when you say yes.

## Good to know

- Projects in TUMR Mate share one Android app: a permission you allow counts for all of them. Open
  only projects you trust.
- TUMR Mate has no account and collects nothing ([Privacy](privacy-and-security.md)).
- It is free to use, also at work, under [its own licence](../../apps/tumr-mate/LICENSE).

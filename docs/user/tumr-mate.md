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

Phone and PC in the same network. All three ways work:

- both in your Wi-Fi,
- the PC in your phone's own hotspot,
- the PC online through your phone's cable (USB tethering).

Then connect once:

1. On the PC, open the **TUMR Mate** tab of the phone window and press **Show code**, or run
   `tumr mate pair`.
2. Scan the code with the phone's camera and tap **Connect**.
3. TUMR Mate shows the name of your PC and a number of four digits. When the same number stands on
   your PC, tap **Connect**. Android 17 also asks about the local network: allow it.

The phone now stands in `tumr device list`, and `tumr mate start --device <id>` opens projects on it
as over the cable, with live changes, errors and crashes. It connects again by itself whenever
TUMR Mate is open and both are in one network, also in another one than before: pair once, then use
it at home, at work and on your hotspot.

- **The code works once, for five minutes.** Show it only to your own phone. The connection is
  encrypted, and your phone accepts no other PC in its place.
- **TUMR listens in your network only while a phone is paired or a code is shown.** Windows may ask
  once whether TUMR may do that: allow it. When Windows keeps phones out of the network you are in,
  the **TUMR Mate** tab says so and has a button for it; `tumr admin allow-phones` does the same.
  Windows asks for your yes, and only devices in your own network get in.
- `tumr mate pair --list` shows the paired phones, `--forget <phone>` ends a pairing, `--off` and
  `--on` switch Wi-Fi for all of them. On the phone, use **Disconnect** or **Forget this PC**.

Over Wi-Fi TUMR reaches TUMR Mate and the projects in it. For the phone's screen on your PC and for
following a project's own app, plug in the cable.

### Several devices

A phone, a foldable and a tablet: pair each once, and all of them can be connected at the same time.
**Your devices** on the page **Device** shows them in their shape, lit while they are here.

- **The order is yours.** A project opens on the first device from the left that is here; when that one
  is away, the next one gets it. **Earlier** and **Later** move a device.
- **One tap decides:** a project tapped in TUMR Mate opens on the device you tapped.
- **All together:** choose it on the shelf, and a project opens on every paired device in your network at
  the same time. Each saved change reaches all of them, so you see phone, foldable and tablet side by
  side. A device that joins later opens the project too. Closing it on one device leaves the others
  running; closing it on the first one, or pressing **Stop**, closes it everywhere.
- **First one here:** the project is on one device, and opening it on another moves it there.
- **Beside Run** on Home you choose another device for now. In a terminal: `tumr mate start --device <id>`,
  `tumr mate pair --first <name>` puts one
  first, and `tumr mate pair --together on` opens projects on all of them.
- **Put a device aside:** TUMR Mate stays connected behind other apps for 30 minutes, and its notification
  says so. Later, open TUMR Mate on it, and it is here again.
- **Rename** a device when you have two of the same, or **Forget** one you no longer use.

## 4. Show a project to somebody

```powershell
tumr mate demo
```

makes a finished copy of a web, React Native or Expo project in TUMR Mate that runs without your PC,
for a meeting or a train. It is an entry of its own, "… (demo)"; the project you work on stays
beside it. Flutter, Kotlin and Java projects run without the PC once they were opened.

A web project needs a `build` script that makes finished pages (`dist`, `build` or `out`).

## Uninstall TUMR Mate

In the TUMR window, open **Settings** and press **Uninstall** beside the device. Over the cable TUMR removes it
at once; without a cable, confirm it on the phone. What your projects saved in TUMR Mate goes with it; your
projects on the PC stay. You can also uninstall it on the phone like any other app.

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

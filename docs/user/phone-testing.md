# Help test TUMR on your phone

TUMR runs Android apps on a USB-connected phone (Android 10 or newer) as well as on its emulator.
So far it has been tested on five phones. Phones differ a lot between makers and Android versions —
some refuse commands others accept, some drop the connection when the USB mode changes — so every
additional phone helps.

If you have a Windows PC and an Android phone and would like to help, you can run the checks below
at your own pace and send the results as a GitHub issue. Any subset of the checks is useful.

## Phones tested so far

"Not tested" means nobody has run that check on that phone yet — it does not mean it fails.

The vivo and AI+ results are from TUMR 0.1.40, which adds support for these makers' phones.

### Devices

| Maker (system) | Model | Android | API | CPU (ABI) | Connection and authorisation | Known quirks |
|---|---|---|---|---|---|---|
| OnePlus (OxygenOS 17) | OnePlus 15 (`CPH2745`) | 17 | 37 | arm64-v8a | USB; "Allow USB debugging?" accepted; reconnects after unplug, USB-mode change and reboot | Refuses clearing app data over USB (TUMR clears its own debug builds another way); needs a replug after the PC's adb server is killed; keeps only ~10–18 s of log |
| Xiaomi (HyperOS 3.0) | Xiaomi 12 Pro (`2201122G`) | 15 | 35 | arm64-v8a | USB; "Allow USB debugging?" accepted | Input from the PC is blocked unless "USB debugging (Security settings)" is on (needs a SIM card) |
| vivo (OriginOS 7) | X200T (`V2561`) | 17 | 37 | arm64-v8a | USB, no driver needed; "Allow USB debugging?" accepted; reconnects after unplug and USB-mode change in 2–4 s | Asks before each new install; may ask for USB debugging again after TUMR restarts its USB connection |
| AI+ | Pulse 2 4G (`AI+ Pulse 2 4G`) | 16 | 36 | arm64-v8a | USB, no driver needed; "Allow USB debugging?" accepted; reconnects after unplug and USB-mode change in about 3 s | Keeps a short log (256 KB) |
| Motorola | moto g86 power 5G (`moto g86 power 5G`) | 16 | 36 | arm64-v8a | USB, no driver needed; "Allow USB debugging?" accepted; reconnects after unplug and USB-mode change in 3–4 s | Keeps a short log (256 KB) |

### Apps and features

| Phone | Kotlin | Java | Flutter | React Native | Expo Go | Expo dev build | Web app | Live preview | Input (taps, typing) | Device log and crashes | Reconnect after unplug / reboot |
|---|---|---|---|---|---|---|---|---|---|---|---|
| OnePlus 15 | Passed | Passed | Passed | Passed | Not tested | Passed | Passed | Passed | Passed | Passed | Passed |
| Xiaomi 12 Pro | Not tested | Not tested | Not tested | Not tested | Not tested | Not tested | Not tested | Not tested | Blocked by maker | Not tested | Partial |
| vivo X200T | Passed | Passed | Passed | Passed | Not tested | Passed | Passed | Passed | Passed (taps; typing not tested) | Passed | Passed (unplug, USB mode) |
| AI+ Pulse 2 4G | Passed | Passed | Passed | Passed | Not tested | Passed | Passed | Passed | Passed | Passed | Passed (unplug, USB mode) |
| moto g86 power 5G | Passed | Passed | Passed | Passed | Not tested | Passed | Passed | Passed | Passed | Passed | Passed (unplug, USB mode) |

### Hardware (with TUMR's hardware test app)

| Phone | Camera | Mic | Speaker | Fingerprint | Face | Location | Sensors | Bluetooth LE | Wi-Fi | NFC | Vibration | Flashlight | Notifications |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| OnePlus 15 | Passed | Passed | Passed | Passed | Detected | Passed | Passed (no barometer) | Passed | Detected | Partial | Passed | Passed | Passed |
| Xiaomi 12 Pro | Not tested | Not tested | Not tested | Not tested | Not tested | Not tested | Not tested | Not tested | Not tested | Not tested | Not tested | Not tested | Not tested |
| vivo X200T | Detected | Detected | Detected | Detected | Detected | Detected | Detected (no barometer) | Detected | Detected | Detected | Detected | Detected | Not tested |
| AI+ Pulse 2 4G | Passed | Passed | Passed | Passed | Not on this phone | Passed | Passed (accelerometer, light, proximity) | Not tested | Detected | Not on this phone | Passed | Passed | Passed |
| moto g86 power 5G | Passed | Passed | Passed | Passed | Detected | Passed | Passed (no barometer) | Passed | Detected | Not on this phone | Passed | Passed | Passed |

**Passed** ran and worked · **Partial** some steps worked · **Detected** the phone reports it, no app test yet ·
**Blocked by maker** the phone refuses it · **Not on this phone** the phone has no such part · **Not tested** nobody has run it yet.

## What you need

- A Windows 11 PC (x64, Intel or AMD) with **TUMR 0.1.38 or newer** installed ([download](https://github.com/Jishnu2608/TUMR/releases)).
- An Android phone with **Android 10 or newer** and a USB cable that carries data.
- **USB debugging** turned on: Settings → About phone → tap *Build number* 7 times, then
  Settings → System → Developer options → *USB debugging*. When you plug in, accept **Allow USB debugging?**
- About 30 minutes for the core checks.

TUMR does not change any setting on your phone, never grants permissions and never installs anything
without you running a command. Every check below installs a small test app; remove it at the end
(step 7).

## The checks

Open PowerShell. `<id>` below is your phone's id from step 1 (it starts with `d-`).

### 1. Connection

```powershell
tumr device list
tumr device info <id>
```

Record: maker, model, Android version, API level, CPU (ABI), and whether the phone showed
**Allow USB debugging?** and was then listed as `authorised`. If it is not listed, run
`tumr device doctor` and note what it says.

### 2. Hardware the phone reports

```powershell
tumr device capabilities <id>
```

Paste the output (it contains no serial number).

### 3. Run an app

Create a small sample app and run it on the phone (pick one or more frameworks):

```powershell
tumr create --framework kotlin --name phonetest --agent none
tumr run phonetest --device <id>
```

Some phones ask before each install; tap **Install** there.

Frameworks: `kotlin`, `java`, `flutter`, `react-native`, `expo`. Record for each: did the app open
on the phone, and how long the first run took. Then change a visible text in the app's code, save,
and record whether the phone showed the change (and how long it took).

**All sample apps in one go:** with a clone of the repository, `tumr trust sample-app` and Python, this runs every sample
on your phone, changes and breaks its code, checks what arrives, and puts the files back:

```powershell
python scripts/phone-check.py --device <id>
```

### 4. Live preview and input

```powershell
tumr preview
```

Record: does the phone's screen appear in the window, does tapping in the window tap the phone,
and does typing reach the app. Lock the phone for a few seconds and unlock it: does the preview
continue?

### 5. Device log and a crash

```powershell
tumr device logs <id> --level W
tumr problems
```

Record whether log lines appear. Optional: add a line that throws an exception to a button in the
sample app, tap it, and check that `tumr problems` shows the crash with the file and line.

### 6. Reconnect

With the app running (`tumr session` shows `running`):

1. Unplug the phone, wait 10 seconds, plug it back in. Does `tumr session` show `running` again
   ("reattached to the phone")?
2. Switch the phone's USB mode (pull down the notification shade → USB → *Charging only*, then
   *File transfer*). Same question.
3. Optional: reboot the phone. TUMR should say the app is not running and to run it again.

### 7. Clean up

```powershell
tumr app uninstall <package> --target <id>
tumr stop
```

`<package>` is the app's id shown by `tumr run` (for the sample: `com.example.phonetest`).

### Optional: hardware test app

The repository's hardware test app, **Hardware Scan**, checks the camera, microphone, fingerprint, location, sensors,
Bluetooth, NFC, vibration and notifications with Android's own APIs (nothing is saved or sent).
Clone the repository, then:

```powershell
tumr trust "sample-app/Hardware Scan"
tumr run "sample-app/Hardware Scan" --device <id>
```

**Typing:** open `tumr preview`, click the line at the bottom of the app's screen and type `Hello 42, ok?` on the PC's
keyboard. The app then says `ok: typed correctly`.

Press **Scan all** on the phone and answer the permission prompts, then the keys Biometric, Background
and NFC; each result appears on the app's screen (for example `ok: photo 1920x1080, … not saved`). Note them, then:

```powershell
tumr app permissions com.tumr.samples.hardware --target <id>
tumr app uninstall com.tumr.samples.hardware --target <id>
```

## Sending your results

Open a [**Phone test report**](https://github.com/Jishnu2608/TUMR/issues/new?template=phone_test_report.yml)
issue and fill in what you checked. Partial results are welcome.

**Please never post:** your phone's serial number, screenshots that show your own apps, messages,
notifications or photos, your user name or file paths with it. TUMR's own output already hides
serial numbers and masks personal data; if you paste anything else, check it first.

Thank you — every phone tested makes TUMR work for more people.

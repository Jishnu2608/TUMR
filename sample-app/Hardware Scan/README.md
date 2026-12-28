# Hardware Scan — Kotlin (Jetpack Compose)

A light desktop terminal that checks the hardware of a **real Android phone** (Android 10 or newer; the emulator works too). The screen shows what is happening, and below it every piece of hardware has its own key with a lamp. Each test uses Android's own API, asks for its permission only when it needs it, and ends with one structured result.

- **Press a key** to run one test. Its lamp blinks while the test runs, then shows green (ok), amber (denied, switched off or not there) or red (failed).
- **Scan all** runs the twelve tests that need nobody's hands, one after the other. Biometric, Background and NFC wait for a person, so they have their own keys.
- **Type at the prompt:** `scan`, `stop`, `clear`, `help` or a test's name, for example `rear-camera`.
- **Typing test:** type `Hello 42, ok?` and the terminal answers `ok: typed correctly`; what you type is never logged.

The case is drawn by the app itself, without pictures: raised and pressed-in surfaces with one light from the top left ([Surfaces.kt](app/src/main/kotlin/com/tumr/samples/hardware/Surfaces.kt)), keys that travel, lamps in metal rings and a screen behind glass ([Panel.kt](app/src/main/kotlin/com/tumr/samples/hardware/Panel.kt)). It turns sideways as well.

| Test | What happens on the phone |
|---|---|
| Rear / front camera: photo | Takes one photo; only its size is reported, nothing is saved |
| Rear camera: 2 s video | Records 2 s (no sound), reports the size, deletes the file |
| Flashlight | Torch on for 1 s |
| Microphone | Records 2 s, plays it back, reports the peak level; nothing is saved |
| Speaker | Plays a 1 s tone |
| Biometric prompt | Shows Android's prompt; you authenticate on the phone (no biometric data is read) |
| Location | Asks for one fix; reports precise/approximate and accuracy, never coordinates |
| Sensors | 2 s of readings; reports event counts and which sensors the phone lacks |
| Bluetooth LE | 5 s scan; reports how many devices, never addresses or names |
| NFC | Waits 15 s for a tag; reports its technologies, never its ID |
| Vibration | 0.3 s |
| Notification | Posts one notification |

Results: `ok`, `denied` (permission refused — a valid path to test), `unavailable` (no such hardware), `off` (switched off on the phone), `cancelled`, `failed`.

## Run it

```powershell
tumr trust .
tumr run --device <id from `tumr device list`>
tumr test
```

## Where the results go

Each result is a JSON line, written to the log (tag `TumrHw`) **and** to the app's private file `files/tumr-hw-results.jsonl`. Some phones keep only seconds of log (the OnePlus 15's 256 KiB buffer lasts about 10 s), so read the file afterwards, or follow the log live with `tumr device logs --tag TumrHw -f`:

```powershell
adb shell run-as com.tumr.samples.hardware cat files/tumr-hw-results.jsonl
```

TUMR never grants permissions or changes phone settings: you answer the prompts on the phone, as a real user would.

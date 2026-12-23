# Hardware tests — Kotlin (Jetpack Compose)

A test app for a **real Android phone** (Android 10 or newer). One button per piece of hardware; each test uses Android's own API on the phone's real hardware, asks for its permission only when it needs it, and ends with one structured result. A text field at the top tests typing: type `Hello 42, ok?` and the app says `ok: typed correctly`; what you type is never logged.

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
```

## Where the results go

Each result is a JSON line, written to the log (tag `TumrHw`) **and** to the app's private file `files/tumr-hw-results.jsonl`. Some phones keep only seconds of log (the OnePlus 15's 256 KiB buffer lasts about 10 s), so read the file afterwards, or follow the log live with `tumr device logs --tag TumrHw -f`:

```powershell
adb shell run-as com.tumr.samples.hardware cat files/tumr-hw-results.jsonl
```

TUMR never grants permissions or changes phone settings: you answer the prompts on the phone, as a real user would.

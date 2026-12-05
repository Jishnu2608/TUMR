# USB-301 — Phone preview on a real phone (the USB-D3 condition)

**Date:** 2026-12-05 · **Host:** Windows 11, Intel Core Ultra 7 258V, Intel Arc 140V, ~31.5 GB RAM
**Phone:** OnePlus 15 (Android 17, API 37), USB, TUMR's private adb server (port 5137)
**Code (throwaway):** `poc/preview/` — `bridge` (Rust), `viewer` (Tauri 2, WebView2 / Edge 158),
`web/index.html`, `sweep-phone.ps1`
**Status:** **Condition met.** Latency and frame rate within target on the main path; the fallback
path works; the server version is pinned and checked; audio stays on the phone; no phone setting
is changed.

## Pipeline

```
phone ── scrcpy-server 5.0.1 (H.264, phone's hardware encoder, audio=false, control=true)
      ── adb forward (TUMR's adb, port 5137) → bridge (Rust): session/media packets → WebSocket
      → viewer (WebView2): WebCodecs VideoDecoder (optimizeForLatency) → canvas
      ← touch / keys → scrcpy control messages → WebSocket → bridge → control socket
fallback: no WebCodecs → bridge streams `adb exec-out screencap -p` PNG frames → canvas
```

## Version pin

- `scrcpy-server-v5.0.1` from the GitHub release of Genymobile/scrcpy, 733,930 bytes, SHA-256
  `764eb6f79811d5211fe9df341120882ba9994c7a61b897d7bf3fb662e53bc536` (the release's published
  digest; the same file as POC-003).
- The bridge checks the SHA-256 before pushing: another file → `REFUSED: … is not
  scrcpy-server 5.0.1 (SHA-256 …)`, exit 2, nothing sent to the phone (tested).
- A client/server version mismatch → the server's own error ("The server version (5.0.1) does
  not match the client (5.0.0)") is turned into `REFUSED: the phone's scrcpy-server and this
  client are different versions …`, exit 3 (tested by starting the client as 5.0.0).

## Results

Latency = time from the touch-down sent to the phone until the first decoded frame where the
calculator sample's display changed (taps alternate between its "7" and "AC" keys; the app acts
on release, 40 ms after the down, so the numbers include that 40 ms). 40 taps per run.

| Path | Stream | Latency p50 | Latency p95 | Frame rate (scrolling a list) |
|---|---|---|---|---|
| WebCodecs | 586×1280 | 101.5 ms | 127.4 ms | 57.3 fps |
| WebCodecs | 880×1920 | 99.9 ms | 119.7 ms | 57.0 fps |
| Fallback (screencap PNG) | 1272×2772 | 511.7 ms | 976.1 ms (n=10) | 1.9 fps |

Target (NFR-02/03): p95 ≤ 150 ms, ≥ 30 fps — met on the WebCodecs path. The fallback path is a
working but slow degraded mode (for a WebView without WebCodecs).

Resources (averages over a measurement run):

| Process | CPU (cores) | RAM |
|---|---|---|
| bridge | 0.01–0.02 | 7–8 MB |
| viewer (Tauri host) | ~0 | 27–28 MB |
| WebView2 processes of the window | 0.25–0.45 (fallback 0.12) | 490–530 MB (fallback ~400 MB) |

Compared with the emulator (POC-003, software encoder in the emulator): the phone's hardware
encoder gives ~57 fps where the emulator gave 8–21 fps; latency is similar or lower.

## Audio

The server runs with `audio=false`. With the preview open, the owner played audio on the phone,
once started on the phone and once started by clicking in the preview window: both times it was
heard from the phone's own speaker (owner, 2026-12-05). Nothing is captured or redirected to the
PC. (A first "sound on phone" answer was a mis-click without playing anything; the check was
redone.)

## Phone settings

None changed. POC-003 turned on "show touches" (an emulator setting); the phone bridge does that
only with `EMULATOR=1`. Latency is measured on an app's own screen instead of the
pointer-location overlay.

## Mistake during the measurement (logged honestly)

The first frame-rate runs used the phone's Settings list and still sent their latency taps
(bottom-centre and centre of the screen): they opened the wallpaper screen
(`com.oplus.wallpapers`) and sent about 80 taps there before it was noticed. The phone was taken
back to the home screen and the owner was asked to check the wallpaper and settings. Later runs
tapped only inside the test app. Rule for the product and for tests: never send input to an app
the user did not choose; measurements use TUMR's own sample apps.

## Not covered here (later items)

Rotation, reconnect, full-screen, resource release on stop and a 1 h memory check (USB-303);
coordinate mapping in both orientations, text and keys (USB-304); secure windows (USB-306).
The bridge and page are PoC code; the product version goes into `tumr-stream` (USB-302).

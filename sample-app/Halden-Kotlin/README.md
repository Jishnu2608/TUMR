# Halden — a watch and world clock in Kotlin (Jetpack Compose)

A clock app for Android written in **Kotlin with Jetpack Compose**, used to try the Toolchain Universal Mobile Runtime: run it on the emulator or on your phone, edit it, break it on purpose and watch the runtime (and your coding agent) report the problem.

What it does:

- One large dial with the time of a city. The ring around it shows 24 hours with noon at the top, day and night with the real sunrise and sunset, and where the sun is now. The second hand beats eight times a second, like a mechanical watch.
- Three more cities below. Tap one and the large dial runs to its time.
- Pull the strip to look up to a day ahead or back; every clock follows. Tap it to return to now.

The glass is drawn without blur and without a shader: `Glass.kt` draws the sky again inside each pane, smaller towards the edge, and keeps the result as a picture. Only the hands are drawn while the clock runs.

## Run it

In VS Code with the **Toolchain Universal Mobile Runtime** extension (the workspace recommends it):

1. Open this folder (`sample-app/Halden-Kotlin`).
2. Run **Toolchain Universal Mobile Runtime: Run on Emulator** from the Command Palette, or click **Mobile** in the status bar (bottom left) for all actions. The first time it asks to trust the folder, because building runs the project's own scripts.
3. The phone appears in the **Mobile Preview** panel. Save a file and the app updates: Kotlin has no hot reload outside Android Studio, so the runtime runs an incremental Gradle build and starts the app again.
4. Build errors and crashes appear in VS Code's **Problems** panel with file and line.
5. **Toolchain Universal Mobile Runtime: Connect Copilot** gives VS Code's agent mode the runtime's tools.

From a terminal instead:

```powershell
tumr trust .
tumr run
```

## Tests

`WorldTimeTest.kt` covers time zones, summer time, differences between cities, sunrise and sunset (`gradlew test`, or `tumr test .`).

| File | What is in it |
|---|---|
| `WorldTime.kt` | Cities, time zones, the sun |
| `Dial.kt` | The large dial, its hands, the small clocks |
| `Glass.kt` | The sky and the glass |
| `MainActivity.kt` | The screen |

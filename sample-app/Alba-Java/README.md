# Alba — a weather station in Java (Android views)

A weather app for Android written in **Java with Android's own drawing (no libraries)**, used to try the Toolchain Universal Mobile Runtime: run it on the emulator, edit it, break it on purpose and watch the runtime (and your coding agent) report the problem.

What it does:

- Turn the brass knob: once round is one day. The sky behind the porthole goes from night to sunrise to noon and back.
- The flaps show the temperature; the lever changes between °C and °F.
- Two gauges show wind and rain, with needles that swing.
- The keys beside the name plate lead to the next city.

The look is skeuomorphism: brass, enamel, glass and screws, all drawn in code on a `Canvas`. The weather is made up.

## Run it

In VS Code with the **Toolchain Universal Mobile Runtime** extension (the workspace recommends it):

1. Open this folder (`sample-app/Alba-Java`).
2. Run **Toolchain Universal Mobile Runtime: Run on Emulator** from the Command Palette, or click **Mobile** in the status bar (bottom left) for all actions. The first time it asks to trust the folder, because building runs the project's own scripts.
3. The phone appears in the **Mobile Preview** panel. Save a file and the app updates: Java has no hot reload outside Android Studio, so the runtime runs an incremental Gradle build and starts the app again.
4. Build errors and crashes appear in VS Code's **Problems** panel with file and line.
5. **Toolchain Universal Mobile Runtime: Connect Copilot** gives VS Code's agent mode the runtime's tools.

From a terminal instead:

```powershell
tumr trust .
tumr run
```

## Tests

`WeatherTest.java` covers temperatures, day and night, units and the clock (`gradlew test`, or `tumr test .`).

| File | What is in it |
|---|---|
| `Weather.java` | The weather at any hour |
| `SkyView.java` | The porthole and the sky |
| `FlapView.java` | The flaps of the temperature |
| `KnobView.java`, `LeverView.java`, `PlateView.java` | What can be turned and pressed |
| `GaugeView.java` | The gauges |
| `Metal.java` | Brass, enamel, screws, engraved letters |

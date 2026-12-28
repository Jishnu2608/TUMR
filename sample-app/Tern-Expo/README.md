# Tern — personal finance, an Expo dev build (TypeScript)

An **Expo** app on the **dev-build path**: the `android` folder (made once with `npx expo prebuild --platform android`) holds the native project, and `expo-dev-client` is installed. The Toolchain Universal Mobile Runtime builds that native app with Gradle, installs it on the emulator and starts Metro with `expo start --dev-client`; your TypeScript reloads with Fast Refresh.

(An Expo app **without** an `android` folder runs in Expo Go instead, with no native build.)

What it does:

- Lay a finger on the chart and pull: the balance above is the one of that day.
- Switch between week, month, three months, six months and a year; the line flows from one into the next.
- Turn the knob to set a weekly limit; the ring around it shows what is spent.
- Filter the payments, open one, hide all amounts.

The look is neomorphism: one material, raised or pressed in, drawn with React Native's own `boxShadow`. The chart is made of plain views. All names and amounts are made up.

## Run it

```powershell
tumr trust .
tumr run
```

Or in VS Code with the **Toolchain Universal Mobile Runtime** extension: open this folder and run **Run on Emulator**. Build errors and crashes appear in the **Problems** panel with file and line. The first run installs the JavaScript dependencies and builds the native app, which takes several minutes once.

| File | What is in it |
|---|---|
| `src/money.ts` | Payments, balances, amounts in words |
| `src/soft.tsx` | The surface: raised, sunk, and keys |
| `src/Chart.tsx` | The chart |
| `src/Limit.tsx` | The knob |
| `App.tsx` | The screen |

`test/money.test.ts` covers the figures (`npm test`).

## Keep the path short

Native builds on Windows hit the 260-character path limit in deep folders. If the build fails with "Filename longer than 260 characters", copy this folder to a short path such as `C:\dev\tern` and run it from there.

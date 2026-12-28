# Maison Vale — a furniture shop in React Native (TypeScript)

One chair, large, for Android, written in **TypeScript with React Native**, used to try the Toolchain Universal Mobile Runtime: run it on the emulator, edit it, break it on purpose and watch the runtime (and your coding agent) report the problem.

What it does:

- Pull the chair to turn it.
- Choose one of five fabrics: the chair changes its cloth, the room its colour and the shop its price.
- Choose the legs and the number of chairs, then reserve them for a day and a time in the showroom.

The look is claymorphism: every part is a rounded lump with an inner light and an inner shadow. It is all drawn with React Native's own `boxShadow` and gradients, without pictures and without native modules, whose build paths can pass Windows' 260-character limit in deep folders. Shop, chair and prices are made up; nothing is ordered or paid.

## Run it

In VS Code with the **Toolchain Universal Mobile Runtime** extension (the workspace recommends it):

1. Open this folder (`sample-app/Maison-Vale-React_Native`).
2. Run **Toolchain Universal Mobile Runtime: Run on Emulator** from the Command Palette, or click **Mobile** in the status bar (bottom left) for all actions. The first time it asks to trust the folder, because building runs the project's own scripts.
3. The phone appears in the **Mobile Preview** panel. Save a file and the app updates: Metro applies saved TypeScript with Fast Refresh in about a second.
4. Build errors and crashes appear in VS Code's **Problems** panel with file and line.
5. **Toolchain Universal Mobile Runtime: Connect Copilot** gives VS Code's agent mode the runtime's tools.

From a terminal instead:

```powershell
tumr trust .
tumr run
```

## Tests

`__tests__/shop.test.ts` covers prices, opening days and colours (`npm test`, or `tumr test .`).

| File | What is in it |
|---|---|
| `src/shop.ts` | Fabrics, legs, prices, opening days |
| `src/clay.tsx` | The clay: raised, pressed in, and keys that give way |
| `src/Chair.tsx` | The chair and its cloth |
| `App.tsx` | The screen and the reservation |

The first run installs the JavaScript dependencies (`npm install`, a few hundred MB in `node_modules`).

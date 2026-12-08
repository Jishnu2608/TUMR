# Calculator — web app in the device's Chrome

The same calculator as the app samples, as a plain web page (HTML, CSS, JavaScript modules, no
dependencies). The Toolchain Universal Mobile Runtime starts its dev server (`npm run dev`, a
small Node server in `dev-server.mjs`) on your PC, makes it reachable from the emulator or phone
with `adb reverse`, and opens it in the device's **Chrome**. You see it in TUMR's phone preview,
never in a desktop browser.

## Run it

```powershell
tumr trust .
tumr run
```

On a USB phone: `tumr run --device <id>` (ids from `tumr device list`).

Save a file and the page reloads on the device. JavaScript errors, `console.error` calls and
failed requests appear in `tumr problems` with file and line.

The rules live in `calculator.js`; the page wiring is `app.js`.

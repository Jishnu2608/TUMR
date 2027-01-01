# Web apps on the emulator or your phone

Toolchain Universal Mobile Runtime can show a web app the way a phone user sees it: in **Chrome
on the emulator or on your phone**, inside TUMR's phone preview. It never opens a desktop
browser.

What it runs:

| Project | How it is served |
|---|---|
| Vite, Next.js, Create React App, Astro, Nuxt, Angular, SvelteKit, Parcel, webpack-dev-server | The project's own `dev` script (`start` when there is no `dev`), with the port set |
| Any other Node project with a `dev` or `start` script | That script; the port comes from `PORT` or from the URL it prints |
| A plain folder with an `index.html` (no `package.json`) | TUMR's built-in static file server |

Python web apps (Flask, Django) are not supported yet.

## Run one

```powershell
tumr trust .
tumr run
```

On a USB phone: `tumr run --device <id>` (ids from `tumr device list`). Your coding agent can do
the same with the `run_project` tool.

What happens:

1. Dependencies are installed when `node_modules` is missing (`npm install`, or pnpm, yarn or
   bun from the lockfile).
2. The dev server starts on your PC on `127.0.0.1` only (port 8200 to 8299). Your network does
   not see it.
3. `adb reverse` lets the device open `http://localhost:<port>/`.
4. Chrome opens the page in one tab, reused on every run.

Try it with the sample: `sample-app/Pois-Web` (Pois, a small magazine, no dependencies).

## Saved files

- Frameworks with their own hot reload (Vite, Next.js and the others in the table) update the
  page themselves.
- Other projects and plain folders: TUMR reloads the page in Chrome after each saved file.
- A changed `package.json` restarts the dev server.
- `tumr reload restart` reloads the page; `tumr reload full` restarts the dev server.

## Problems

TUMR watches the run's page through Chrome DevTools over adb and turns what goes wrong into
problems (`tumr problems`, the Problems panel in VS Code, and your agent's `runtime_status`):

| Problem | Category |
|---|---|
| Uncaught JavaScript errors and rejected promises | runtime |
| `console.error` calls | runtime |
| Requests that fail or answer 400 or more (except `favicon.ico`) | network |
| Errors the dev server prints (for example a compile error) | build |

Each one carries the file and line in your project when it can be found: through the dev
server's source maps (Vite, webpack, Next.js), or directly for files served as they are. Other
`console` output goes to `tumr logs`.

## Your phone's Chrome is yours

On a phone, Chrome is your own browser, with your tabs and accounts. TUMR keeps to the run's tab:

- It watches only the tab it opened, and closes that tab when the run stops.
- Agents get a screenshot or the UI tree only while that tab is the one on screen. Another tab,
  Chrome's own screens or another app in front, and the agent is told to ask you to switch back.
- DevTools is reached through TUMR's own adb connection. No port is opened on your PC for it.
- Nothing on the phone is changed: no settings, no installs.

Chrome must be installed on the phone (it is on almost all Android phones).

## Emulator notes

- TUMR's emulator image (Google APIs) includes Chrome. On the emulator only, TUMR skips Chrome's
  first-run screens. It removes that setting again when the run stops.
- Chrome may still ask once about notifications on a new emulator. Answer it in the preview.
- Right after a cold boot the emulator can be busy for a minute or two. If Android says "System UI
  isn't responding", TUMR answers it for you.

## Limits

- Chrome on Android only. No other browsers, and no desktop preview.
- Source maps are read from the dev server. Maps on other hosts (a CDN) are not fetched.
- One web app at a time, like apps.

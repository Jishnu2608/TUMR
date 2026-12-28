# Pois — a magazine as a web app in the device's Chrome

A small magazine about dots ("pois" is French for polka dots), as a plain web page: HTML, CSS, JavaScript modules, no dependencies. The Toolchain Universal Mobile Runtime starts its dev server (`npm run dev`, a small Node server in `dev-server.mjs`) on your PC, makes it reachable from the emulator or phone with `adb reverse`, and opens it in the device's **Chrome**. You see it in TUMR's phone preview, never in a desktop browser.

What it does:

- A bento grid: every tile has its own size. Six lead to a story, one is a field of dots that grows under your finger.
- The picture of a tile flows into the story when you open it.
- In a story: larger and smaller text, how far you have read, the next story, Save, and Like or Dislike.
- Day and night paper. What you saved and chose stays in the browser.

## Run it

```powershell
tumr trust .
tumr run
```

On a USB phone: `tumr run --device <id>` (ids from `tumr device list`).

Save a file and the page reloads on the device. JavaScript errors, `console.error` calls and failed requests appear in `tumr problems` with file and line.

| File | What is in it |
|---|---|
| `stories.js` | The issue |
| `app.js` | The grid and the reading view |
| `dots.js` | The dots to touch, and the drawn poppy field |
| `style.css` | How it looks |

`test/stories.test.mjs` checks the issue (`npm test`).

## Pictures and typeface

The photographs are free for everybody, as stated on Wikimedia Commons on 28 and 29 December 2026; they were made smaller.

| Picture | By | Licence |
|---|---|---|
| [Raindrops, out of focus](https://commons.wikimedia.org/wiki/File:Bokeh_raindrops_on_a_window_1.jpg) | W.carter | CC0 |
| [Moon behind a Joshua tree](https://commons.wikimedia.org/wiki/File:Supermoon_rising_over_Queen_Valley_(20680082663).jpg) | Brad Sutton, National Park Service | Public domain |
| [Dandelion clock](https://commons.wikimedia.org/wiki/File:Bloomed_dandelion_against_clear_blue_sky.jpg) | Nightgane | CC0 |
| [Orange grove, a postcard](https://commons.wikimedia.org/wiki/File:Golden_oranges_and_snow_on_Old_Baldy,_California_(63825).jpg), its edges cut off | Tichnor Brothers | Public domain |
| [Ladybird](https://commons.wikimedia.org/wiki/File:Ladybird_(18217016929).jpg) | Rob Mitchell | CC0 |

The headlines are set in [Bodoni Moda](https://github.com/indestructible-type/Bodoni), SIL Open Font License 1.1 (`fonts/OFL.txt`). The authors named in the stories are made up.

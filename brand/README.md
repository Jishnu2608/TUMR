# Brand: the TUMR logo

The logo (owner, 2026-12-26): a phone, half real and half pixels, with a pointer of its own made of
steps, and the toothed TUMR lettering. The phone's line, the pixels and the pointer sit on one grid.
Show it as it is: no other colours, proportions or effects.

| File | Use |
|---|---|
| `logo.svg`, `logo-dark.svg` | The long logo, on light and on dark grounds: website header and footer (inlined in `webapp/frontend/components/site/Wordmark.tsx`), desktop window, README, share picture |
| `logo.png`, `logo-dark.png` | The same, 1266 x 352 px, transparent: installer pictures, Store poster |
| `logo-mate.svg`, `logo-mate-dark.svg` | The long logo of TUMR Mate, "MATE" in the pointer's blue: heading of Mate's list (`apps/tumr-mate/android/app/src/main/res/drawable/logo_mate.xml`, drawn by hand from it) |
| `symbol.svg`, `symbol-dark.svg` | The symbol alone, 32 px and larger |
| `symbol-small.svg`, `symbol-small-dark.svg` | A simpler drawing for 16 to 24 px: the preview's tab in VS Code (`apps/vscode/media/tab-*.svg`) |
| `app-icon.svg` | The app icon: the symbol in its own colours on a Porcelain tile. For places with one fixed icon: Start menu, shortcuts, a pinned taskbar button, installer, plugins, stores |
| `app-icon-small.svg`, `app-icon-20.svg`, `app-icon-24.svg`, `app-icon-32.svg` | The app icon at 16, 20, 24 and 32 px, on whole pixels |
| `symbol-16.svg`, `-20`, `-24`, `-32`, `-40` | The symbol without a tile at these sizes, on whole pixels, for places that follow the dark and light theme: window heading, taskbar, Alt+Tab (`apps/desktop/icons/window-*.ico`) and the Microsoft Store package (`packaging/msix/icons`). The script makes the version for dark grounds; larger sizes come from `symbol.svg` |
| `favicon.svg` | The browser tab (`webapp/frontend/app/icon.svg`); follows the theme by itself. Browsers without SVG icons get `favicon.ico` with the tile |
| `app-icon-1024.png` | Agent plugin icons (`plugins/*/assets/icon.png`), the `.mcpb` bundle, the Microsoft Store package and pictures |
| `app-icon-512.png` | For the VS Code Marketplace and Open VSX; the ground outside the rounded corners is transparent |
| `app-icon-128.png` | For store profiles that ask for a small picture |

Colours: Ink `#20252B`, Porcelain `#F2F0EA`, Signal Blue `#4263EB`, and on dark grounds its light
tint `#6A86F2`.

The full name, Toolchain Universal Mobile Runtime, stays in texts, window titles, the Start menu and
the install folder; next to the symbol stands the lettering.

## After a change to a master

1. `python scripts/brand-images.py` draws every PNG and ICO above, the plugin icons, the website's
   `favicon.ico`, `icon.svg` and `apple-icon.png`, the Store package's icons, `window-dark.ico` and `window-light.ico`,
   and `apps/desktop/icons/icon.ico` (16, 20, 24 and
   32 px from their own drawings; 40, 48, 64, 128 and 256 px from the app icon).
2. `python scripts/installer-images.py` draws the installer's `sidebar.bmp` and `header.bmp`.
3. `python store-listing/make-images.py` draws the Microsoft Store pictures (not in git).
4. By hand: the paths in `Wordmark.tsx`, TUMR Mate's `ic_launcher_foreground.xml` (its colours are
   `icon_*` in `values` and `values-night`) and
   `ic_notification.xml`, and the share picture (`webapp/frontend/design-system/share-image.html`).

# Orrin — a music player in Dart (Flutter)

A music player for Android written in **Dart with Flutter**, used to try the Toolchain Universal Mobile Runtime: run it on the emulator or on your phone, edit it, break it on purpose and watch the runtime (and your coding agent) report the problem.

What it does:

- Three records with printed sleeves, drawn in code. Swipe, or tap a spine below, and the whole player takes the colours of the cover.
- While a song plays, the record slides out of its sleeve and turns. At the end the next one begins.
- The waveform shows the real loudness of the recording. Pull it to move within the song.
- Keys like on a tape deck. The music pauses when you leave the app.

## Run it

In VS Code with the **Toolchain Universal Mobile Runtime** extension (the workspace recommends it):

1. Open this folder (`sample-app/Orrin-Flutter`).
2. Run **Toolchain Universal Mobile Runtime: Run on Emulator** from the Command Palette, or click **Mobile** in the status bar (bottom left) for all actions. The first time it asks to trust the folder, because building runs the project's own scripts.
3. The phone appears in the **Mobile Preview** panel. Save a file and the app updates: Flutter hot-reloads saved Dart files in about a second, and the song plays on.
4. Build errors and crashes appear in VS Code's **Problems** panel with file and line.
5. **Toolchain Universal Mobile Runtime: Connect Copilot** gives VS Code's agent mode the runtime's tools.

From a terminal instead:

```powershell
tumr trust .
tumr run
```

## Tests

`test/orrin_test.dart` covers the songs, the player and turning the page (`flutter test`, or `tumr test .`).

| File | What is in it |
|---|---|
| `lib/songs.dart` | The songs, their colours and waveforms |
| `lib/player.dart` | Playing, with `video_player`, which TUMR Mate has inside |
| `lib/covers.dart` | Sleeves and record |
| `lib/main.dart` | The screen |

## The music

All three recordings are free for everybody, public domain or CC0, as stated on the pages below on 28 December 2026. They were made evenly loud and converted to AAC.

| Song | Recording | Source |
|---|---|---|
| Maple Leaf Rag (Scott Joplin) | Piano roll played by the composer, 1916 | [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Maple_leaf_rag_-_played_by_Scott_Joplin_1916_V2.ogg) |
| Gymnopédie No. 1 (Erik Satie) | Robin Alciatore, from Musopen | [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Erik_Satie_-_gymnopedies_-_la_1_ere._lent_et_douloureux.ogg) |
| Technomania 101 | fupi, 2024, CC0 | [OpenGameArt](https://opengameart.org/content/technomania101-2000s-europop-electronic-dance-music) |

# Updating TUMR Mate

How TUMR Mate follows Expo, React Native and Flutter, and who checks it (MATE-048).

## What Mate carries

- The **newest two Expo SDKs**, one standard Mate each, with the React Native that Expo made them
  for (OD-9). `com.tumr.mate` always has the newest; `com.tumr.mate.sdkNN` has the one before it.
- **One Flutter**, the current stable version, in both.
- A React Native that no Expo SDK has yet waits for its SDK. `tumr run` opens such projects as
  their own app, and `tumr mate build` makes a Mate for the versions in `OWN_ENGINES`
  (`crates/tumr-core/src/mate_build.rs`).

## When

`python scripts/mate-versions.py` says what is due. GitHub runs it on the first day of each month
(workflow "Mate versions") and goes red when there is work; run it before every release of TUMR too.

| What came out | How often (2025 and 2026) | Mate follows |
|---|---|---|
| Expo SDK, beta | about five weeks before the SDK | Try it on a branch: does Mate build, do the samples open? Nothing is released |
| Expo SDK, stable | four in 2026: February, May, June, October | Within four weeks, as a new version of Mate |
| Flutter, stable (`3.50`, `3.53`) | every three months | Within four weeks |
| Flutter, last number (`3.50.4`) | about three a month | With the monthly look. A Flutter project opens only when it was built with exactly Mate's version. TUMR installs that one on a new PC; people with a Flutter of their own have the newest, so Mate must not stay behind |
| Patches of an Expo SDK or React Native | weekly and more often | With the monthly look, together in one update |
| A security fix in React Native, Hermes, Flutter's engine or a library of Mate | rare | Within one week, alone |

The Mate of the third newest SDK gets no more updates. It stays on the phones that have it and goes
on opening its projects; its file stays on GitHub Releases.

## Steps for a new Expo SDK

1. **Move the older one.** The versions of `package.json`, `android/gradle.properties`,
   `android/settings.gradle` and `android/build.gradle.kts` go into the folder of the older Mate,
   which gets the new number (`sdk57` becomes `sdk58`). Search the repository for the old name: the
   two workflows, `.github/actions/mate-setup`, `.gitignore` and `scripts/mate-versions.py` name it.
2. **Set the new versions** in `package.json` with `npx expo install --fix`, then `npm install`.
   React Native, Reanimated and Worklets come from Expo's list, never newer.
3. **Native parts without an own build** are written out in `android/app/src/main/cpp/CMakeLists.txt`
   and `OnLoad.cpp`: compare them with each library's own files.
4. **`crates/tumr-mate/data/standard.json`** and `crates/tumr-create/src/creators/mod.rs` get the same
   versions; `SDK_OF` and `OWN_ENGINES` in `mate_build.rs` get the new line. Tests compare them.
5. **Licences:** the build stops at a library that `notices/notices.json` does not know. Read its
   licence, then add it.
6. **`python scripts/mate-warm-classes.py`** with a project open, for a quick first opening.
7. Raise `versionCode` and `versionName`.

For Flutter: `mateFlutter` and `mateFlutterEngine` in both `gradle.properties`, `flutter` in
`standard.json`, `MATE_FLUTTER` in `crates/tumr-installer/src/catalog.rs` (the Flutter that TUMR
installs for a project that pins none), and `node flutter/get.mjs` after a look at `flutter/plugins.json`.

For patches: `npx expo install --fix` in both folders, then steps 4 to 7 where something changed.

## Who tests, and what

| Step | Who | Passes when |
|---|---|---|
| Both Mates build, unit tests, licences | GitHub, workflow "TUMR Mate CI", on each push | Green |
| Emulator | Whoever makes the update (today the coding agent) | The list below, on both Mates |
| Phone | The owner, with a real phone | The list below, on the Mate that changed most |
| Release | The owner publishes the draft of "Mate release" | Only after the two rows above |

The list, with a project from `tumr create` and a sample of each kind:

1. The old Mate is updated in place: its projects and what they saved are still there.
2. React Native, Expo, Flutter, web, Kotlin and Java open, and a saved change shows.
3. An error and a crash arrive in TUMR; the repaired project goes on.
4. `tumr mate check` says "Ready" for each new project.
5. A project of the other Expo SDK opens in the other Mate.
6. A custom Mate builds and opens its project.
7. The file is under 150 MB per phone type, and opening is not slower than before.

A failure in 1, 2 or 3 stops the release. Anything else goes on the list of known limits, or waits.

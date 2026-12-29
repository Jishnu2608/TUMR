# Supported versions

TUMR runs projects from about one year back to today. These versions were started, changed, broken
on purpose and repaired in TUMR, with file and line for each error:

<!-- versions: scripts/versions.py --pages -->
| Framework | Tested versions |
|---|---|
| Flutter | 3.38 to 3.50 |
| Expo SDK | 58 |
| React Native | 0.83 to 0.89 |
| Kotlin | 2.3 to 2.5 |
| Android Gradle Plugin | 8.13 to 9.5 |
| Gradle | 9.2 to 9.9 |
| Vite | 7 to 8 |

Last checked: 2026-12-29
<!-- /versions -->

- **Any other version:** TUMR runs it with the same steps. If something is different there, the problem
  list says what, and you can [report it](https://github.com/Jishnu2608/TUMR/issues).
- **Your project decides:** TUMR reads the versions from your project and installs the matching
  Android tools. It never changes them in your project.

TUMR Mate has versions of its own: see [TUMR Mate](tumr-mate.md#versions).

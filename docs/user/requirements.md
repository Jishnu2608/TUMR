# Requirements

## Your PC
| Item | Needed | Notes |
|---|---|---|
| Windows | Windows 11, x64 | Windows 10 is not supported. PCs with an Arm processor (such as Snapdragon) are not supported: the Android Emulator does not run on them, and TUMR says so instead of installing anything |
| Processor | Intel or AMD, 64-bit, with hardware virtualization | Any maker or generation that Windows 11 and the Android Emulator support; TUMR has no processor-specific code |
| CPU virtualization | VT-x / AMD-V **enabled in the firmware (BIOS/UEFI)** | Task Manager → Performance → CPU shows "Virtualization: Enabled". If disabled, turn it on in the firmware settings — software cannot |
| Windows Hypervisor Platform | On | The app can turn it on for you (administrator prompt + restart): `tumr admin enable-whpx` |
| RAM | 16 GB recommended, 8 GB minimum | With 8 GB use the `compact` profile and close other heavy apps |
| Disk | ~25 MB for the app; 8–15 GB for toolchains and one emulator image | You choose the folder (`[storage] toolchains_dir`); each extra emulator image is 2–4 GB |
| Network | Internet for the first setup and for dependency downloads (Gradle, pub, npm) | Proxies set in Windows are used; corporate TLS inspection works when its root certificate is in the Windows store |
| Long paths | Recommended | `tumr admin enable-long-paths` (administrator prompt) |
| Graphics | A graphics card with its current driver (built-in graphics is fine) | The emulator draws with the graphics card. Without a driver ("Microsoft Basic Display Adapter"), it uses software graphics, which works but is slower. `tumr doctor` lists your graphics adapters |

## Your phone (optional)
| Item | Needed | Notes |
|---|---|---|
| Android | Android 10 (API 29) or newer | Older phones are refused with a clear message; emulators are not affected |
| USB debugging | On (Settings → Developer options) | Accept "Allow USB debugging?" on the phone; `tumr device authorize <id>` shows the steps |
| Cable | A USB data cable | Many cables only charge; `tumr device doctor` tells you when Windows sees no phone |
| Windows driver | Usually installed by Windows | If Device Manager shows the phone with a warning sign, install the phone maker's USB driver |

Phones are chosen by their id (`tumr device list`, then `tumr run --device <id>` or `tumr device use <id>`) and shown in the live preview window with touch and keyboard. See [Your phone over USB](phones.md). Tested on a OnePlus 15 (Android 17) and a Xiaomi 12 Pro (Android 15); [help test yours](phone-testing.md).

## What has been tested
TUMR is tested on an Intel Core Ultra (Lunar Lake) PC with Intel Arc graphics, and its setup on
GitHub's Windows machines (without the emulator). Other combinations (AMD processors, NVIDIA or
AMD Radeon graphics, laptops with two graphics chips) are expected to work the same way but have
not been tested yet. If something does not work on your PC, `tumr doctor` shows what TUMR found
(processor, graphics, virtualization, and the last emulator start checks); please include that
section when you report it.

## Graphics: what TUMR does on its own
- The emulator uses the graphics card. If the app's screen stays black, TUMR restarts the
  emulator; if it stays black, it switches to software graphics and says so in Problems.
- After a graphics driver update, the emulator starts fresh once instead of loading its saved
  state.
- You can choose the mode yourself: `tumr run --gpu host` (graphics card) or
  `tumr run --gpu swiftshader` (software). The choice is kept for later runs; to fix it
  permanently, set `gpu` under `[device]` in `%USERPROFILE%\.tumr\config.toml`.
- The preview window draws with WebGL2, or with a simpler 2D drawing when the PC has no WebGL2
  (for example over remote desktop).

## What the runtime installs for you (only what a project needs)
| Component | From | Used for |
|---|---|---|
| Eclipse Temurin JDK | adoptium.net | Gradle, Android tools |
| Android command-line tools, platform-tools, build-tools, platform, emulator, system image | Google (dl.google.com), via Android CLI | building and running Android apps |
| Flutter SDK | Google (storage.googleapis.com) | Flutter projects |
| Node.js | nodejs.org | React Native / Expo projects |

Every download comes from the official source over HTTPS and is checked against the publisher's checksum before it is used. Each licence is shown for you to accept first.

## What it never changes
Your system `PATH`, `JAVA_HOME`, `ANDROID_HOME`, existing JDKs or SDKs, or Android Studio. The runtime uses its own adb server port (5137), so Android Studio and your own `adb` (port 5037) keep working. It also does not modify your project's files.

## Not yet supported
macOS and Linux hosts, iOS, phones over Wi-Fi, phones on Windows on Arm PCs, more than one running session at a time.

# How we compare Android Studio and TUMR

**Version 1.4 (draft), 1 January 2027.** Written before the first measurement.

> **First campaign: Android Studio against TUMR, with the controls C1 and C2.** Genymotion (GM) is set aside until its licence question is settled ([section 8](#8-what-gets-published-and-what-this-cannot-show)). Its rules stay in this file, so that it can join later under the same conditions. Until then every "all three" below means the programs that take part.

Results go to `benchmarks.md`. This file holds the rules only, no results.

---

## 1. In one minute

We answer two questions:

1. **What is each program?** Technology, architecture, features, extensions, AI. (Part A)
2. **How does each program perform?** Start, screens, building, memory, processor, disk, power, graphics, phone over USB, reliability. (Part B)

We do **not** answer "which one is best". There is no total score and no winner, because the three are different kinds of programs:

| Program | What it is |
|---|---|
| **Android Studio** | A complete development environment (IDE) with an emulator |
| **Genymotion Desktop** | An Android emulator |
| **TUMR** | A runtime that builds, runs and shows apps beside another editor and an AI agent |

A program is never marked down for something it does not claim to do. That is written as "not offered", not as a loss.

> **Please know who measures.** The people who make TUMR wrote this method and run the tests, with the help of an AI that also works on TUMR. That is a conflict of interest. The rules in section 3 are there because of it, and every script and raw number is kept so that others can check us.

---

## 2. Who is compared

| Short | Subject | Version | Phone inside |
|---|---|---|---|
| **AS** | Android Studio | 2026.2.3 Patch 1, emulator 37.3.10 | `Bench_API_36` |
| **GM** | Genymotion Desktop, free personal edition ([licence to be settled](#8-what-gets-published-and-what-this-cannot-show)) | 3.12.0 | `Genymotion Phone` |
| **TU** | TUMR | written down per round | Standard |
| **C1** | Control: Google's emulator and Gradle from the command line | emulator 37.3.10, as in AS | copy of `Bench_API_36` |
| **C2** | The same control | emulator 37.2.13, as in TU | copy of `Bench_API_36` |

**Why the controls?** AS and TU both use Google's emulator. C1 and C2 show what that emulator does alone. The rest is what the program around it adds or costs.

**The phones are set alike:**

| | AS, C1, C2 | TU | GM |
|---|---|---|---|
| Android | 16 | 16 | **15** (16 is not in the free edition) |
| Screen | 1080 × 2400, 420 dpi | the same | 1080 × 2400, **409 dpi** |
| Processors, memory | 4, 4 GB | the same | the same |
| Graphics | graphics card | graphics card | its own engine |

What is **bold** differs and is repeated beside every result it can affect.

**Two settings, never mixed in one table**

- **Matched:** the phones as above. This is the main comparison.
- **As shipped:** each program with its own defaults. Only for the tests marked "shipped", because that is what a new user gets.

---

## 3. Rules that keep it fair

1. **Method first.** This file is finished before the first real run. A later change gets a new version number and a reason in section 9. Results made with different versions are not compared.
2. **Same for all.** Same PC, same app, same number of runs, same limits, same way of counting.
3. **Outside stopwatch.** A time never comes from the program's own message. One script watches from the outside, in the same way for all.
4. **Mixed order.** The programs take turns in blocks, in random order, so that a warm PC or a busy hour does not favour one.
5. **Nothing disappears.** Failed, slow and strange runs stay in the data. A run may be repeated only if something outside the test broke it (for example a Windows update), and the report says so.
6. **Everyone gets help.** If a program looks bad, we first check its official guide for a wrong setting of ours. That goes for all three, not only for TUMR.
7. **No special treatment.** No program gets an exception in the virus scanner, a higher priority set by us, or code that recognises the benchmark.
8. **Weak spots count.** The report has a section "Where each one is slower or lacks something", with entries for all three, TUMR included.
9. **Pilot numbers are thrown away.** They only test the method.
10. **Careful words.** A difference counts only if it passes section 6. Otherwise we write "no clear difference".

### Running TUMR more than once

Android Studio and Genymotion are finished programs and are measured in **one campaign**. TUMR is still being built, so faults we find may be fixed and measured again. Without limits that would be unfair: whoever tries often enough gets a lucky result. Therefore:

| Rule | Why |
|---|---|
| **At most three TUMR rounds**, a number fixed now | "Until it wins" is not a measurement |
| Each round repeats **the whole TUMR suite**, not only the tests it lost | A fix may make something else slower |
| **Every round is published**, the first one too | Readers see what was fixed |
| Between rounds only changes that help real users | No tuning for the benchmark |
| **C1 and C2 run again with every round** | They show whether the PC is still the same |
| If a control moved by more than 5 %, the affected tests are repeated **for all programs**; the same holds when GM joins later | Otherwise old and new numbers do not belong together |

So Android Studio and Genymotion run once, unless the PC itself has changed.

---

## 4. Part A: what each program is

### Where the facts come from

Every fact carries a source, a date and one of these marks:

| Mark | Meaning |
|---|---|
| **Tested** | We did it ourselves in the measured version |
| **Documented** | The maker's own documentation says so |
| **Plugin** | Possible with an extension; it is named |
| **Paid** | Only in a paid edition |
| **Not offered** | The documentation says so, or a search in it finds nothing |
| **Unknown** | Not public. We do not guess |

For Android Studio and Genymotion we use official documentation, release notes, published source code and what any user can see in the installed program. Nothing is decompiled. For TUMR we use its public repository, so that readers can check it equally well.

### The seven chapters

| | Chapter | Questions, the same for all three |
|---|---|---|
| **A1** | Technology | Languages, frameworks, user interface, emulator engine, graphics path, open or closed source |
| **A2** | Architecture | Which processes run, how they talk to each other, where data lies, what needs administrator rights. One diagram each, drawn in the same style |
| **A3** | Core features | The checklist below |
| **A4** | What it supports | Operating systems, Android versions, frameworks, processor types, real phones over USB and Wi-Fi, foldables, tablets, watches, TVs, cars |
| **A5** | Extensions | Plugin system, number of plugins, public interfaces, command line, use on build servers |
| **A6** | AI | Built-in assistant, outside agents, MCP server or client, skills, instruction files such as `AGENTS.md`, what an agent can see and do, which permissions it asks for, whether it needs an account or money |
| **A7** | Conditions | Price, licence, account, data sent to the maker, updates, languages, accessibility, documentation |

### How the feature checklist is made

A list written by one maker favours that maker. So the list is **the union of what all three advertise**: we take every feature from the official feature pages of each program, merge doubles, and ask all three about each one. It covers these areas:

| Area | Examples |
|---|---|
| Write | Editor, code completion, refactoring, layout preview, templates |
| Build | Gradle, variants, signing, bundles, build analysis |
| Run | Emulator, saved states, several devices at once, live changes, web apps |
| Simulate | GPS, sensors, battery, network, camera, calls, fingerprint, folding, rotation |
| Inspect | Debugger, profilers, layout inspector, database, network, logs, crash reports |
| Test | Unit tests, tests on a device, recording, screenshots, test on many devices |
| Automate | Command line, interface for scripts, build servers, cloud devices |
| Agents | Tools, skills, screen reading, input, returned errors, approvals |

The areas are counted separately, never added up: 40 small features are not "better" than 10 big ones.

---

## 5. Part B: the numbers

### The tools

| Tool | Made by | Used for |
|---|---|---|
| [hyperfine](https://github.com/sharkdp/hyperfine) | Open source | Timing whole commands |
| [gradle-profiler](https://github.com/gradle/gradle-profiler) | Gradle | Builds, project sync in Android Studio |
| [Macrobenchmark](https://developer.android.com/topic/performance/benchmarking/macrobenchmark-overview) | Google | App start and smoothness inside Android |
| [PresentMon](https://github.com/GameTechDev/PresentMon) | Intel | Pictures per second on the PC screen |
| Windows performance counters, [Windows Performance Recorder](https://learn.microsoft.com/windows-hardware/test/wpt/windows-performance-recorder) | Microsoft | Processor, memory, disk, graphics, energy |
| [DiskSpd](https://github.com/microsoft/diskspd) | Microsoft | Is the PC's disk the same in every round? |
| [Geekbench 6](https://www.geekbench.com/), free edition | Primate Labs | Processor speed inside Android |
| [3DMark Wild Life Unlimited](https://benchmarks.ul.com/3dmark-android) | UL | Graphics speed inside Android |
| [PCMark Storage 2.0](https://benchmarks.ul.com/pcmark-android) | UL | Disk speed inside Android |
| [7-Zip](https://www.7-zip.org/), its built-in benchmark (`7z b`) | Open source | Keeps a fixed number of processors busy. Only as load, its own numbers are not used |
| [scrcpy](https://github.com/Genymobile/scrcpy) | Genymobile | Neutral comparison for a phone's screen over USB |

Where no industry tool exists we say so and publish our script. That is so for B9 (reliability) and parts of B2 and B8.

### The test apps

- **Now in Android** by Google: large, Kotlin, open source, not ours. Fixed to commit `2982e63c`.
- **Halden**: small, Kotlin, one of our own samples. Shown separately.

Every program gets the same APK file wherever a test does not build it itself.

### The tests

"Runs" is the number per program. The pilot may raise it, never lower it.

#### B1. First steps (shipped)

| Test | From | To | Runs |
|---|---|---|---|
| Download and disk | Official installer | Bytes of the installer; bytes on disk after setup and with one phone | 1 |
| From nothing to an app | Start of the installer | Test app visible | 1, by hand, filmed |

One run cannot show scatter, so B1 is described, not ranked.

#### B2. Starting

| Test | From | To | Runs |
|---|---|---|---|
| Program | Start of the program | Its window reacts to input | 10 |
| Phone, cold | Start command | `sys.boot_completed`, and separately: an app is drawn | 10 |
| Phone, from a saved state | Start command | An app is drawn | 10 |
| Phone, very first time | Start command on a new phone | An app is drawn | 3 |
| Phone wanted again | Start command, 3 minutes after a normal stop | An app is drawn | 10 |
| Phone, stop | Stop command | Two times: the command is done; its last process is gone | 10 |

"Wanted again" shows what each program does with a phone that was stopped a moment ago. TUMR lets it sleep for 15 minutes and keeps its memory; the report says so beside the time, with the memory. An emulator that is simply left open is there at once in every program. All other stops end the phone for good (TUMR: `--now`).

The starts and the stop are measured twice: for a phone that is stopped some seconds after its app opened, and for one that was used for two minutes. Both are reported.

"Drawn" means: the picture taken through `adb` shows the app's content. The same check for all.

#### B3. Screen load inside Android

The same APK on each phone, with Macrobenchmark:

| Test | Value | Runs |
|---|---|---|
| App start: cold, warm, hot | Time to first picture (`timeToInitialDisplay`) and to full content (`timeToFullDisplay`) | 15 each |
| Scrolling a long list | Time per picture (`frameDurationCpu`) and missed deadlines (`frameOverrun`), P50, P90, P95, P99 | 15 |

Google itself notes that an emulator does not stand for a real phone. We use these values only to compare emulators with each other.

#### B4. The phone's picture on the PC

| Test | Tool | Runs |
|---|---|---|
| Pictures per second in the program's window while the same list scrolls: average, slowest 1 % | PresentMon | 10 × 30 s |
| Click in the window until the picture changes | 240 pictures/s camera, 20 clicks | 1 series |

#### B5. Building and changing

| Test | Tool | Runs |
|---|---|---|
| Clean build; build without a change; small, large, Compose and resource change | gradle-profiler | 6 warm-ups, 10 measured |
| Project sync in Android Studio | gradle-profiler | the same |
| Save a file until the change is visible | Script, picture through `adb` | 10 |
| Save an error until file and line are shown | Script, or by hand | 10 |

Android Studio's **Run**, **Apply Changes** and **Live Edit** need real clicks. A person does them 10 times, a script takes the time. GM does not build apps: "not offered".

#### B6. A real phone over USB

One real phone, one cable, the same port, the screen always on.

| Test | From | To | Runs |
|---|---|---|---|
| Phone appears | Cable in | Listed and ready | 10 |
| Install and open | Same APK | App is drawn | 10 |
| Screen on the PC, start | Command or click | First picture | 10 |
| Screen on the PC, smoothness | Same list scrolls | Pictures per second, slowest 1 % | 10 × 30 s |
| Screen on the PC, delay | Running clock on the phone | The same time on the PC, filmed together at 240 pictures/s | 20 readings |
| Load on the PC | While the screen is shown | Processor, memory, energy | 10 × 60 s |

AS uses its Running Devices window, TU its phone window, scrcpy is the neutral third. Whether GM shows a real phone is settled in Part A; if not: "not offered". The phone's owner is present, and only the test app is shown.

#### B7. What it takes from the PC

Measured in five situations, 10 times each: **program idle** (5 min), **phone idle** (5 min), **app scrolling** (60 s), **building**, **after closing** (what is left behind?).

| Value | Source | How it is counted |
|---|---|---|
| **Memory** | How much the PC's free memory falls; beside it `Process V2`, private working set | The first is the value compared. The sum over the program's processes misses a phone's memory that lies in a file, which is so for Android Studio and the controls |
| **Processor** | `Processor time` | Seconds of processor time, and share of the whole PC |
| **Graphics card** | `GPU Engine`, `GPU Process Memory` | Use and memory |
| **Disk** | `IO Read/Write Bytes` | Bytes read and written per start, stop and build |
| **Energy** | `Energy Meter`, processor package | Joules for the task, and watts when idle, minus the PC's own idle value |

- The list of processes per program is written down before the campaign. The PC's total serves as a check: if both disagree by more than 10 %, we look for a missing process.
- The energy counter covers the processor package (cores, graphics, controllers), not the display or the whole laptop. The pilot checks that it reacts sensibly. A one-hour run on battery cross-checks it.

#### B8. Speed and acceleration inside the phone

| Test | Tool | Runs |
|---|---|---|
| Processor, one core and all cores | Geekbench 6, started by hand | 5 |
| Graphics, not tied to the window | 3DMark Wild Life Unlimited, started by hand | 5 |
| Disk | PCMark Storage 2.0, started by hand | 5 |
| Is acceleration really on? | Processor: which hypervisor. Graphics: which OpenGL ES and Vulkan driver. Video: hardware or software | once per version |

If an app does not run on a phone, that is reported and not replaced by another one afterwards.

#### B9. Reliability

| Test | Counted | Runs |
|---|---|---|
| Quiet PC: start, open the app, stop | Failed start, black picture, app does not open, "isn't responding", hang over 5 min | 30 |
| Busy PC: the same with 6 of 8 processors loaded | The same | 30 |
| One hour of use | Crashes, memory at the start and at the end | 1 |

If a program repairs itself, for example by restarting the phone, we write down **both**: the fault and the repair, with its time. A repaired fault is still a fault.

#### B10. For AI agents

Answers of an AI model change from run to run, so we do not measure "how clever" an agent is. We measure what the program gives it, through its official way for agents:

| Test | Value | Runs |
|---|---|---|
| Take a screenshot, read the screen's elements, tap, read the last error | Time until the answer, size of the answer | 20 each |
| One fixed task: "open this screen and report the error" | Possible or not, number of steps | 3 |

What a program has no official way for is "not offered".

---

## 6. How the numbers are judged

| Question | Answer |
|---|---|
| Which value is shown? | The **median**, with P25, P75, smallest, largest and every single run in the raw data |
| How sure is it? | A **95 % confidence interval**, from 10,000 random resamplings (bootstrap) |
| When is there a difference? | When the interval of the ratio of two medians leaves out 1 **and** the difference is at least 5 % |
| And otherwise? | "No clear difference" |
| Strange values? | They stay. The report marks them |
| Failures? | A rate with its interval (Wilson). **0 failures in 30 runs does not mean "never"**: the true rate can still be up to about 11 % |
| Many tests at once? | With so many tests some differences appear by chance. So we never pick a single one as the headline |

The idea to report intervals and to repeat most where values scatter most follows Kalibera and Jones, [*Rigorous Benchmarking in Reasonable Time*](https://kar.kent.ac.uk/33611/). Openness and repeatability follow the spirit of the [SPEC run rules](https://www.spec.org/cpu2017/docs/runrules.html). The areas we look at are close to the quality model of [ISO/IEC 25010](https://www.iso.org/standard/78176.html). These are our models. **None of these organisations has checked or certified this benchmark.**

---

## 7. How a test day goes

**The PC:** the owner's laptop with an Intel Core Ultra 7 258V, 8 processors, 32 GB, Intel Arc 140V, Windows 11. Exact versions of Windows, drivers and firmware are saved by the script at every start.

**Before the start**

- [ ] On mains power, charged, same power mode, lid open, display brightness fixed
- [ ] Restarted, then 10 minutes of rest
- [ ] Chrome and everything else closed, **the Claude app too**: a script runs the tests alone
- [ ] Windows Update paused, no virus scan running; the virus scanner itself stays on
- [ ] Only the program whose turn it is may run, and its leftovers are gone before the next one
- [ ] Network connected, but nothing is downloaded during a measurement

**The script refuses to start** if the PC is not at rest (under 5 % processor use for 60 s), too little disk is free, or a program of another subject runs. Between two runs it waits until the PC is calm and cool again, at most 5 minutes, and saves the temperature or speed limit Windows reports.

**After each block** it saves raw data, versions and a log. Nothing is typed in by hand except the tests marked "by hand".

**A second PC,** weaker than this one, repeats B2, B5, B7 and B9 if we can get one. Without it, the report says: these numbers hold for one laptop.

---

## 8. What gets published, and what this cannot show

**In `benchmarks.md`:** Part A with sources; Part B with tables, intervals and all TUMR rounds; where each program is slower or lacks something; versions; every deviation from this method; how to repeat it.

**To settle before Genymotion is measured at all**

Genymotion's free edition is for personal use only. Its [terms](https://www.genymotion.com/legal-terms-and-conditions/) (section 2.5, read on 1 January 2027) also exclude use that might materially benefit professional purposes. A comparison made by the makers of TUMR may fall under that. So one of these comes first:

1. Genymobile is asked and says yes, in writing, or
2. a paid licence is used whose terms allow it, or
3. GM appears only in Part A, from its public documentation, and is left out of Part B.

**To settle before anything goes public**

- The free 3DMark and PCMark apps are for non-commercial use, and Geekbench has terms of its own. They are read for this case first; a test whose terms do not fit is left out for all.
- The makers of Android Studio and Genymotion could be offered the results before publication. That is good practice, not a duty.
- Nothing is published without the owner's yes.

**Limits we already know**

- One laptop with Intel graphics. Other PCs may give other results.
- Genymotion runs Android 15 and the free edition; the paid one may offer more.
- By-hand tests depend on a person's reaction. We film them and count pictures instead of pressing a stopwatch.
- Programs change. The results hold for the versions named here.

---

## 9. Changes to this method

| Version | Date | What and why |
|---|---|---|
| 1.0 draft | 1 January 2027 | First version, before any measurement |
| 1.1 draft | 1 January 2027 | Genymotion set aside, first campaign with Android Studio and TUMR. No measurement had been made |
| 1.2 draft | 1 January 2027 | 7-Zip instead of stress-ng for the load: stress-ng needs a Linux layer in Windows, which could change how the emulators run. No measurement had been made. Final after the owner has read it and the pilot has tested it |
| 1.3 draft | 1 January 2027 | After a short trial of the scripts (8 starts, numbers thrown away). Memory: the private sum left out most of the controls' phone memory. Starts and stop: also after two minutes of use, because a stop after seconds is rare in real work; the case with seconds stays in the report, TUMR was slower there. Stop: two times, because TUMR was changed to answer before its process ends |
| 1.4 draft | 1 January 2027 | New test "wanted again", because TUMR now lets a stopped phone sleep. It is a test of its own, so that a sleeping phone never counts as a start from a saved state. A phone counts as gone only after it stayed away for 6 s, because TUMR now starts it once more to try out what it saved. Before any real run |

---

## 10. Small dictionary

| Word | Meaning |
|---|---|
| **Median** | The middle value when all runs are sorted. One very slow run hardly changes it |
| **P90** | 90 % of the runs were at least this good |
| **Confidence interval** | The range in which the true value very probably lies |
| **Cold, warm, hot start** | Nothing prepared; partly prepared; still in memory |
| **Control** | A neutral run that shows whether the PC or the engine has changed |
| **Private working set** | Memory that only this program uses right now |
| **Joule** | Energy. 1 watt for 1 second |
| **MCP** | A common way for AI agents to use other programs |

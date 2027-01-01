// Sample answers for UI development in a plain browser (shapes match the real Core API).
const licenceText =
  "(Sample licence text for UI development. The real app shows the publisher's full licence, fetched from the official source.)";

let accepted = false;
let approvalAnswered = false;
let slowSince = 0;
let slowDone = false;
let polls = 0;
let mockAngle = 180;
// `?runon=mate`: as if "TUMR Mate on my phone" was chosen in the setup
const startOn = typeof window === "undefined" ? null : new URLSearchParams(window.location.search).get("runon");
let mockRunOn: string | null = startOn === "mate" ? "phone" : startOn;
let mockMate = startOn === "mate";
const mockLoop: Record<string, any> = {}; // AG-01
/** `?fold=book|flip` makes the mock device a foldable. */
function mockFold(): string | null {
  const f = new URLSearchParams(window.location.search).get("fold");
  return f === "book" ? "fold" : f === "flip" ? "flip" : null;
}

const mockGone = new Set<string>();
const mockNames = new Map<string, string>();
/** Two rings, in a colour of its own for each project. */
/** Pictures for the guides show the samples' real icons: the page is given them (`name: base64`). */
const realIcons = (window as unknown as { __TUMR_ICONS__?: Record<string, string> }).__TUMR_ICONS__;
const mockIcon = (path: string): string => {
  const real = realIcons?.[path.split("\\").pop() ?? ""];
  if (real) return real;
  const c = document.createElement("canvas");
  c.width = c.height = 128;
  const g = c.getContext("2d")!;
  g.fillStyle = `hsl(${(path.length * 47) % 360} 45% 72%)`;
  g.fillRect(0, 0, 128, 128);
  g.lineWidth = 12;
  g.strokeStyle = "#1d2126";
  for (const r of [18, 40]) { g.beginPath(); g.arc(64, 64, r, 0, 7); g.stroke(); }
  return c.toDataURL().split(",")[1];
};
let mockTogether = new URLSearchParams(window.location.search).get("together") === "1";
let mockShelf: any[] = [
  { id: "p1", name: "OnePlus 15", form: "phone", model: "CPH0001", connected: true, device: "d-11", seen_unix: Date.now() / 1000 },
  { id: "p2", name: "Pixel Fold", form: "foldable", model: "PF1", connected: true, device: "d-12", seen_unix: Date.now() / 1000 },
  { id: "p3", name: "Galaxy Tab", form: "tablet", model: "SM-X", connected: false, device: null, seen_unix: Date.now() / 1000 - 7200 },
];

const plan = {
  profile: "android-native",
  items: [
    { component: "jdk", title: "Eclipse Temurin JDK", version: "17.0.21", action: { kind: "reuse", path: "D:\\TUMR\\jdks\\temurin-17.0.21_9" }, approx_download_bytes: 0, reason: "AGP 9.0.1 needs JDK 17+" },
    { component: "android-platform", title: "Android SDK Platform", package: "platforms/android-36", version: "36", action: { kind: "install" }, approx_download_bytes: 124780544, reason: "compileSdk = 36" },
    { component: "android-system-image", title: "Android system image (Google APIs, x86_64)", package: "system-images/android-36/google_apis/x86_64", version: "36", action: { kind: "install" }, approx_download_bytes: 2415919104, reason: "emulator image for API 36" },
  ],
  licences: [{ id: "android-sdk", title: "Android Software Development Kit License Agreement", url: "https://developer.android.com/studio/terms", requires_acceptance: true }],
  admin_actions: [],
  conflicts: [],
  notes: [],
  total_download_bytes: 2540699648,
  total_disk_bytes: 4710203392,
  disk_free_bytes: 290000000000,
  disk_ok: true,
};

const sampleProblems = [
  { fingerprint: "a1b2c3d4e5f60718", category: "build", origin: "app", severity: "error", source: "kotlin", message: "Unresolved reference 'spanTxt'.", file: "WorldTime.kt", line: 47, count: 2, seq: 1, first_seen_ms: 1, stack_frames: 0 },
  { fingerprint: "b1b2c3d4e5f60718", category: "crash", origin: "app", severity: "error", source: "logcat", message: "java.util.NoSuchElementException: Collection contains no element matching the predicate.", file: "MainActivity.kt", line: 106, count: 3, seq: 2, first_seen_ms: 2, stack_frames: 2 },
  { fingerprint: "c1b2c3d4e5f60718", category: "network", origin: "environment", severity: "error", source: "gradle", message: "Could not GET 'https://dl.google.com/dl/android/maven2/x.pom'. Received status code 502", count: 1, seq: 3, first_seen_ms: 3, stack_frames: 0 },
];

// CRT-E samples
const createFrameworks = [
  { id: "expo", name: "Expo", description: "React Native with Expo, TypeScript; runs in Expo Go without a native build", language: "typescript", creation_tools: ["node"], available: true },
  { id: "react-native", name: "React Native", description: "React Native (Community CLI), TypeScript, with the native Android project", language: "typescript", creation_tools: ["node"], available: true },
  { id: "flutter", name: "Flutter", description: "Flutter and Dart, with the Android platform project", language: "dart", creation_tools: ["flutter", "git"], available: true },
  { id: "kotlin", name: "Kotlin", description: "Native Android in Kotlin with Jetpack Compose", language: "kotlin", creation_tools: ["jdk", "android-cmdline-tools"], available: true },
  { id: "java", name: "Java", description: "Native Android in Java with XML layouts", language: "java", creation_tools: [], available: true },
];
let flutterInstalled = false;
let createJob: { req: any; polls: number; cancelled: boolean } | null = null;
let mockTrusted = [{ path: "D:\\Work\\my-app", trusted_unix: 1798700000, exists: true }, { path: "D:\\Work\\shop-app", trusted_unix: 1798300000, exists: true }, { path: "E:\\old\\first-try", trusted_unix: 1796000000, exists: false }];
let mockClients = [{ id: "c1", name: "Claude Code", scopes: ["observe", "interact", "control"], created_unix: 1798000000, grants: ["project:D:\\Work\\my-app", "device:switch"] }, { id: "c2", name: "Codex", scopes: ["observe", "interact", "control"], created_unix: 1798100000, grants: [] as string[] }];
let mockKey = "tumr";
let mockBroken = true;
let mockOff = false;
let mockResting = ["tumr_fold_api36"];
const mockToolsGone: string[] = [];
const query = (k: string) => new URLSearchParams(window.location.search).get(k) === "1";

function mockCreateCheck(r: any): any {
  const name = String(r.name ?? "").trim();
  if (!/^[A-Za-z][A-Za-z0-9 _-]{0,63}$/.test(name)) throw new Error("the project name must start with a letter (A–Z)");
  const pkg = r.package_id ?? `com.example.${name.toLowerCase().replace(/[^a-z0-9]/g, "")}`;
  if (r.package_id && !/^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)+$/.test(r.package_id)) throw new Error(`the package id may use letters, digits and '_' in each part ('${r.package_id}')`);
  const d = r.destination ?? {};
  const target = d.mode === "new-in" ? `${String(d.parent).replace(/[\\/]+$/, "")}\\${name}` : String(d.path ?? "");
  if (/full/i.test(target)) throw new Error(`${target} is not empty; choose an empty folder or a parent folder for a new one`);
  if (/^[^A-Za-z]|^[A-Za-z][^:]/.test(target)) throw new Error(`${target} is not an absolute path`);
  const warnings = target.length > 60 ? [`the project path is ${target.length} characters long; for the native C++ builds of React Native modules TUMR builds it through a short link of its own (Windows' 260-character limit); a short folder such as C:\\dev avoids that`] : [];
  return { target, creates_folder: d.mode === "new-in", package_id: pkg, warnings };
}

function mockCreateStatus(): any {
  const j = createJob!;
  j.polls += 1;
  const r = j.req;
  const fw = createFrameworks.find((f) => f.id === r.framework)!;
  const all = [
    ["check-tools", `the tools ${fw.name} needs are installed`],
    ["validate", "checking the project name and folder"],
    ["prepare", "preparing the folder"],
    ["scaffold", `creating the ${fw.name} project`],
    ["metadata", "writing .tumr\\project.json"],
    ["verify", "checking that TUMR recognises the project"],
    ["register", "adding the project to TUMR"],
  ].map(([stage, message]) => ({ stage, message }));
  const shown = Math.min(all.length, j.polls);
  const base = { id: "create-mock", framework: fw.id, name: r.name, progress: all.slice(0, shown), trusted: false, trust_needs_confirmation: false, started_unix: 0 };
  const check = mockCreateCheck(r);
  if (j.cancelled) return { ...base, state: "cancelled", error: { stage: "scaffold", message: "cancelled", cancelled: true, cleanup: `removed the folder it created (${check.target})` } };
  if (query("createfail") && shown >= 4) return { ...base, state: "failed", error: { stage: "scaffold", message: "create-expo-app failed (exit code 1). Last output:\nnpm error network request failed", cancelled: false, cleanup: `removed the folder it created (${check.target})` } };
  if (shown < all.length) return { ...base, state: "running" };
  const unexpected = query("unexpected");
  return {
    ...base,
    state: "done",
    trusted: !!r.trust && !unexpected,
    trust_needs_confirmation: !!r.trust && unexpected,
    result: { path: check.target, framework: fw.id, package_id: check.package_id, metadata: `${check.target}\\.tumr\\project.json`, confidence: fw.id === "expo" ? 90 : 100, warnings: check.warnings, unexpected: unexpected ? ["notes.txt", "scripts/"] : [], unexpected_count: unexpected ? 2 : 0 },
  };
}

export async function mockCall(method: string, _params: any): Promise<any> {
  await new Promise((r) => setTimeout(r, 250));
  switch (method) {
    case "env.scan":
      return {
        host: { windows_build: 26300, windows_11: true, ram_total_bytes: 17179869184, disk_free_bytes: 290000000000, long_paths_enabled: true, virtualization: { whpx: "usable", acceleration_available: true } },
        jdks: [{ home: "D:\\TUMR\\jdks\\temurin-17.0.21_9", major: 17, is_jdk: true, health: { state: "ok" } }],
        android_sdks: [{ root: "C:\\Users\\you\\AppData\\Local\\Android\\Sdk", packages: [1, 2, 3, 4, 5, 6] }],
        tools: [{ name: "node", version: "24.15.0" }, { name: "git", version: "2.52.0" }],
        conflicts: [],
        readiness: [
          { profile: "android-native", ready: true, missing: [] },
          { profile: "flutter-android", ready: false, missing: ["Flutter SDK"] },
          { profile: "react-native-android", ready: true, missing: [] },
          { profile: "expo-go", ready: true, missing: [] },
        ],
      };
    case "project.detect":
      return {
        detection: {
          root: "D:\\Work\\my-app",
          framework: "android-native",
          confidence: 90,
          evidence: [
            { file: "settings.gradle(.kts)", says: "Gradle build" },
            { file: "build scripts / version catalog", says: "uses the Android Gradle Plugin" },
            { file: "app/src/main/AndroidManifest.xml", says: "Android app module" },
          ],
          candidates: [],
        },
        trusted: false,
      };
    case "project.trust":
      if ((_params as any)?.trusted === false) mockTrusted = mockTrusted.filter((f) => f.path !== (_params as any).path);
      return { path: "D:\\Work\\my-app", trusted: true };
    case "install.prepare":
      return {
        plan,
        prepared: {
          steps: plan.items.filter((i) => i.action.kind === "install").map((i) => ({ ...i, licences: ["android-sdk-license"], kind: { type: "sdk-package", package: i.package } })),
          licences: [{ id: "android-sdk-license", title: "Android Software Development Kit License Agreement", url: "https://developer.android.com/studio/terms", text: licenceText, sha256: "ab", accepted }],
          android_sdk: "D:\\TUMR\\android-sdk",
        },
      };
    case "install.licence.accept":
      accepted = true;
      return { accepted: true };
    case "install.start":
      polls = 0;
      return { job_id: "mockjob", steps: 2 };
    case "install.status": {
      polls++;
      // `?installfail=1` ends the mock install with a failed download (AUD-P2-20)
      const fail = new URLSearchParams(window.location.search).get("installfail") === "1";
      const done = polls > 12;
      const img = 1_500_000_000;
      const failed = fail && polls > 6;
      if (done && !failed) flutterInstalled = true;
      return {
        id: "mockjob",
        state: failed ? "failed" : done ? "done" : "running",
        message: failed ? "Android system image: download stopped (connection reset)" : undefined,
        log: "D:\\TUMR\\logs\\install-mockjob.log",
        items: [
          { component: "android-platform", title: "Android SDK Platform", state: polls > 3 ? "done" : "installing", bytes_done: 0 },
          {
            component: "android-system-image",
            title: "Android system image (Google APIs, x86_64)",
            state: failed ? "failed" : done ? "done" : "downloading",
            bytes_done: Math.min(img, polls * 140_000_000),
            bytes_total: img,
            message: failed ? "connection reset after 840 MB; run setup again to resume" : undefined,
          },
        ],
      };
    }
    case "install.cancel":
      return { cancelling: true };
    case "components.list":
      // the sizes take their time, as on a real PC
      if ((_params as { sizes?: boolean } | undefined)?.sizes !== false) await new Promise((r) => setTimeout(r, 2500));
      return {
        components: [
          { id: "jdk/temurin@17.0.21+9", version: "17.0.21+9", ok: !(mockBroken && query("broken")), problem: mockBroken && query("broken") ? "java.exe does not start" : undefined, size_bytes: 317718528 },
          { id: "android/platforms/android-36", version: "2", ok: true, size_bytes: 105906176 },
          { id: "android/system-images/android-36/google_apis/x86_64", version: "7", ok: true, size_bytes: 2415919104 },
        ].filter((c) => !mockToolsGone.includes(c.id)),
        disk: { total_bytes: 6764573491, android_user_home_bytes: 11811160064, download_cache_bytes: 733930, temp_bytes: 0, logs_bytes: 0, staging_bytes: 0 },
        saved_states: [
          { avd: "tumr_standard_api36", bytes: 3199205376, unused_days: 0 },
          { avd: "tumr_fold_api36", bytes: 2290089984, unused_days: 33 },
          { avd: "tumr_flip_api36", bytes: 1766850560, unused_days: 35 },
        ],
        unused_after_days: 14,
        custom_mates: [{ id: "mate/58", name: "TUMR Mate 58 (custom)", projects: ["shop"], bytes: 780_000_000, unused_days: 3 }],
      };
    // TB-162; `?broken=1`: one tool needs a repair
    case "project.trusted":
      return { folders: mockTrusted };
    case "project.build":
      await new Promise((r) => setTimeout(r, 2500));
      if (query("buildfails")) return { status: "build_failed", error: "The build failed.", problems: [{ message: "Unresolved reference 'spanTxt'.", file: "WorldTime.kt", line: 47 }] };
      return (_params as any).release
        ? { status: "built", files: [{ file: "D:\\Work\\my-app\\app\\build\\outputs\\apk\\release\\app-release-unsigned.apk", bytes: 8912896, signed: "no" }, { file: "D:\\Work\\my-app\\app\\build\\outputs\\bundle\\release\\app-release.aab", bytes: 7340032, signed: "own" }], seconds: 61 }
        : { status: "built", apk: "D:\\Work\\my-app\\app\\build\\outputs\\apk\\debug\\app-debug.apk", bytes: 12582912, seconds: 9 };
    case "project.test":
      await new Promise((r) => setTimeout(r, 2000));
      return query("testsfail") ? { status: "failed", passed: 11, failed: 1, skipped: 0, seconds: 14, failures: [{ message: "expected 18:30 but was 19:30", file: "WorldTimeTest.kt", line: 22 }] } : { status: "passed", passed: 12, failed: 0, skipped: 0, seconds: 14, failures: [] };
    case "project.debug_key": {
      const print = (n: number, seed: number) => Array.from({ length: n }, (_, i) => ((i * 37 + seed) % 256).toString(16).padStart(2, "0").toUpperCase()).join(":");
      if ((_params as any).use_key) mockKey = (_params as any).use_key;
      return { uses: mockKey === "tumr" ? "default" : mockKey, keys: [{ id: "tumr", file: "D:\\TUMR\\debug.keystore", sha1: print(20, 11), sha256: print(32, 5) }, { id: "studio", file: "C:\\Users\\you\\.android\\debug.keystore", sha1: print(20, 90), sha256: print(32, 77) }], last_build: null };
    }
    case "auth.client.list":
      return mockClients;
    case "auth.client.grants":
      mockClients = mockClients.map((c) => (c.id === (_params as any).id ? { ...c, grants: (_params as any).grants } : c));
      return {};
    case "auth.client.revoke":
      mockClients = mockClients.filter((c) => c.id !== (_params as any).id);
      return { revoked: true };
    case "audit.list": {
      const at = Math.floor(Date.now() / 1000);
      const all = [["c1", "device.screenshot", null, 40], ["c1", "diagnostics.list", null, 55], ["c1", "project.run", "D:\\Work\\my-app", 180], ["c2", "project.test", "D:\\Work\\shop-app", 4000], ["c2", "device.input", "tap 540 1200", 4100]] as const;
      return { entries: all.filter(([c]) => !(_params as any)?.client || c === (_params as any).client).map(([client_id, action, detail, ago]) => ({ client_id, action, detail, at_unix: at - ago })) };
    }
    case "components.repair":
      mockBroken = false;
      return { removed: [{ id: "jdk/temurin@17.0.21+9", path: "", freed_bytes: 317718528 }] };
    case "components.remove":
      mockToolsGone.push((_params as any).id);
      return { id: (_params as any).id, path: "", freed_bytes: 105906176 };
    case "session.stop":
      mockOff = true;
      return { session: null };
    case "device.stop":
      if ((_params as any).now) mockResting = [];
      return { avd: "tumr_standard_api36", stopped: true, saving: true };
    case "app.restart":
    case "app.clear_data":
    case "app.uninstall":
      await new Promise((r) => setTimeout(r, 600));
      return {};
    case "components.clean":
      await new Promise((r) => setTimeout(r, 800));
      return { freed_bytes: 4057674474, saved_states: [] };
    case "admin.run":
      return { action: "enable-whpx", status: "already-on", message: "Windows Hypervisor Platform is on and usable" };
    case "project.run":
      // `?slow=1`: a start of 24 seconds, through its stages
      if (query("slow")) {
        slowSince = Date.now();
        await new Promise((r) => setTimeout(r, 24_000));
        slowSince = 0;
        slowDone = true;
      }
      if ((_params as any)?.route === "preview" && !(_params as any).accept_limits) {
        const custom = String((_params as any).path).includes("shop");
        return { status: "needs_choice", choice: custom
          ? { reason: "custom-mate", message: "TUMR Mate does not have all native parts of this project", reasons: [{ text: "This project uses parts that TUMR Mate does not have: react-native-webview 17.2.0", file: "package.json" }] }
          : { reason: "limits", message: "the project opens in TUMR Mate, but parts of it will not work there", reasons: [{ text: "Push messages do not arrive", file: "package.json", silent: true }] } };
      }
      if ((_params as any)?.route === "full" && !(_params as any).prebuild)
        return { status: "needs_choice", choice: { reason: "prebuild", own_app: true, message: "to run as its own app, this Expo project needs an android folder, which Expo's own tool can make", reasons: [{ text: "Expo's tool adds the folder and may change app.json and package.json (npx expo prebuild --platform android)" }, { text: "From then on TUMR always builds this project as its own app instead of opening it in Expo Go. To go back, delete the folder" }] } };
      await new Promise((r) => setTimeout(r, 1500));
      return { status: "running", package: "com.example.my_app", serial: "emulator-5554", adapter: "flutter", seconds: 41, watching: true, capabilities: { hot_reload: true, hot_restart: true } };
    case "preview.open":
      return { url: "", profile: mockFold() ?? "standard" };
    case "device.posture": {
      // `?fold=book|flip` shows a foldable in a plain browser (AUD-P1-40/44)
      const a = (_params as any)?.angle;
      if (typeof a === "number") mockAngle = a;
      const closed = mockAngle <= 30;
      const flip = mockFold() === "flip";
      const label = closed ? "Closed" : mockAngle >= 180 ? "Open (flat)" : mockAngle > 150 ? `Open ${mockAngle}°` : `Half open ${mockAngle}°`;
      return {
        serial: "emulator-5554", kind: flip ? "flip" : "book", angle: mockAngle, posture: closed ? "closed" : mockAngle > 150 ? "opened" : "half-opened",
        label, steps: [0, 30, 60, 90, 120, 180], device_state: closed ? "CLOSED" : "OPENED",
        cover: closed ? (flip ? { x: 0, y: 756, width: 1080, height: 1124, label: 'cover screen 3.4"' } : { x: 442, y: 0, width: 884, height: 2208, label: 'outer screen 6.2"' }) : null,
      };
    }
    case "device.auth_state": {
      // `?locked=1` shows the lock screen sensor in a plain browser
      const locked = new URLSearchParams(window.location.search).get("locked") === "1";
      return { serial: "emulator-5554", locked, sensor_active: locked, enrolled: 1, lock_disabled: false };
    }
    case "device.fingerprint":
      return { serial: "emulator-5554", id: 1, touch: "tap" };
    case "project.stop":
      return { stopped: { package: "com.example.my_app" } };
    case "device.size_add":
      return { id: `custom-${(_params as any)?.name}`, size: `${(_params as any)?.width}×${(_params as any)?.height} · ${(_params as any)?.density} dpi${(_params as any)?.exact ? " · exact" : ""}`, mode: (_params as any)?.exact ? "exact" : "fast" };
    case "device.size_remove":
      return { removed: true };
    // `?mate=1`: as after Mate's first release (MATE-082); the squares are a stand-in
    // TMW-07: the choices of TUMR Mate, by the project's name
    case "mate.check":
      return { answer: "limited", reasons: [{ text: "Push messages do not arrive", file: "package.json", silent: true }] };
    case "mate.status":
      return { device: "Pixel 11", mates: [] };
    case "mate.install":
      return { device: "Pixel 11", version: "0.1.0", installed: null, bytes: 208_000_000, refused: null };
    case "mate.list":
      return { device: "emulator-5554", projects: [{ id: "a", name: "sample-expo", folder: "D:\\apps\\sample-expo", kind: "react-native", route: "preview", in_mate: "com.tumr.mate", app: null }] };
    case "mate.clean":
      return { items: [], done: true };
    case "mate.build":
      return { name: "TUMR Mate (custom)", projects: ["sample-expo"], parts: [{ name: "react-native-webview", version: "17.2.0", projects: ["sample-expo"] }], last_seconds: 0, done: false };
    case "mate.wifi":
      // `?shelf=1`: a phone, a foldable and a tablet (MATE-166)
      if (query("shelf")) {
        const p = _params ?? {};
        if (p.order) mockShelf = [...mockShelf].sort((a, b) => (p.order.indexOf(a.id) + 99) % 99 - (p.order.indexOf(b.id) + 99) % 99);
        if (p.rename) mockShelf = mockShelf.map((x) => (x.id === p.rename[0] ? { ...x, name: p.rename[1] } : x));
        if (p.forget) mockShelf = mockShelf.filter((x) => x.id !== p.forget);
        if (p.together !== undefined) mockTogether = p.together;
        return { on: true, together: mockTogether, phones: mockShelf.map((x) => ({ ...x, beside: mockTogether && x.connected && (!query("idle") || query("live")) && x.id !== mockShelf.find((y) => y.connected)?.id })), code_seconds: null, paired: 0, last: "" };
      }
      return { on: true, phones: [{ id: "a", name: "Pixel 9", connected: !query("blocked"), device: "d-9" }], code_seconds: 300, paired: 0, last: "", blocked: query("blocked") };
    case "mate.pair":
      return { digits: "4812", rows: Array.from({ length: 53 }, (_, y) => Array.from({ length: 53 }, (_, x) => ((x * 7 + y * 13 + x * y) % 3 ? "0" : "1")).join("")) };
    case "mate.release":
      return new URLSearchParams(window.location.search).get("mate")
        ? { at_hand: true, url: "https://github.com/Jishnu2608/TUMR/releases/download/mate-v0.1.0/tumr-mate-0.1.0.apk", version: "0.1.0", bytes: 208_000_000, rows: Array.from({ length: 33 }, (_, y) => Array.from({ length: 33 }, (_, x) => ((x * 7 + y * 13 + x * y) % 3 ? "0" : "1")).join("")) }
        : { url: null };
    case "device.list": {
      // `?phone=ready` / `?phone=ask` plugs a phone in 4 s after the page opened (TB-79)
      const want = new URLSearchParams(window.location.search).get("phone");
      const there = want && performance.now() > 4000 && performance.now() < 30000;
      return {
        emulators: mockOff ? [] : [{ avd: "tumr_standard_api36", serial: "emulator-5554" }],
        resting: mockOff ? ["tumr_standard_api36"] : mockResting,
        registry: [
          { id: "d-0", kind: "emulator", status: "authorised", model: "sdk_gphone64_x86_64" },
          ...(query("shelf") ? mockShelf.filter((x) => x.connected).map((x) => ({ id: x.device, kind: "network", status: "authorised", model: x.model, name: x.name })) : []),
          ...(there ? [{ id: "d-1", kind: "usb", status: want === "ask" ? "unauthorized" : "authorised", model: "Pixel 11" }] : []),
        ],
      };
    }
    case "device.profiles":
      return {
        profiles: [
          { profile: { id: "compact", class: "phone" }, size: '6.1" · 1080×2340' },
          { profile: { id: "standard", class: "phone" }, size: '6.3" · 1080×2400' },
          { profile: { id: "large", class: "phone" }, size: '6.8" · 1440×3120' },
          { profile: { id: "fold", class: "Book foldable", fold: { kind: "book" } }, size: '7.6" · 1768×2208 (open)' },
          { profile: { id: "flip", class: "Flip foldable", fold: { kind: "flip" } }, size: '6.7" · 1080×2636' },
          { profile: { id: "tablet", class: "tablet" }, size: '11" · 1600×2560' },
        ],
      };
    case "diagnostics.list":
      return {
        entries: (_params as any)?.since ? [] : sampleProblems,
        counts: { build: 1, crash: 1, network: 1 },
        total: sampleProblems.length,
        cursor: 3,
        run: { project: "C:\work\demo" },
      };
    case "diagnostics.get":
      return {
        ...(sampleProblems.find((p) => p.fingerprint === (_params as any)?.fingerprint) ?? sampleProblems[1]),
        stack: ["at com.tumr.samples.halden.MainActivityKt.HaldenScreen(MainActivity.kt:106)", "at com.tumr.samples.halden.MainActivity.onCreate(MainActivity.kt:82)"],
        code: { first: 104, line: 106, lines: ["", "  var place by rememberSaveable { mutableStateOf(homeCity().name) }", "  val city = cities.first { it.name == place }", "  var travel by rememberSaveable { mutableStateOf(0) } // minutes from now", "  val at = minute + travel * MINUTE"] },
      };
    case "session.status":
      if (slowSince) {
        const t = Date.now() - slowSince;
        return { session: { avd: "tumr_standard_api36", profile: "standard", serial: "emulator-5554", state: t < 6000 ? "booting" : t < 19_000 ? "building" : "launching" } };
      }
      // `?restartnote=1`: TUMR found the emulator's screen broken
      return { restart_note: query("restartnote") ? "The emulator does not draw the app that is open. A restart helps: your apps and their data stay." : null, boot: { avd: "tumr_standard_api36" }, session: { avd: `tumr_${mockFold() ?? "standard"}_api36`, profile: mockFold() ?? "standard", serial: "emulator-5554", app: "com.example.demo", state: mockOff ? "stopped" : "crashed" } };
    case "diagnostics.flag":
      return { flagged: (_params as any)?.fingerprint };
    case "mate.remove":
      if (_params.target === "d-11") return { asked: true };
      mockShelf = mockShelf.filter((x) => x.device !== _params.target);
      return { asked: false };
    case "mate.updates":
      // `?mateupdate=1`: a newer TUMR Mate, one phone is here
      return query("mateupdate")
        ? { version: "0.2.0", devices: [{ id: "d-11", name: "OnePlus 15", installed: "0.1.0", here: true }, { id: "d-12", name: "Pixel Fold", installed: "0.1.0", here: false }] }
        : { version: null, devices: [] };
    case "home.icon":
      return { png: mockIcon(_params?.path ?? "") };
    case "home.remove":
    case "home.delete":
      if (query("inuse") && method === "home.delete") throw "The project was not deleted: Windows could not move it (code 32); a program may still use a file in it.";
      mockGone.add(_params.path);
      return { removed: true };
    case "home.rename":
      mockNames.set(_params.path, _params.name);
      return { name: _params.name };
    case "home.summary": {
      const now = Date.now();
      // `?empty=1`: nobody has run a project yet; `?idle=1`: nothing runs, several projects (with `&live=1` one of them runs in TUMR Mate)
      if (query("empty")) return { recent: [], session: null, run: null, problems: { total: 0, by_category: {} }, feed: [], fixed_today: 0 };
      if (query("idle")) {
        const all = [["Orrin-Flutter", "flutter"], ["Halden-Kotlin", "gradle-android"], ["Maison-Vale-React_Native", "react-native"], ["Tern-Expo", "react-native"], ["Pois-Web", "web"], ["Alba-Java", "gradle-android"]];
        return { recent: all.filter(([n]) => !mockGone.has(`C:\\work\\${n}`)).map(([n, adapter], i) => ({ path: `C:\\work\\${n}`, adapter, last_run_unix: now / 1000 - 3600 * (i * i * 7 + 1), runs: 12 - i, exists: true, name: mockNames.get(`C:\\work\\${n}`), icon: i % 3 === 2 && !realIcons ? null : n })), session: slowSince ? { state: Date.now() - slowSince < 6000 ? "booting" : "building", profile: "standard" } : slowDone ? { state: "running", profile: "standard" } : query("live") ? { state: "running", profile: "phone", app: "com.tumr.mate", serial: "d-11", project: "C:\\work\\Maison-Vale-React_Native" } : null, run: query("live") ? { project: "C:\\work\\Maison-Vale-React_Native", adapter: "react-native", package: "com.tumr.mate", serial: "d-11", route: "preview" } : null, problems: { total: 0, by_category: {} }, feed: [{ at_ms: now - 60_000, kind: "fixed", message: "Expected ';' after this.", seconds: 41 }, { at_ms: now - 101_000, kind: "told", message: "Expected ';' after this." }], fixed_today: 1 };
      }
      return {
        recent: [
          { path: "C:\\work\\demo", adapter: "flutter", last_run_unix: now / 1000 - 600, runs: 7, exists: true },
          { path: "C:\\work\\shop-app", adapter: "react-native", last_run_unix: now / 1000 - 86400 * 2, runs: 3, exists: true },
          { path: "C:\\work\\old-kotlin", adapter: "gradle-android", last_run_unix: now / 1000 - 86400 * 9, runs: 1, exists: false },
        ],
        session: { state: "running", profile: "standard", app: "com.example.demo", serial: query("shelf") ? "d-11" : "emulator-5554", project: "C:\\work\\demo" },
        run: { project: "C:\\work\\demo", adapter: "flutter", package: "com.example.demo", serial: query("shelf") ? "d-11" : "emulator-5554", route: query("shelf") ? "preview" : "app" },
        problems: { total: 2, by_category: { build: 1, crash: 1 } },
        feed: [
          { at_ms: now - 60_000, kind: "fixed", message: "Expected ';' after this.", seconds: 41 },
          { at_ms: now - 101_000, kind: "told", message: "Expected ';' after this." },
          { at_ms: now - 3_600_000, kind: "fixed", message: "Bad state: No element", seconds: 95 },
        ],
        fixed_today: 2,
      };
    }
    case "logs.tail":
      if ((_params as any)?.since) return { lines: [], cursor: 4 };
      return {
        lines: [
          { seq: 1, source: "tumr", level: "I", tag: "building", text: "lib/main.dart" },
          { seq: 2, source: "tool", level: "I", text: "Launching lib/main.dart on sdk gphone64 x86 64 in debug mode..." },
          { seq: 3, source: "logcat", level: "W", tag: "flutter", pid: 4321, text: "A RenderFlex overflowed by 42 pixels on the bottom." },
          { seq: 4, source: "logcat", level: "E", tag: "AndroidRuntime", pid: 4321, text: "FATAL EXCEPTION: main" },
        ],
        cursor: 4,
      };
    case "approvals.list":
      return { pending: approvalAnswered ? [] : [{ id: "a1", client: "claude-code", client_id: "c_1", action: "run project", detail: "C:/work/demo", created_ms: 1 }] };
    case "approvals.decide":
      approvalAnswered = true;
      return { id: "a1", decision: "allow" };
    // CRT-E: Create Project wizard (`?createfail=1` fails the creation, `?unexpected=1` holds trust)
    case "project.create.frameworks":
      return { frameworks: createFrameworks };
    case "project.create.check":
      return mockCreateCheck(_params as any);
    case "project.create.start": {
      mockCreateCheck(_params as any);
      createJob = { req: _params, polls: 0, cancelled: false };
      return { job_id: "create-mock" };
    }
    case "project.create.status":
      return mockCreateStatus();
    case "project.create.cancel":
      if (createJob) createJob.cancelled = true;
      return { cancelled: true };
    case "agent.loop":
      return mockLoop[(_params as any).client] ?? { mode: "auto", cap: 10 };
    case "agent.loop.set": {
      const { client, ...rest } = _params as any;
      mockLoop[client] = rest;
      return rest;
    }
    case "settings.run_on":
      return { run_on: mockRunOn ?? "emulator", chosen: mockRunOn !== null, mate: mockMate, phone_first: new URLSearchParams(location.search).has("small"), memory_gb: 8 };
    case "core.info":
      return {
        on_battery: false,
        battery_mode: "auto",
        load: [
          { id: "core", title: "TUMR itself", memory_mb: 24, cpu_percent: 0, programs: 1 },
          { id: "emulator", title: "Android emulator", memory_mb: 5980, cpu_percent: 6, programs: 3 },
          { id: "java", title: "Gradle and Kotlin (Java)", memory_mb: 1610, cpu_percent: 0, programs: 2 },
        ],
      };
    case "settings.set_battery":
      return _params;
    case "settings.set_run_on":
      mockRunOn = (_params as { run_on: string }).run_on;
      mockMate = (_params as { mate?: boolean }).mate === true;
      return { run_on: mockRunOn };
    case "project.plan": {
      const p = _params as { framework?: string };
      if (!p.framework) return { plan: query("ready") ? { ...plan, items: plan.items.filter((i: any) => i.action.kind !== "install") } : plan };
      const tools: Record<string, [string, string][]> = {
        expo: [["node", "Node.js"]],
        "react-native": [["node", "Node.js"]],
        flutter: [["flutter", "Flutter SDK"], ["git", "Git"]],
        kotlin: [["jdk", "Eclipse Temurin JDK"], ["android-cmdline-tools", "Android command-line tools"]],
        java: [],
      };
      const items = (tools[p.framework] ?? []).map(([component, title]) => ({
        component,
        title,
        version: component === "flutter" ? "3.50.4" : "",
        action: component === "flutter" && !flutterInstalled ? { kind: "install" } : { kind: "reuse", path: "D:\\TUMR" },
        approx_download_bytes: component === "flutter" && !flutterInstalled ? 1073741824 : 0,
        reason: "",
      }));
      items.push(plan.items[2] as any);
      return { plan: { ...plan, items } };
    }
      throw new Error(`mock: no sample for ${method}`);
  }
}


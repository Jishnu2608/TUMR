"""POC-14: writes the test projects into `projects/check/` (not in git: this file is their source).

Each project opens, then uses its feature by itself and logs what happened:
    CHECK <project> opened
    CHECK <project> <key> ok | failed <why>
`key` is also the name the check has to report. usage: python poc/android-app/scripts/poc14_projects.py
"""
import json, os, shutil

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
OUT = os.path.join(ROOT, "projects", "check")


def write(path, text):
    path = os.path.join(OUT, path)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, "w", encoding="utf-8", newline="\n").write(text)


# ---- Kotlin and Java: one Gradle project with a module per app -------------------------------------
KOTLIN = """package com.example.{p}

import android.app.*
import android.content.*
import android.database.*
import android.net.Uri
import android.os.*
import android.util.Log
import android.widget.TextView

class {launcher} : Activity() {{
  override fun onCreate(state: Bundle?) {{
    super.onCreate(state)
    setContentView(TextView(this).apply {{ text = "{id}" }})
    Log.i("Check", "CHECK {id} opened")
    {body}
  }}

  private fun feature(key: String, use: () -> Unit) {{
    val result = runCatching {{ use() }}.fold({{ "ok" }}, {{ "failed ${{it.javaClass.simpleName}} ${{it.message}}" }})
    Log.i("Check", "CHECK {id} $key $result")
  }}
}}
{more}
"""
JAVA = """package com.example.{p};

import android.app.*;
import android.content.*;
import android.content.pm.PackageManager;
import android.database.*;
import android.database.sqlite.SQLiteDatabase;
import android.net.Uri;
import android.os.*;
import android.util.Log;
import android.widget.TextView;

public class {launcher} extends Activity {{
  interface Use {{ void run() throws Exception; }}

  @Override protected void onCreate(Bundle state) {{
    super.onCreate(state);
    TextView view = new TextView(this);
    view.setText("{id}");
    setContentView(view);
    Log.i("Check", "CHECK {id} opened");
    {body}
  }}

  static void feature(String key, Use use) {{
    String result = "ok";
    try {{ use.run(); }} catch (Exception e) {{ result = "failed " + e.getClass().getSimpleName() + " " + e.getMessage(); }}
    Log.i("Check", "CHECK {id} " + key + " " + result);
  }}
  {inner}
}}
"""
CLEAN_K = 'feature("files") { openFileOutput("a.txt", 0).use { it.write(1) }; check(getFileStreamPath("a.txt").exists()) }'
ANDROID = {
    "k-clean": dict(body=CLEAN_K),
    "k-screens": dict(body='feature("activities") { startActivity(Intent(this, DetailActivity::class.java)) }', more="class DetailActivity : Activity()", xml='<activity android:name=".DetailActivity" />'),
    "k-service": dict(body='feature("services") { checkNotNull(startForegroundService(Intent(this, Sync::class.java))) { "Android does not know it" } }',
                      more="""class Sync : Service() {
  override fun onBind(i: Intent?): IBinder? = null
  override fun onStartCommand(i: Intent?, f: Int, id: Int): Int {
    getSystemService(NotificationManager::class.java).createNotificationChannel(NotificationChannel("c", "c", 3))
    startForeground(1, Notification.Builder(this, "c").setSmallIcon(android.R.drawable.ic_menu_today).build())
    return START_NOT_STICKY
  }
}""", xml='<service android:name=".Sync" android:foregroundServiceType="dataSync" />', permissions=["FOREGROUND_SERVICE", "FOREGROUND_SERVICE_DATA_SYNC"]),
    "k-splash": dict(launcher="SplashActivity", body="startActivity(Intent(this, MainActivity::class.java))\n    finish()",
                     more='class MainActivity : Activity() {\n  override fun onCreate(state: Bundle?) {\n    super.onCreate(state)\n    Log.i("Check", "CHECK k-splash start ok")\n  }\n}', xml='<activity android:name=".MainActivity" />'),
    "k-key": dict(body='feature("manifest-values") { checkNotNull(packageManager.getApplicationInfo(packageName, 128).metaData?.getString("com.example.API_KEY")) { "no key" } }',
                  xml='<meta-data android:name="com.example.API_KEY" android:value="abc" />'),
    # a library that Android starts through its own manifest entry; named in the version catalog, as new projects do
    "k-library": dict(body='Handler(mainLooper).postDelayed({ feature("self-starting") { check(androidx.lifecycle.ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(androidx.lifecycle.Lifecycle.State.STARTED)) { "the library was never started" } } }, 1500)',
                      library="androidx.lifecycle.process"),
    "k-unused": dict(body=CLEAN_K, more="class OldActivity : Activity()", xml='<activity android:name=".OldActivity" />'),
    "j-clean": dict(body='feature("files", () -> openFileOutput("a.txt", 0).close());'),
    "j-provider": dict(body='feature("providers", () -> { Cursor c = getContentResolver().query(Uri.parse("content://com.example.jprovider.notes"), null, null, null, null); if (c == null) throw new Exception("no answer"); });',
                       inner="public static class Notes extends ContentProvider {\n    public boolean onCreate() { return true; }\n    public Cursor query(Uri u, String[] a, String b, String[] c, String d) { return new MatrixCursor(new String[] {\"x\"}); }\n    public String getType(Uri u) { return null; }\n    public Uri insert(Uri u, ContentValues v) { return null; }\n    public int delete(Uri u, String a, String[] b) { return 0; }\n    public int update(Uri u, ContentValues v, String a, String[] b) { return 0; }\n  }",
                       xml='<provider android:name=".MainActivity$Notes" android:authorities="com.example.jprovider.notes" android:exported="false" />'),
    "j-reminder": dict(body='sendBroadcast(new Intent(this, Remind.class));\n    new Handler(getMainLooper()).postDelayed(() -> feature("receivers", () -> { if (!Remind.came) throw new Exception("nothing came"); }), 2500);',
                       inner="public static class Remind extends BroadcastReceiver {\n    static boolean came;\n    @Override public void onReceive(Context c, Intent i) { came = true; }\n  }", xml='<receiver android:name=".MainActivity$Remind" android:exported="false" />'),
    "j-permission": dict(body='requestPermissions(new String[] {"android.permission.READ_CONTACTS"}, 1);',
                         inner='@Override public void onRequestPermissionsResult(int c, String[] p, int[] r) {\n    feature("permissions", () -> { if (r.length == 0 || r[0] != PackageManager.PERMISSION_GRANTED) throw new Exception("denied without a question"); });\n  }', permissions=["READ_CONTACTS"]),
    "j-link": dict(body='feature("links", () -> startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse("jlink://open"))));', inner="public static class LinkActivity extends Activity {}",
                   xml='<activity android:name=".MainActivity$LinkActivity" android:exported="true"><intent-filter><action android:name="android.intent.action.VIEW" /><category android:name="android.intent.category.DEFAULT" /><category android:name="android.intent.category.BROWSABLE" /><data android:scheme="jlink" /></intent-filter></activity>'),
    "j-splash": dict(launcher="StartActivity", body="startActivity(new Intent(this, HomeActivity.class));\n    finish();",
                     inner='public static class HomeActivity extends Activity {\n    @Override protected void onCreate(Bundle s) { super.onCreate(s); Log.i("Check", "CHECK j-splash start ok"); }\n  }', xml='<activity android:name=".StartActivity$HomeActivity" />'),
}

# POC-16: a web page inside an app; both pages have the same address
ANDROID["k-web"] = dict(body="""android.webkit.WebView(this).apply {
      settings.javaScriptEnabled = true
      settings.domStorageEnabled = true
      webChromeClient = object : android.webkit.WebChromeClient() {
        override fun onConsoleMessage(m: android.webkit.ConsoleMessage): Boolean { Log.i("Check", "CHECK k-web " + m.message()); return true }
      }
      setContentView(this)
      loadDataWithBaseURL("https://same.example/", "<h1>page</h1><script>console.log('web-view ok ' + (localStorage.getItem('by') || 'empty')); localStorage.setItem('by', 'k-web')</script>", "text/html", null, null)
    }""")
ANDROID["j-web"] = dict(body="""android.webkit.WebView web = new android.webkit.WebView(this);
    web.getSettings().setJavaScriptEnabled(true);
    web.getSettings().setDomStorageEnabled(true);
    web.setWebChromeClient(new android.webkit.WebChromeClient() {
      @Override public boolean onConsoleMessage(android.webkit.ConsoleMessage m) { Log.i("Check", "CHECK j-web " + m.message()); return true; }
    });
    setContentView(web);
    web.loadDataWithBaseURL("https://same.example/", "<h1>page</h1><script>console.log('web-view ok ' + (localStorage.getItem('by') || 'empty')); localStorage.setItem('by', 'j-web')</script>", "text/html", null, null);""")
# MATE-080: what does a project find in each place, before it writes its own name there?
ANDROID["k-data"] = dict(body="""val db = openOrCreateDatabase("d.db", 0, null).apply { execSQL("create table if not exists t(x text)") }
    val prefs = getSharedPreferences("s", 0)
    val places = mapOf("file" to java.io.File(filesDir, "who.txt"), "cache" to java.io.File(cacheDir, "who.txt"), "own" to java.io.File(getDir("own", 0), "who.txt"), "shared" to java.io.File(getExternalFilesDir(null), "who.txt"), "nobackup" to java.io.File(noBackupFilesDir, "who.txt"))
    val found = places.map { (k, f) -> k + "=" + (if (f.exists()) f.readText() else "-") } + ("prefs=" + (prefs.getString("who", "-"))) + ("db=" + db.rawQuery("select x from t", null).use { if (it.moveToFirst()) it.getString(0) else "-" })
    Log.i("Check", "CHECK k-data had " + found.joinToString(" "))
    places.values.forEach { it.writeText("k-data") }
    prefs.edit().putString("who", "k-data").commit()
    db.execSQL("delete from t"); db.execSQL("insert into t values('k-data')"); db.close()""")
ANDROID["j-data"] = dict(body="""SQLiteDatabase db = openOrCreateDatabase("d.db", 0, null);
    db.execSQL("create table if not exists t(x text)");
    SharedPreferences prefs = getSharedPreferences("s", 0);
    java.util.Map<String, java.io.File> places = new java.util.LinkedHashMap<>();
    places.put("file", new java.io.File(getFilesDir(), "who.txt")); places.put("cache", new java.io.File(getCacheDir(), "who.txt"));
    places.put("own", new java.io.File(getDir("own", 0), "who.txt")); places.put("shared", new java.io.File(getExternalFilesDir(null), "who.txt")); places.put("nobackup", new java.io.File(getNoBackupFilesDir(), "who.txt"));
    StringBuilder found = new StringBuilder();
    try {
      for (String k : places.keySet()) { java.nio.file.Path f = places.get(k).toPath(); found.append(k + "=" + (java.nio.file.Files.exists(f) ? new String(java.nio.file.Files.readAllBytes(f)) : "-") + " "); }
      Cursor c = db.rawQuery("select x from t", null);
      found.append("prefs=" + prefs.getString("who", "-") + " db=" + (c.moveToFirst() ? c.getString(0) : "-"));
      c.close();
      Log.i("Check", "CHECK j-data had " + found);
      for (java.io.File f : places.values()) java.nio.file.Files.write(f.toPath(), "j-data".getBytes());
    } catch (java.io.IOException e) { throw new RuntimeException(e); }
    prefs.edit().putString("who", "j-data").commit();
    db.execSQL("delete from t"); db.execSQL("insert into t values('j-data')"); db.close();""")
EXTRA = ["r-community", "f-community", "k-data", "j-data", "e-data", "e-data2", "f-data", "f-data2", "w-data", "k-web", "j-web", "e-web", "r-throw", "e-throw", "f-throw"]


def android():
    base = os.path.join(ROOT, "projects", "java-j")
    for f in ("gradlew", "gradlew.bat", "gradle.properties", "build.gradle.kts"):
        shutil.copy(os.path.join(base, f), os.path.join(OUT, "android", f))
    shutil.copytree(os.path.join(base, "gradle"), os.path.join(OUT, "android", "gradle"), dirs_exist_ok=True)
    settings = open(os.path.join(base, "settings.gradle.kts"), encoding="utf-8").read().replace('include(":app")', "\n".join(f'include(":{i}")' for i in ANDROID))
    write("android/settings.gradle.kts", settings)
    toml = os.path.join(OUT, "android", "gradle", "libs.versions.toml")
    text = open(toml, encoding="utf-8").read()
    if "lifecycle-process" not in text:
        line = '[libraries]\nandroidx-lifecycle-process = { module = "androidx.lifecycle:lifecycle-process", version = "2.10.0" }\n'
        text = text.replace("[libraries]\n", line, 1) if "[libraries]\n" in text else text + "\n" + line
        open(toml, "w", encoding="utf-8", newline="\n").write(text)
    for i, a in ANDROID.items():
        p, launcher, java = i.replace("-", ""), a.get("launcher", "MainActivity"), i[0] == "j"
        write(f"android/{i}/build.gradle.kts", f"""plugins {{ alias(libs.plugins.android.application) }}
android {{
  namespace = "com.example.{p}"
  compileSdk = 37
  defaultConfig {{ applicationId = "com.example.{p}"; minSdk = 26; targetSdk = 37; versionCode = 1; versionName = "1.0" }}
  compileOptions {{ sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }}
}}
""" + (f"dependencies {{ implementation(libs.{a['library']}); implementation(\"androidx.tracing:tracing:1.2.0\") }}\n" if "library" in a else ""))
        permissions = "".join(f'  <uses-permission android:name="android.permission.{x}" />\n' for x in a.get("permissions", []))
        write(f"android/{i}/src/main/AndroidManifest.xml", f"""<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
{permissions}  <application android:label="{i}">
    <activity android:name=".{launcher}" android:exported="true"><intent-filter><action android:name="android.intent.action.MAIN" /><category android:name="android.intent.category.LAUNCHER" /></intent-filter></activity>
    {a.get("xml", "")}
  </application>
</manifest>
""")
        text = (JAVA if java else KOTLIN).format(p=p, id=i, launcher=launcher, body=a["body"], more=a.get("more", ""), inner=a.get("inner", ""))
        write(f"android/{i}/src/main/{'java' if java else 'kotlin'}/com/example/{p}/{launcher}.{'java' if java else 'kt'}", text)


# ---- React Native and Expo -------------------------------------------------------------------------
JS = """import {{ useEffect }} from 'react';
import {{ {names} }} from 'react-native';
{imports}
const feature = async (key, use) => {{
  try {{ await use(); console.log('CHECK {id} ' + key + ' ok'); }} catch (e) {{ console.log('CHECK {id} ' + key + ' failed ' + e.message); }}
}};
const need = (value) => {{ if (value == null) throw new Error('not there'); return value; }};

export default function App() {{
  useEffect(() => {{
    console.log('CHECK {id} opened');
    {body}
  }}, []);
  return <View style={{{{ padding: 60 }}}}><Text>{id}</Text>{view}</View>;
}}
"""
CLEAN_JS = "feature('timers', () => new Promise((done) => setTimeout(done, 10)));"
RN = {
    # POC-16: the error is not caught, as in most real projects
    "r-throw": dict(deps={"tap-lite": "1.0.0"}, imports="import { tap } from 'tap-lite';", body="tap();"),
    "r-clean": dict(body=CLEAN_JS),
    "r-own": dict(names="NativeModules", body="feature('own-native', () => need(NativeModules.OwnThing).hello());"),
    "r-missing": dict(deps={"tap-lite": "1.0.0"}, imports="import { tap } from 'tap-lite';", body="feature('tap-lite', () => tap());"),
    "r-unused": dict(deps={"tap-lite": "1.0.0"}, body=CLEAN_JS),
    "r-version": dict(rn="0.85.2", body=CLEAN_JS),
}
EXPO = {
    "e-data": dict(imports="import { File, Paths } from 'expo-file-system';", body="const f = new File(Paths.document, 'who.txt'); const c = new File(Paths.cache, 'who.txt'); const r = (x) => (x.exists ? x.textSync() : '-'); console.log('CHECK e-data had file=' + r(f) + ' cache=' + r(c)); for (const x of [f, c]) { if (!x.exists) x.create(); x.writeSync('e-data'); }"),
    "e-data2": dict(imports="import { File, Paths } from 'expo-file-system';", body="const f = new File(Paths.document, 'who.txt'); const c = new File(Paths.cache, 'who.txt'); const r = (x) => (x.exists ? x.textSync() : '-'); console.log('CHECK e-data2 had file=' + r(f) + ' cache=' + r(c)); for (const x of [f, c]) { if (!x.exists) x.create(); x.writeSync('e-data2'); }"),
    "e-throw": dict(deps={"pulse-lite": "1.0.0"}, imports="import { requireNativeModule } from 'expo';", body="requireNativeModule('PulseLite');"),
    "e-clean": dict(body=CLEAN_JS),
    "e-battery": dict(deps={"battery-lite": "1.0.0"}, imports="import { level } from 'battery-lite';", body="feature('battery-lite', () => need(level()));"),
    "e-missing": dict(deps={"pulse-lite": "1.0.0"}, imports="import { requireNativeModule } from 'expo';", body="feature('pulse-lite', () => requireNativeModule('PulseLite'));"),
    "e-version": dict(deps={"stepper": "1.0.0"}, imports="import * as stepper from 'stepper';", body="feature('stepper', () => need(stepper.step()));"),
    "e-web": dict(deps={}, imports="import { WebView } from '@expo/dom-webview';", view="<WebView style={{ width: 300, height: 200 }} source={{ uri: 'data:text/html,<h1>page</h1><script>window.ReactNativeWebView.postMessage(1)</script>' }} onMessage={() => console.log('CHECK e-web web-view ok')} />", body=""),
    "e-link": dict(names="Linking", scheme="elink", body="feature('links', () => Linking.openURL('elink://open'));"),
}


def javascript():
    for i, a in {**RN, **EXPO}.items():
        expo = i in EXPO
        names = ", ".join(["Text", "View"] + ([a["names"]] if "names" in a else []))
        write(f"{i}/App.js", JS.format(id=i, names=names, imports=a.get("imports", ""), body=a["body"], view=a.get("view", "")))
        deps = {**({"expo": "~58.1.0"} if expo else {}), "react": "19.3.0", "react-native": a.get("rn", "0.88.1"), **a.get("deps", {})}
        write(f"{i}/package.json", json.dumps({"name": i, "version": "1.0.0", "private": True, "main": "index.js", "dependencies": deps}, indent=2) + "\n")
        if expo:
            write(f"{i}/index.js", "import { registerRootComponent } from 'expo';\nimport App from './App';\nregisterRootComponent(App);\n")
            write(f"{i}/app.json", json.dumps({"expo": {"name": i, "slug": i, **({"scheme": a["scheme"]} if "scheme" in a else {})}}) + "\n")
            write(f"{i}/metro.config.js", "const config = require('expo/metro-config').getDefaultConfig(__dirname);\n// Expo keeps this module inside its own package\nconst expo = require('path').dirname(require.resolve('expo/package.json'));\nconfig.resolver.extraNodeModules = { '@expo/dom-webview': `${expo}/node_modules/@expo/dom-webview` };\nmodule.exports = config;\n")
        else:
            write(f"{i}/index.js", f"import {{ AppRegistry }} from 'react-native';\nimport App from './App';\nAppRegistry.registerComponent('{i}', () => App);\n")
            write(f"{i}/app.json", json.dumps({"name": i}) + "\n")
            write(f"{i}/metro.config.js", """const path = require('path');
const sample = path.resolve(__dirname, '../../../../../sample-app/Maison-Vale-React_Native');
const modules = path.join(sample, 'node_modules');
const { getDefaultConfig, mergeConfig } = require(require.resolve('@react-native/metro-config', { paths: [sample] }));
module.exports = mergeConfig(getDefaultConfig(__dirname), {
  projectRoot: __dirname,
  watchFolders: [modules],
  resolver: { nodeModulesPaths: [path.join(__dirname, 'node_modules'), modules], disableHierarchicalLookup: true },
});
""")
            write(f"{i}/android/app/src/main/AndroidManifest.xml", '<manifest xmlns:android="http://schemas.android.com/apk/res/android"><application><activity android:name=".MainActivity"><intent-filter><action android:name="android.intent.action.MAIN" /><category android:name="android.intent.category.LAUNCHER" /></intent-filter></activity></application></manifest>\n')
            for f in ("MainActivity", "MainApplication") + (("OwnThingModule",) if i == "r-own" else ()):
                write(f"{i}/android/app/src/main/java/com/example/{f}.kt", f"package com.example\n\nclass {f}\n")
    # a React Native community module and an Expo module that no Mate contains
    for i in ("r-missing", "r-unused", "r-throw"):
        m = f"{i}/node_modules/tap-lite"
        write(f"{m}/package.json", '{ "name": "tap-lite", "version": "1.0.0", "main": "index.js" }\n')
        write(f"{m}/index.js", "import { TurboModuleRegistry } from 'react-native';\nexport const tap = () => TurboModuleRegistry.getEnforcing('TapLite').tap();\n")
        write(f"{m}/android/build.gradle", "// a native part, as community modules have\n")
    for i in ("e-missing", "e-throw"):
        target = os.path.join(OUT, i, "node_modules", "pulse-lite")
        shutil.copytree(os.path.join(ROOT, "native-modules", "battery-lite@1.0.0"), target, dirs_exist_ok=True)
        for d, _, files in os.walk(target):
            for f in files:
                p = os.path.join(d, f)
                s = open(p, encoding="utf-8").read().replace("battery-lite", "pulse-lite").replace("BatteryLite", "PulseLite")
                open(p, "w", encoding="utf-8", newline="\n").write(s)
    for i, spec in (("e-battery", "battery-lite@1.0.0"), ("e-version", "stepper@1.0.0")):
        shutil.copytree(os.path.join(ROOT, "native-modules", spec), os.path.join(OUT, i, "node_modules", spec.split("@")[0]), dirs_exist_ok=True)


# ---- Flutter ---------------------------------------------------------------------------------------
DART = """import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
{imports}
Future<void> feature(String key, Future<void> Function() use) async {{
  try {{ await use(); print('CHECK {id} $key ok'); }} catch (e) {{ print('CHECK {id} $key failed $e'.replaceAll('\\n', ' ')); }}
}}

void main() {{
  runApp(const MaterialApp(home: Scaffold(body: Center(child: Text('{id}')))));
  WidgetsBinding.instance.addPostFrameCallback((_) {{
    print('CHECK {id} opened');
    {body}
  }});
}}
"""
FLUTTER = {
    # plain Dart, no plugin: the app's folder is the one above its temporary folder
    "f-data": dict(imports="import 'dart:io';\n", body="""final home = Directory.systemTemp.parent.path;
    Directory('$home/files').createSync();
    final places = {'file': File('$home/files/who.txt'), 'temp': File('${Directory.systemTemp.path}/who.txt')};
    print('CHECK f-data had ${places.entries.map((e) => '${e.key}=${e.value.existsSync() ? e.value.readAsStringSync() : '-'}').join(' ')} (${Directory.systemTemp.path.split('/').last})');
    for (final f in places.values) { f.writeAsStringSync('f-data'); }"""),
    "f-data2": dict(imports="import 'dart:io';\n", body="""final home = Directory.systemTemp.parent.path;
    Directory('$home/files').createSync();
    final places = {'file': File('$home/files/who.txt'), 'temp': File('${Directory.systemTemp.path}/who.txt')};
    print('CHECK f-data2 had ${places.entries.map((e) => '${e.key}=${e.value.existsSync() ? e.value.readAsStringSync() : '-'}').join(' ')} (${Directory.systemTemp.path.split('/').last})');
    for (final f in places.values) { f.writeAsStringSync('f-data2'); }"""),
    "f-throw": dict(deps="  beep_lite:\n    path: ../beep_lite\n", imports="import 'package:beep_lite/beep_lite.dart';\n", body="beep();"),
    "f-clean": dict(body="feature('timers', () => Future.delayed(const Duration(milliseconds: 10)));"),
    "f-own": dict(body="feature('own-native', () => const MethodChannel('own').invokeMethod('hello'));"),
    "f-plugin": dict(deps="  beep_lite:\n    path: ../beep_lite\n", imports="import 'package:beep_lite/beep_lite.dart';\n", body="feature('beep_lite', beep);"),
    "f-version": dict(flutter="'>=3.51.0'", body="feature('timers', () => Future.delayed(const Duration(milliseconds: 10)));"),
}


def flutter():
    for i, a in FLUTTER.items():
        wanted = f"\n  flutter: {a['flutter']}" if "flutter" in a else ""
        write(f"{i}/pubspec.yaml", f"name: {i.replace('-', '_')}\npublish_to: none\nversion: 1.0.0\nenvironment:\n  sdk: ^3.14.0{wanted}\ndependencies:\n  flutter:\n    sdk: flutter\n{a.get('deps', '')}")
        write(f"{i}/lib/main.dart", DART.format(id=i, imports=a.get("imports", ""), body=a["body"]))
        write(f"{i}/android/app/src/main/AndroidManifest.xml", '<manifest xmlns:android="http://schemas.android.com/apk/res/android"><application><activity android:name=".MainActivity" android:exported="true"><intent-filter><action android:name="android.intent.action.MAIN" /><category android:name="android.intent.category.LAUNCHER" /></intent-filter></activity><meta-data android:name="flutterEmbedding" android:value="2" /></application></manifest>\n')
        own = 'class MainActivity : FlutterActivity() {\n  override fun configureFlutterEngine(engine: FlutterEngine) {\n    MethodChannel(engine.dartExecutor.binaryMessenger, "own").setMethodCallHandler { _, r -> r.success("hi") }\n  }\n}\n'
        write(f"{i}/android/app/src/main/kotlin/com/example/MainActivity.kt", "package com.example\n\n" + (own if i == "f-own" else "class MainActivity : FlutterActivity()\n"))
    write("beep_lite/pubspec.yaml", "name: beep_lite\nversion: 1.0.0\nenvironment:\n  sdk: ^3.14.0\n  flutter: '>=3.0.0'\ndependencies:\n  flutter:\n    sdk: flutter\nflutter:\n  plugin:\n    platforms:\n      android:\n        package: com.example.beep\n        pluginClass: BeepPlugin\n")
    write("beep_lite/lib/beep_lite.dart", "import 'package:flutter/services.dart';\n\nFuture<void> beep() => const MethodChannel('beep_lite').invokeMethod('beep');\n")
    write("beep_lite/android/src/main/kotlin/com/example/beep/BeepPlugin.kt", "package com.example.beep\n\nimport io.flutter.embedding.engine.plugins.FlutterPlugin\n\nclass BeepPlugin : FlutterPlugin {\n  override fun onAttachedToEngine(b: FlutterPlugin.FlutterPluginBinding) = Unit\n  override fun onDetachedFromEngine(b: FlutterPlugin.FlutterPluginBinding) = Unit\n}\n")
    write("beep_lite/android/build.gradle", "// a native part, as plugins have\n")


# ---- Web -------------------------------------------------------------------------------------------
WEB = {
    "w-data": "console.log('CHECK w-data had storage=' + (localStorage.getItem('who') || '-')); localStorage.setItem('who', 'w-data');",
    "w-clean": "feature('storage', () => { localStorage.setItem('a', '1'); need(localStorage.getItem('a')); });",
    "w-camera": "feature('web-camera', () => navigator.mediaDevices.getUserMedia({ video: false, audio: true }));",
    "w-push": "feature('web-notifications', async () => { need(window.Notification); need(window.PushManager); });",
    "w-bluetooth": "feature('web-bluetooth', () => need(navigator.bluetooth));",
}


def web():
    for i, body in WEB.items():
        write(f"{i}/package.json", json.dumps({"name": i, "private": True, "scripts": {"dev": "node dev-server.mjs"}}) + "\n")
        shutil.copy(os.path.join(ROOT, "..", "..", "sample-app", "Pois-Web", "dev-server.mjs"), os.path.join(OUT, i, "dev-server.mjs"))
        write(f"{i}/index.html", f'<!doctype html><html><meta name="viewport" content="width=device-width" /><h1>{i}</h1><script src="app.js"></script></html>\n')
        write(f"{i}/app.js", f"const need = (v) => {{ if (v == null) throw new Error('not there'); return v; }};\nconst feature = async (key, use) => {{\n  try {{ await use(); console.log('CHECK {i} ' + key + ' ok'); }} catch (e) {{ console.log('CHECK {i} ' + key + ' failed ' + e.message); }}\n}};\nconsole.log('CHECK {i} opened');\n{body}\n")


# POC-17: projects with downloaded native parts; their node_modules and pubspec.lock are not written here
COMMUNITY = {
    "r-community": ("App.js", """import { useEffect } from 'react';
import { Text, View } from 'react-native';
import { WebView } from 'react-native-webview';
import { GestureHandlerRootView, TouchableOpacity } from 'react-native-gesture-handler';

export default function App() {
  useEffect(() => console.log('CHECK r-community opened'), []);
  return (
    <GestureHandlerRootView style={{ flex: 1, padding: 60 }} onLayout={() => console.log('CHECK r-community gesture-handler ok')}>
      <Text>r-community</Text>
      <TouchableOpacity><Text>Touch</Text></TouchableOpacity>
      <WebView style={{ width: 300, height: 200 }} source={{ html: '<h1>page</h1><script>window.ReactNativeWebView.postMessage("1")</script>' }}
        onMessage={() => console.log('CHECK r-community webview ok')} onError={(e) => console.log('CHECK r-community webview failed ' + e.nativeEvent.description)} />
    </GestureHandlerRootView>
  );
}
"""),
    "f-community": ("lib/main.dart", """import 'package:flutter/material.dart';
import 'package:geolocator/geolocator.dart';
import 'package:webview_flutter/webview_flutter.dart';

Future<void> feature(String key, Future<void> Function() use) async {
  try { await use(); print('CHECK f-community $key ok'); } catch (e) { print('CHECK f-community $key failed $e'.replaceAll('\\n', ' ')); }
}

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  late final WebViewController web;
  try {
    web = WebViewController()
      ..setJavaScriptMode(JavaScriptMode.unrestricted)
      ..addJavaScriptChannel('Mate', onMessageReceived: (_) => print('CHECK f-community webview ok'))
      ..loadHtmlString('<h1>page</h1><script>Mate.postMessage("1")</script>');
  } catch (e) {
    print('CHECK f-community webview failed $e');
  }
  runApp(MaterialApp(home: Scaffold(body: Padding(padding: const EdgeInsets.only(top: 60), child: Column(children: [
    const Text('f-community'),
    SizedBox(height: 200, child: Builder(builder: (_) { try { return WebViewWidget(controller: web); } catch (e) { return Text('$e'); } })),
  ])))));
  WidgetsBinding.instance.addPostFrameCallback((_) {
    print('CHECK f-community opened');
    feature('geolocator', () async { await Geolocator.checkPermission(); });
  });
}
"""),
}

ALL = [i for i in (*WEB, *RN, *EXPO, *FLUTTER, *ANDROID) if i not in EXTRA]


def folder(i):
    return os.path.join(OUT, "android", i) if i in ANDROID else os.path.join(OUT, i)


if __name__ == "__main__":
    os.makedirs(os.path.join(OUT, "android"), exist_ok=True)
    for i, (f, text) in COMMUNITY.items():
        write(f"{i}/{f}", text)
    write("r-community/index.js", "import { AppRegistry } from 'react-native';\nimport App from './App';\nAppRegistry.registerComponent('r-community', () => App);\n")
    write("r-community/app.json", '{"name": "r-community"}\n')
    shutil.copy(os.path.join(OUT, "r-clean", "metro.config.js"), os.path.join(OUT, "r-community", "metro.config.js")) if os.path.exists(os.path.join(OUT, "r-clean", "metro.config.js")) else None
    android(), javascript(), flutter(), web()
    shutil.copy(os.path.join(OUT, "r-clean", "metro.config.js"), os.path.join(OUT, "r-community", "metro.config.js"))
    print(len(ALL), "projects in", OUT)

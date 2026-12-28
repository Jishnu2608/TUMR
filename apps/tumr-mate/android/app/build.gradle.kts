import com.android.build.api.dsl.ApplicationExtension
import groovy.json.JsonOutput
import groovy.json.JsonSlurper
import org.gradle.api.artifacts.component.ModuleComponentIdentifier
import org.gradle.api.artifacts.component.ProjectComponentIdentifier
import org.gradle.api.artifacts.result.ResolvedComponentResult
import org.gradle.api.artifacts.result.ResolvedDependencyResult
import java.security.MessageDigest
import java.time.LocalDateTime
import java.util.zip.CRC32
import java.util.zip.ZipEntry
import java.util.zip.ZipFile
import java.util.zip.ZipOutputStream

plugins {
  alias(libs.plugins.android.application)
  alias(libs.plugins.kotlin.android)
  alias(libs.plugins.compose.compiler)
}

/**
 * MATE-139: the Expo SDK of the older engine (../../sdk57/android builds it from here), or null. That
 * build is no app for people: `:app:pack` makes the pack of it that the one TUMR Mate carries.
 */
val olderSdk: String? = providers.gradleProperty("mateSdk").orNull
val androidApi = providers.gradleProperty("mateCompileSdk").get().toInt()
/** MATE-054: a release is one file per phone type (`-PmateAbi=arm64-v8a`); without it both are in one. */
val oneAbi: String? = providers.gradleProperty("mateAbi").orNull
val modulesFolder = rootDir.resolve("../node_modules")
// both build this folder, each into its own
layout.buildDirectory = rootDir.resolve("app/build")

/** Linked in settings.gradle; their C++ side is in src/main/cpp/CMakeLists.txt (MATE-068). */
val reactNativeLibraries = listOf(
  "@react-native-async-storage/async-storage", "@react-native-community/datetimepicker", "@react-native-community/netinfo",
  "@react-native-community/slider", "react-native-gesture-handler", "react-native-pager-view", "react-native-reanimated",
  "react-native-safe-area-context", "react-native-screens", "react-native-svg", "react-native-webview",
  "react-native-worklets",
)

/**
 * TMW-05: a custom Mate with the native parts of a person's projects, written by `tumr mate build` next
 * to the engines it uses; null in the standard Mates. It is an app of its own beside them.
 */
val customFolder = rootDir.resolve("../custom")
@Suppress("UNCHECKED_CAST")
val custom = customFolder.resolve("parts.json").takeIf { it.isFile }?.let { JsonSlurper().parse(it) as Map<String, Any> }
@Suppress("UNCHECKED_CAST")
val customNames = (custom?.get("names") as Map<String, String>?).orEmpty()
@Suppress("UNCHECKED_CAST")
fun customParts(kind: String) = (custom?.get(kind) as List<Map<String, Any?>>?).orEmpty()

/** The Flutter plugins of the standard Mates (MATE-068), name to version. */
val flutterPlugins = ((JsonSlurper().parse(projectDir.resolve("../../flutter/plugins.json")) as Map<*, *>)["plugins"] as List<*>)
  .associate { it as Map<*, *>; it["name"] as String to it["version"] as String }

/** The project of a library in settings.gradle. */
fun projectOf(library: String) = library.replaceFirst(Regex("^@([^/]+)/"), "$1_")

/** The folder apps/tumr-mate, for both. */
val mateFolder = projectDir.resolve("../..").canonicalFile
val flutterVersion = providers.gradleProperty("mateFlutter").get()
val flutterEngine = "1.0.0-" + providers.gradleProperty("mateFlutterEngine").get()

extensions.configure<ApplicationExtension> {
  namespace = "com.tumr.mate"
  compileSdk = androidApi
  providers.gradleProperty("mateBuildTools").orNull?.let { buildToolsVersion = it }
  ndkVersion = "27.1.12297006"
  defaultConfig {
    applicationId = custom?.get("package") as String? ?: "com.tumr.mate"
    manifestPlaceholders["mateName"] = custom?.get("name") as String? ?: "TUMR Mate"
    // Android 11: the oldest with ResourcesLoader, which shows a project's own resources (ADR-12)
    minSdk = 30
    targetSdk = androidApi
    versionCode = 1
    versionName = "0.1.0"
    @Suppress("UNCHECKED_CAST")
    ndk { abiFilters += custom?.get("abis") as List<String>? ?: oneAbi?.let(::listOf) ?: listOf("x86_64", "arm64-v8a") }
    externalNativeBuild {
      cmake {
        val react = modulesFolder.resolve("react-native/ReactAndroid").canonicalPath.replace('\\', '/')
        val modules = modulesFolder.canonicalPath.replace('\\', '/')
        arguments += listOf("-DANDROID_STL=c++_shared", "-DREACT_ANDROID_DIR=$react", "-DMODULES_DIR=$modules")
        if (custom != null) arguments += "-DMATE_CUSTOM=${customFolder.canonicalPath.replace('\\', '/')}/jni"
      }
    }
  }

  sourceSets.getByName("main").java.srcDir(if (custom != null) customFolder.resolve("kotlin") else projectDir.resolve("src/standard/kotlin"))

  // RD-3: the Mate that people get. Signed with Mate's own key, which only the release workflow and
  // its owner have; not debuggable. Its engines are the debug ones: only they take a project's code
  // from the PC (POC-05), so `release` with React Native's and Flutter's release engines is no use.
  signingConfigs {
    create("shipped") {
      System.getenv("MATE_KEYSTORE")?.let { storeFile = file(it) }
      storePassword = System.getenv("MATE_KEYSTORE_PASSWORD")
      keyPassword = storePassword
      keyAlias = "mate"
      storeType = "pkcs12"
    }
  }
  buildTypes {
    create("shipped") {
      initWith(getByName("debug"))
      matchingFallbacks += "debug"
      isDebuggable = false
      isJniDebuggable = false
      signingConfig = signingConfigs.getByName("shipped")
      // MATE-142: React Native's engine here is the debug one, and its C++ classes have more fields
      // than in a release. Mate's own C++ has to be built like it, or every project crashes
      externalNativeBuild { cmake { arguments += "-DCMAKE_BUILD_TYPE=Debug" } }
    }
  }

  // An ordinary app numbers its resources from 0x7f. Mate uses 0x7e, so that a hosted Kotlin or
  // Java app and Mate fit into one process without hiding each other's (POC-06). The older engine has
  // 0x7d: in its process both are there (MATE-139)
  androidResources {
    additionalParameters += listOf("--allow-reserved-package-id", "--package-id", if (olderSdk == null) "0x7e" else "0x7d")
    // Expo puts Mate's own app config here; only the open project's may be found (MATE-017)
    ignoreAssetsPatterns += "!app.config"
  }
  externalNativeBuild {
    cmake {
      path = file("src/main/cpp/CMakeLists.txt")
      if (olderSdk != null) buildStagingDirectory = rootDir.resolve("app/.cxx")
      // a short folder: Windows allows 260 characters per path (TB-33)
      if (custom != null) buildStagingDirectory = rootDir.resolve("../x")
      version = "3.22.1"
    }
  }
  compileOptions {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
  }
  androidResources.generateLocaleConfig = false
  // MATE-047: `en-XA` and `ar-XB` show at once a text that is not in strings.xml, or too long, or not mirrored
  buildTypes.getByName("debug") { isPseudoLocalesEnabled = true }
  // android.util.Log does nothing in unit tests
  testOptions.unitTests.isReturnDefaultValues = true
  buildFeatures {
    compose = true
    prefab = true
  }
  packaging {
    resources {
      excludes += "/META-INF/{AL2.0,LGPL2.1}"
    }
    // MATE-054: Vulkan's own checks for people who write graphics engines, 16 MB, off in every project
    jniLibs.excludes += "**/libVkLayer_khronos_validation.so"
    // Compressed, the file is half as large (82 MB of code become 32, 111 MB of libraries 33);
    // Android unpacks it once, at the install
    dex.useLegacyPackaging = true
    jniLibs.useLegacyPackaging = true
  }
}

kotlin {
  jvmToolchain(17)
}

// the C++ side of a React Native library is generated by its own build first
tasks.matching { it.name.startsWith("configureCMake") || it.name.startsWith("buildCMake") }.configureEach {
  dependsOn(reactNativeLibraries.map { ":${projectOf(it)}:generateCodegenArtifactsFromSchema" })
  dependsOn(customParts("reactNative").filter { it["library"] != null }.map { ":${it["project"]}:generateCodegenArtifactsFromSchema" })
}

// never an unsigned or debug-signed Mate by mistake: an update with another key cannot be installed
tasks.matching { it.name == "packageShipped" }.configureEach {
  doFirst {
    if (System.getenv("MATE_KEYSTORE") == null || System.getenv("MATE_KEYSTORE_PASSWORD") == null) {
      throw GradleException("Mate's release key is missing: MATE_KEYSTORE (file) and MATE_KEYSTORE_PASSWORD (mate-release.yml sets them)")
    }
  }
}

/**
 * MATE-139: a mark of Mate's own code. The pack holds this app too, built with the older engines, and
 * both talk to each other: a pack of other code must not get into a Mate.
 */
fun codeMark(): String {
  val digest = MessageDigest.getInstance("SHA-256")
  val main = projectDir.resolve("src")
  listOf("main/kotlin", "main/res", "main/cpp", "main/AndroidManifest.xml", "standard").flatMap { main.resolve(it).walkTopDown().filter(File::isFile).toList() }
    .sortedBy { it.relativeTo(main).invariantSeparatorsPath }
    // the same on every PC, whatever git does with the ends of lines
    .forEach { digest.update((it.relativeTo(main).invariantSeparatorsPath + "\n" + it.readText().replace("\r\n", "\n")).toByteArray()) }
  return digest.digest().joinToString("") { "%02x".format(it) }
}

/** Makes the pack from the built APK of the older engines. */
abstract class Pack : DefaultTask() {
  @get:InputFile abstract val apk: RegularFileProperty
  @get:Input abstract val sdk: Property<String>
  @get:Input abstract val mark: Property<String>
  @get:OutputDirectory abstract val out: DirectoryProperty

  @TaskAction
  fun make() {
    val dir = out.get().asFile.apply { deleteRecursively(); mkdirs() }
    ZipFile(apk.get().asFile).use { zip ->
      fun bytes(name: String) = zip.getInputStream(zip.getEntry(name)).use { it.readBytes() }
      fun put(name: String, to: String) = dir.resolve(to).apply { parentFile.mkdirs() }.writeBytes(bytes(name))
      val names = zip.entries().asSequence().filter { !it.isDirectory }.map { it.name }.toList()
      names.filter { it.endsWith(".dex") && "/" !in it }.forEach { put(it, it) }
      // Flutter runs in the other processes only
      names.filter { it.startsWith("lib/") && it.substringAfterLast("/") !in setOf("libflutter.so", "libdartjni.so") }.forEach { put(it, it) }
      put("assets/native-modules.json", "native-modules.json")
      names.filter { it.startsWith("assets/notices/") }.forEach { put(it, it.removePrefix("assets/")) }
      // Android maps the table of resources into memory: not compressed, and at a multiple of 4,
      // which it is as the first file (30 bytes of header and 14 of name)
      ZipOutputStream(dir.resolve("res.apk").outputStream().buffered()).use { to ->
        fun add(name: String, stored: Boolean) {
          val data = bytes(name)
          val entry = ZipEntry(name).apply { setTimeLocal(LocalDateTime.of(1981, 1, 1, 1, 1)) }
          if (stored) entry.apply { method = ZipEntry.STORED; size = data.size.toLong(); crc = CRC32().apply { update(data) }.value }
          to.putNextEntry(entry)
          to.write(data)
          to.closeEntry()
        }
        add("resources.arsc", true)
        names.filter { n ->
          n == "AndroidManifest.xml" || n.startsWith("res/") ||
            n.startsWith("assets/") && listOf("flutter_assets/", "notices/").none { n.startsWith("assets/$it") }
        }.forEach { add(it, false) }
      }
    }
    dir.resolve("sdk").writeText(sdk.get())
    dir.resolve("code").writeText(mark.get())
    val digest = MessageDigest.getInstance("SHA-256")
    dir.walkTopDown().filter(File::isFile).sortedBy { it.relativeTo(dir).invariantSeparatorsPath }.forEach { digest.update(it.readBytes()) }
    // by this Mate knows on the phone that it has unpacked this very pack
    dir.resolve("stamp").writeText(digest.digest().joinToString("") { "%02x".format(it) })
  }
}

/** Puts the pack into the assets of the one TUMR Mate, for the phone types this build is for. */
abstract class OlderEngine : DefaultTask() {
  @get:Internal abstract val pack: DirectoryProperty
  @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val files: ConfigurableFileCollection
  @get:Input abstract val mark: Property<String>
  @get:Input abstract val abis: ListProperty<String>
  @get:Input abstract val build: Property<String>
  @get:OutputDirectory abstract val out: DirectoryProperty

  @TaskAction
  fun make() {
    val from = pack.get().asFile
    val code = from.resolve("code").takeIf { it.isFile }?.readText()
    if (code != mark.get()) {
      throw GradleException((if (code == null) "The older engine is missing" else "The older engine was built from other code of Mate") + ": run `gradlew :app:pack` in ${build.get()} first.")
    }
    val to = out.get().asFile.apply { deleteRecursively() }.resolve("older")
    from.walkTopDown().filter(File::isFile).forEach { f ->
      val name = f.relativeTo(from).invariantSeparatorsPath
      // the notices are in Mate's own list
      if (name.startsWith("notices/") || name == "code" || name.startsWith("lib/") && name.split("/")[1] !in abis.get()) return@forEach
      f.copyTo(to.resolve(name))
    }
    abis.get().forEach { if (!to.resolve("lib/$it").isDirectory) throw GradleException("The older engine has no libraries for $it.") }
  }
}

/** The files Mate's engines need, made from the versions this build links, so they cannot differ. */
abstract class EngineAssets : DefaultTask() {
  @get:Input abstract val flutterVersion: Property<String>
  @get:Input abstract val flutterEngine: Property<String>
  @get:Input abstract val libraries: ListProperty<String>
  /** A custom Mate's own parts with their versions. */
  @get:Input abstract val added: MapProperty<String, String>
  @get:Input abstract val custom: Property<Boolean>
  @get:Internal abstract val flutterSdks: ListProperty<File>
  @get:Internal abstract val nodeModules: DirectoryProperty
  @get:InputFile abstract val lock: RegularFileProperty
  @get:OutputDirectory abstract val out: DirectoryProperty

  @TaskAction
  fun make() {
    val dir = out.get().asFile.apply { deleteRecursively(); mkdirs() }

    // TUMR reads this list: `tumr mate status` and the check before a project is opened
    val modules = nodeModules.get().asFile
    fun version(name: String): String? {
      val file = listOf("expo/node_modules/$name", name).map { modules.resolve("$it/package.json") }.firstOrNull { it.isFile }
      // AP-31: an older Expo SDK in a custom Mate does not have all of them
      if (file == null && custom.get()) return null
      if (file == null) throw GradleException("$name is not in node_modules")
      return (JsonSlurper().parse(file) as Map<*, *>)["version"] as String
    }
    // Expo's modules and the libraries of React Native projects that this Mate links
    val names = listOf(
      "@expo/dom-webview", "@expo/log-box", "@expo/ui", "expo", "expo-asset", "expo-audio", "expo-blur", "expo-camera",
      "expo-clipboard", "expo-constants", "expo-crypto", "expo-device", "expo-file-system", "expo-font", "expo-haptics",
      "expo-image", "expo-image-loader", "expo-image-picker", "expo-keep-awake", "expo-linear-gradient", "expo-linking",
      "expo-localization", "expo-location", "expo-modules-core", "expo-router", "expo-secure-store", "expo-sensors",
      "expo-splash-screen", "expo-sqlite", "expo-status-bar", "expo-system-ui", "expo-video", "expo-web-browser",
    ) + libraries.get()
    val list = linkedMapOf("react-native" to version("react-native")!!, "flutter" to flutterVersion.get())
    names.forEach { n -> version(n)?.let { list[n] = it } }
    list += added.get()
    dir.resolve("native-modules.json").writeText(JsonOutput.prettyPrint(JsonOutput.toJson(list)) + "\n")

    // Flutter's Dart VM needs its start data, which belongs to the Flutter version, not to a project
    val sdk = flutterSdks.get().firstOrNull { it.resolve("bin/cache/engine.stamp").let { f -> f.isFile && f.readText().trim() == flutterEngine.get() } }
      ?: throw GradleException(
        "Flutter ${flutterVersion.get()} not found. Install it with TUMR (run a Flutter project once), or set " +
          "FLUTTER_ROOT or -PmateFlutterSdk=<folder> to that version.",
      )
    val flutter = dir.resolve("flutter_assets").apply { mkdirs() }
    val engine = sdk.resolve("bin/cache/artifacts/engine/windows-x64")
    engine.resolve("isolate_snapshot.bin").copyTo(flutter.resolve("isolate_snapshot_data"))
    engine.resolve("vm_isolate_snapshot.bin").copyTo(flutter.resolve("vm_snapshot_data"))
    // Flutter looks for this file when it starts; FlutterEngines.kt points it at the project
    flutter.resolve("kernel_blob.bin").writeText("placeholder\n")
    // the first ten characters are in the header of every project's kernel
    flutter.resolve("sdk_hash").writeText(sdk.resolve("bin/cache/dart-sdk/revision").readText().trim().take(10))
  }
}

/**
 * The notices Mate shows: every library in the APK with its licence, from ../notices (checked by hand)
 * and the versions this build links. A library nobody has checked stops the build (MATE-045).
 */
abstract class Notices : DefaultTask() {
  /** `group:name:version` of the libraries, `:name` of the linked Expo modules. */
  @get:Input abstract val linked: SetProperty<String>
  @get:InputDirectory @get:PathSensitive(PathSensitivity.RELATIVE) abstract val checked: DirectoryProperty
  /** Mate's own licence, shown before the others. */
  @get:InputFile @get:PathSensitive(PathSensitivity.NONE) abstract val own: RegularFileProperty
  @get:Input abstract val flutterVersion: Property<String>
  @get:Internal abstract val flutterSdks: ListProperty<File>
  /** A custom Mate stays on its owner's devices: what its projects bring is named, not checked. */
  @get:Input abstract val custom: Property<Boolean>
  /** MATE-139: the notices of the older engine, which is inside too. */
  @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val older: ConfigurableFileCollection
  @get:OutputDirectory abstract val out: DirectoryProperty

  private fun fits(rule: String, name: String) = if (rule.endsWith("*")) name.startsWith(rule.dropLast(1)) else name == rule

  @TaskAction
  fun make() {
    val from = checked.get().asFile
    val dir = out.get().asFile.resolve("notices").apply { deleteRecursively(); mkdirs() }
    val sdk = flutterSdks.get().first { it.resolve("bin/cache/pkg/sky_engine/LICENSE").isFile }
    @Suppress("UNCHECKED_CAST")
    val parts = (JsonSlurper().parse(from.resolve("notices.json")) as Map<String, Any>)["parts"] as List<Map<String, Any>>
    val left = linked.get().toMutableSet()
    val list = parts.mapNotNull { part ->
      val mine = linked.get().filter { lib ->
        val key = if (lib.startsWith(":")) "projects" else "modules"
        (part[key] as? List<*>).orEmpty().any { fits(it as String, lib.removePrefix(":").substringBefore(":")) }
      }
      left -= mine.toSet()
      if (mine.isEmpty() && "in" !in part) return@mapNotNull null // only in the other standard Mate
      val versions = mine.filter { !it.startsWith(":") }.map { it.substringAfterLast(":") }.distinct()
      val text = part["text"] as String
      if (text == "flutter") {
        dir.resolve("flutter.txt").writeText(sdk.resolve("LICENSE").readText() + "\n\n" + sdk.resolve("bin/cache/pkg/sky_engine/LICENSE").readText())
      } else {
        from.resolve("texts/$text.txt").copyTo(dir.resolve("$text.txt"), overwrite = true)
      }
      val version = if (text == "flutter") flutterVersion.get() else versions.singleOrNull() ?: ""
      linkedMapOf("name" to part["name"], "version" to version, "in" to (part["in"] ?: ""), "licence" to part["licence"], "text" to text)
    }
    // what is inside a library goes with it
    val names = list.map { it["name"] }
    val shown = list.filter { p -> parts.none { it["name"] == p["in"] } || p["in"] in names }
    if (left.isNotEmpty() && !custom.get()) {
      throw GradleException("No licence checked for ${left.sorted().joinToString()}. Look it up and add it to apps/tumr-mate/notices/notices.json.")
    }
    // one line per paragraph and list item: a phone is narrower than the file
    val text = own.get().asFile.readText().replace("\r\n", "\n")
    dir.resolve("tumr-mate.txt").writeText(text.replace(Regex("(?<=\\S)\\n(?!\\n|- |[a-z]\\) ) *"), " "))
    val brought = if (left.isEmpty()) emptyList() else {
      dir.resolve("custom.txt").writeText("Added by \"tumr mate build\" for your own projects. Each part has the licence of its package.\n\n" + left.sorted().joinToString("\n") { it.removePrefix(":") } + "\n")
      listOf(linkedMapOf("name" to "Parts of your projects", "version" to "", "in" to "", "licence" to "their own", "text" to "custom"))
    }
    @Suppress("UNCHECKED_CAST")
    val more = older.files.find { it.name == "index.json" }?.let { JsonSlurper().parse(it) as List<Map<String, Any>> }.orEmpty()
    older.files.filter { it.name.endsWith(".txt") && !dir.resolve(it.name).exists() }.forEach { it.copyTo(dir.resolve(it.name)) }
    // the same library in both: one line with both versions
    val both = shown.map { p ->
      val versions = listOf(p["version"], more.find { it["name"] == p["name"] }?.get("version")).filter { it != null && it != "" }.distinct()
      p + ("version" to versions.joinToString(", "))
    } + more.filter { m -> shown.none { it["name"] == m["name"] } }
    dir.resolve("index.json").writeText(JsonOutput.toJson(both + brought))
  }
}

/** Where Flutter can be: named by hand, or where TUMR installs it (`toolchains_dir` of its config). */
fun flutterSdks(): List<File> {
  val tumr = File(System.getenv("TUMR_HOME") ?: "${System.getProperty("user.home")}/.tumr")
  val toolchains = tumr.resolve("config.toml").takeIf { it.isFile }?.readLines()
    ?.firstNotNullOfOrNull { Regex("""^\s*toolchains_dir\s*=\s*["'](.+?)["']""").find(it)?.groupValues?.get(1)?.replace("\\\\", "\\") }
  return listOfNotNull(
    providers.gradleProperty("mateFlutterSdk").orNull?.let(::File),
    System.getenv("FLUTTER_ROOT")?.let(::File),
    toolchains?.let { File(it, "flutter/$flutterVersion") },
    tumr.resolve("flutter/$flutterVersion"),
  )
}

val engineAssets = tasks.register<EngineAssets>("engineAssets") {
  flutterVersion = project.providers.gradleProperty("mateFlutter")
  flutterEngine = project.providers.gradleProperty("mateFlutterEngine")
  flutterSdks = flutterSdks()
  nodeModules = modulesFolder
  libraries = reactNativeLibraries + "@react-native-masked-view/masked-view"
  custom = customFolder.resolve("parts.json").isFile
  added = flutterPlugins.mapKeys { "flutter:${it.key}" } + customNames
  lock = rootDir.resolve("../package-lock.json")
}

/** Where the older build leaves its pack, and the newest one takes it from. */
val packFolder = mateFolder.resolve("pack")
/** A custom Mate has only its own engines. */
val carriesOlder = olderSdk == null && custom == null
val olderFolder = "apps/tumr-mate/" + mateFolder.listFiles().orEmpty().filter { it.name.startsWith("sdk") }.joinToString { it.name } + "/android"

androidComponents {
  onVariants { variant ->
    if (carriesOlder) {
      val older = tasks.register<OlderEngine>("${variant.name}OlderEngine") {
        pack = packFolder
        files.from(fileTree(packFolder))
        mark = codeMark()
        abis = oneAbi?.let(::listOf) ?: listOf("x86_64", "arm64-v8a")
        build = olderFolder
      }
      variant.sources.assets?.addGeneratedSourceDirectory(older, OlderEngine::out)
    }
    // debug: only its engines take a project's code from the PC, as in every Mate (see `shipped`)
    if (olderSdk != null && variant.name == "debug") {
      tasks.register<Pack>("pack") {
        group = "build"
        description = "Makes the older engine that TUMR Mate carries (MATE-139)"
        dependsOn("assembleDebug")
        apk = layout.buildDirectory.file("outputs/apk/debug/app-debug.apk")
        sdk = olderSdk
        mark = codeMark()
        out = packFolder
      }
    }
    variant.sources.assets?.addGeneratedSourceDirectory(engineAssets, EngineAssets::out)
    val libraries = variant.runtimeConfiguration.incoming.resolutionResult.rootComponent.map { root ->
      val seen = linkedSetOf<ResolvedComponentResult>()
      fun walk(c: ResolvedComponentResult) {
        if (seen.add(c)) c.dependencies.filterIsInstance<ResolvedDependencyResult>().forEach { walk(it.selected) }
      }
      walk(root)
      seen.minus(root).map { c ->
        when (val id = c.id) {
          is ModuleComponentIdentifier -> "${id.group}:${id.module}:${id.version}"
          is ProjectComponentIdentifier -> ":" + id.projectName
          else -> id.displayName
        }
      }
    }
    val notices = tasks.register<Notices>("${variant.name}Notices") {
      linked = libraries
      checked = mateFolder.resolve("notices")
      own = mateFolder.resolve("LICENSE")
      flutterVersion = project.providers.gradleProperty("mateFlutter")
      flutterSdks = flutterSdks()
      custom = customFolder.resolve("parts.json").isFile
      if (carriesOlder) older.from(fileTree(packFolder.resolve("notices")))
    }
    variant.sources.assets?.addGeneratedSourceDirectory(notices, Notices::out)
  }
}

dependencies {
  implementation(platform(libs.androidx.compose.bom))
  implementation(libs.androidx.compose.ui)
  implementation(libs.androidx.compose.material3)
  implementation(libs.androidx.activity.compose)
  implementation(libs.androidx.appcompat)
  implementation(libs.androidx.core.ktx)
  implementation(libs.androidx.lifecycle.runtime.compose)

  // React Native as plain libraries, without its Gradle plugin; Expo's modules from settings.gradle
  implementation(libs.react.android)
  implementation(libs.hermes.android)
  implementation(project(":expo"))
  reactNativeLibraries.forEach { implementation(project(":${projectOf(it)}")) }
  implementation(project(":react-native-masked-view_masked-view")) // no C++ of its own
  val projects = flutterPlugins.keys.map { "flutter-$it" } + (customParts("reactNative") + customParts("flutter")).map { it["project"] as String }
  projects.distinct().forEach { implementation(project(":$it")) }

  // Flutter's debug engine as plain libraries
  implementation("io.flutter:flutter_embedding_debug:$flutterEngine")
  implementation("io.flutter:x86_64_debug:$flutterEngine")
  implementation("io.flutter:arm64_v8a_debug:$flutterEngine")

  testImplementation(libs.junit)
  testImplementation(libs.json) // android.jar has only its outline
}

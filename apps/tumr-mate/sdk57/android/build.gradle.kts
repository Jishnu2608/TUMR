import com.android.build.api.dsl.LibraryExtension
import com.android.build.api.variant.LibraryAndroidComponentsExtension
import java.util.Properties

plugins {
  alias(libs.plugins.android.application) apply false
  alias(libs.plugins.android.library) apply false
  alias(libs.plugins.kotlin.android) apply false
  alias(libs.plugins.compose.compiler) apply false
  id("expo-root-project")
  id("com.facebook.react.rootproject")
}

// The versions come from the packages in ../node_modules, so they cannot differ from them
val packages = rootDir.resolve("../node_modules").canonicalFile
fun property(file: String, key: String): String? = Properties().apply { packages.resolve(file).inputStream().use { load(it) } }.getProperty(key)
val reactNative: String = property("react-native/ReactAndroid/gradle.properties", "VERSION_NAME")!!
// React Native up to 0.86 names two; Hermes V1 is the one it uses since 0.84
val hermes: String = "react-native/sdks/hermes-engine/version.properties".let {
  property(it, "HERMES_V1_VERSION_NAME").takeIf { reactNative.split(".")[1].toInt() >= 84 } ?: property(it, "HERMES_VERSION_NAME")!!
}

allprojects {
  repositories {
    google()
    mavenCentral()
    maven("https://storage.googleapis.com/download.flutter.io")
    // expo-blur's BlurView, as in every Expo app; only libraries of GitHub projects come from here
    maven("https://www.jitpack.io") { content { includeGroupByRegex("com\\.github\\..*") } }
  }
  // Expo's libraries ask for React Native without a version
  configurations.configureEach {
    resolutionStrategy.eachDependency {
      if (requested.group == "com.facebook.react" && requested.name in listOf("react-android", "react-native")) {
        useTarget("com.facebook.react:react-android:$reactNative")
      }
      if (requested.name == "hermes-android") useTarget("com.facebook.hermes:hermes-android:$hermes")
    }
  }
}

// What React Native's app plugin would tell the linked libraries
extra["compileSdkVersion"] = 36
extra["targetSdkVersion"] = 36
extra["minSdkVersion"] = 30
extra["buildToolsVersion"] = "36.0.0"
extra["ndkVersion"] = "27.1.12297006"
extra["kotlinVersion"] = libs.versions.kotlin.get()
extra["REACT_NATIVE_NODE_MODULES_DIR"] = packages.resolve("react-native").path
subprojects {
  pluginManager.withPlugin("com.android.library") {
    extensions.configure<LibraryExtension> { buildToolsVersion = "36.0.0" }
    extensions.configure<LibraryAndroidComponentsExtension> {
      finalizeDsl {
        it.compileOptions.sourceCompatibility = JavaVersion.VERSION_17
        it.compileOptions.targetCompatibility = JavaVersion.VERSION_17
      }
    }
  }
}

// TMW-05: the Flutter plugins of a custom Mate. Flutter's own Gradle plugin would do this in an app
subprojects {
  if (name.startsWith("flutter-")) {
    extensions.create("flutter", MateFlutterValues::class.java, 36)
    // the plugin lies in Dart's package folder, which belongs to every project of the PC
    layout.buildDirectory = rootDir.resolve("build/$name")
    // Expo's libraries need the Android plugin's built-in Kotlin off for the whole build; newer
    // Flutter plugins expect it on
    pluginManager.withPlugin("com.android.library") {
      if (!pluginManager.hasPlugin("org.jetbrains.kotlin.android")) pluginManager.apply("org.jetbrains.kotlin.android")
    }
    // some name an older Android than the libraries they get here need; the release build checks that
    pluginManager.withPlugin("com.android.library") {
      extensions.configure<LibraryAndroidComponentsExtension> { finalizeDsl { if ((it.compileSdk ?: 0) < 36) it.compileSdk = 36 } }
    }
    val core = rootProject.libs.androidx.core.ktx
    // plugins use each other's classes, as named in their pubspec.yaml
    val needs = Regex("(?ms)^dependencies:\\s*\\n(.*?)(?=^\\S|\\z)").find(projectDir.resolve("../pubspec.yaml").readText().replace("\r\n", "\n"))
      ?.let { d -> Regex("(?m)^  (\\w+):").findAll(d.groupValues[1]).map { ":flutter-" + it.groupValues[1] }.toList() }.orEmpty()
    afterEvaluate {
      needs.filter { rootProject.findProject(it) != null }.forEach { dependencies.add("api", project(it)) }
      dependencies.add("compileOnly", "io.flutter:flutter_embedding_debug:1.0.0-" + providers.gradleProperty("mateFlutterEngine").get())
      // some name only an old one, although they use newer parts. Not compile-only: the Android plugin
      // compiles against the versions of the run-time classpath
      dependencies.add("implementation", core)
    }
  }
}

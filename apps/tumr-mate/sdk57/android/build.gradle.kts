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
// React Native up to 0.86 names two; Hermes V1 is the one it uses
val hermes: String = "react-native/sdks/hermes-engine/version.properties".let { property(it, "HERMES_V1_VERSION_NAME") ?: property(it, "HERMES_VERSION_NAME")!! }

allprojects {
  repositories {
    google()
    mavenCentral()
    maven("https://storage.googleapis.com/download.flutter.io")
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

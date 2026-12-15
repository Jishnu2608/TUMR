plugins {
  alias(libs.plugins.android.application) apply false
  alias(libs.plugins.android.library) apply false
  alias(libs.plugins.kotlin.android) apply false
  alias(libs.plugins.compose.compiler) apply false
  alias(libs.plugins.kotlin.serialization) apply false
  id("expo-root-project")
  id("com.facebook.react.rootproject")
}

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
        useTarget("com.facebook.react:react-android:0.88.1")
      }
      if (requested.name == "hermes-android") useTarget("com.facebook.hermes:hermes-android:260318099.0.5")
    }
  }
}

// POC-17: what React Native's and Flutter's own Gradle plugins give the libraries of an app
extra["compileSdkVersion"] = 37
extra["targetSdkVersion"] = 37
extra["minSdkVersion"] = 24
extra["kotlinVersion"] = "2.2.0"
extra["webkitVersion"] = "1.14.0"
extra["ndkVersion"] = "27.1.12297006"
subprojects {
  if (name.startsWith("flutter-")) {
    extensions.create("flutter", MateFlutterValues::class.java)
    // Expo's libraries need AGP's built-in Kotlin off (gradle.properties) for the whole build; newer
    // Flutter plugins expect it on. They get the Kotlin plugin applied for them instead.
    pluginManager.withPlugin("com.android.library") {
      if (!pluginManager.hasPlugin("org.jetbrains.kotlin.android")) pluginManager.apply("org.jetbrains.kotlin.android")
    }
    afterEvaluate {
      dependencies.add("compileOnly", "io.flutter:flutter_embedding_debug:1.0.0-371f77202a73e8dff57a8b3bff75bca55c090aee")
    }
  }
}

// React Native's app plugin would do this: one Java level for every linked library
subprojects {
  pluginManager.withPlugin("com.android.library") {
    extensions.configure<com.android.build.api.variant.LibraryAndroidComponentsExtension> {
      finalizeDsl {
        it.compileOptions.sourceCompatibility = JavaVersion.VERSION_17
        it.compileOptions.targetCompatibility = JavaVersion.VERSION_17
      }
    }
  }
}

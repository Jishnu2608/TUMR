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

plugins {
  alias(libs.plugins.android.application)
  alias(libs.plugins.kotlin.android)
  alias(libs.plugins.compose.compiler)
  alias(libs.plugins.kotlin.serialization)
}

android {
  namespace = "com.tumr.mate.poc"
  compileSdk = 37
  defaultConfig {
    applicationId = "com.tumr.mate.poc"
    minSdk = 24
    targetSdk = 37
    versionCode = 1
    versionName = "1.0"
    ndk { abiFilters += listOf("x86_64", "arm64-v8a") }
    externalNativeBuild {
      cmake {
        val sample = rootDir.resolve("../../../sample-app/sample-react-native/node_modules/react-native/ReactAndroid")
        arguments += listOf("-DANDROID_STL=c++_shared", "-DREACT_ANDROID_DIR=${sample.canonicalPath.replace('\\', '/')}")
      }
    }
  }

  // POC-06: an ordinary app numbers its resources from 0x7f. Mate uses 0x7e, so that both fit into
  // one process without hiding each other (needs Android 8)
  androidResources {
    additionalParameters += listOf("--allow-reserved-package-id", "--package-id", "0x7e")
  }
  ndkVersion = "27.1.12297006"
  externalNativeBuild {
    cmake {
      path = file("src/main/cpp/CMakeLists.txt")
      version = "3.22.1"
    }
  }

  buildTypes {
    release {
      isMinifyEnabled = false
      proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
    }
  }
  compileOptions {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
  }
  buildFeatures {
    compose = true
    prefab = true
    aidl = false
    buildConfig = false
    shaders = false
  }

  packaging {
    resources {
      excludes += "/META-INF/{AL2.0,LGPL2.1}"
    }
  }
}

kotlin {
  jvmToolchain(17)
}

dependencies {
  val composeBom = platform(libs.androidx.compose.bom)
  implementation(composeBom)
  androidTestImplementation(composeBom)

  // Core Android dependencies
  implementation(libs.androidx.core.ktx)
  implementation(libs.androidx.lifecycle.runtime.ktx)
  implementation(libs.androidx.activity.compose)

  // Arch Components
  implementation(libs.androidx.lifecycle.runtime.compose)
  implementation(libs.androidx.lifecycle.viewmodel.compose)

  // Compose
  implementation(libs.androidx.compose.ui)
  implementation(libs.androidx.compose.ui.tooling.preview)
  implementation(libs.androidx.compose.material3)
  // Tooling
  debugImplementation(libs.androidx.compose.ui.tooling)
  // Instrumented tests
  androidTestImplementation(libs.androidx.compose.ui.test.junit4)
  debugImplementation(libs.androidx.compose.ui.test.manifest)

  // Local tests: jUnit, coroutines, Android runner
  testImplementation(libs.junit)
  testImplementation(libs.kotlinx.coroutines.test)

  // Instrumented tests: jUnit rules and runners
  androidTestImplementation(libs.androidx.test.core)
  androidTestImplementation(libs.androidx.test.ext.junit)
  androidTestImplementation(libs.androidx.test.runner)
  androidTestImplementation(libs.androidx.test.espresso.core)

  // POC-03: React Native as plain libraries, without its Gradle plugin
  implementation(libs.react.android)
  implementation(libs.hermes.android)
  // POC-04: Expo Modules, linked in settings.gradle.kts
  implementation(project(":expo"))
  implementation(libs.androidx.appcompat)

  // POC-05: Flutter's engine as plain libraries; the version is the engine of Flutter 3.50.0
  val flutterEngine = "1.0.0-371f77202a73e8dff57a8b3bff75bca55c090aee"
  debugImplementation("io.flutter:flutter_embedding_debug:$flutterEngine")
  debugImplementation("io.flutter:x86_64_debug:$flutterEngine")
  debugImplementation("io.flutter:arm64_v8a_debug:$flutterEngine")

  // Navigation
  implementation(libs.androidx.navigation3.ui)
  implementation(libs.androidx.navigation3.runtime)
  implementation(libs.androidx.lifecycle.viewmodel.navigation3)
}

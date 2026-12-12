import groovy.json.JsonSlurper

plugins { alias(libs.plugins.android.application) }

// POC-16. The values Firebase needs come from google-services.json (not in git), without Google's
// Gradle plugin. Firebase itself reads them as these text resources.
// read through Gradle, so that a new file is noticed (a plain file read was cached: POC-16 tested old values)
val google = providers.fileContents(layout.projectDirectory.file("google-services.json")).asText.orNull?.let { JsonSlurper().parseText(it) as Map<*, *> }

android {
  namespace = "com.tumr.matetest"
  compileSdk = 37
  defaultConfig {
    applicationId = "com.tumr.matetest"
    minSdk = 30
    targetSdk = 36
    versionCode = 1
    versionName = "1.0"
    if (google != null) {
      val project = google["project_info"] as Map<*, *>
      val client = (google["client"] as List<*>).map { it as Map<*, *> }.first {
        ((it["client_info"] as Map<*, *>)["android_client_info"] as Map<*, *>)["package_name"] == "com.tumr.matetest"
      }
      val web = (client["oauth_client"] as List<*>).map { it as Map<*, *> }.firstOrNull { it["client_type"].toString() == "3" }
      resValue("string", "google_app_id", (client["client_info"] as Map<*, *>)["mobilesdk_app_id"].toString())
      resValue("string", "gcm_defaultSenderId", project["project_number"].toString())
      resValue("string", "project_id", project["project_id"].toString())
      resValue("string", "google_api_key", ((client["api_key"] as List<*>).first() as Map<*, *>)["current_key"].toString())
      resValue("string", "default_web_client_id", web?.get("client_id")?.toString() ?: "missing")
    }
  }
  buildFeatures { resValues = true }
  compileOptions { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }
}

dependencies {
  // versions are set when the owner has approved the download
  implementation("com.google.firebase:firebase-messaging:${property("firebaseMessaging")}")
  implementation("androidx.credentials:credentials:${property("credentials")}")
  implementation("androidx.credentials:credentials-play-services-auth:${property("credentials")}")
  implementation("com.google.android.libraries.identity.googleid:googleid:${property("googleid")}")
}

package com.tumr.mate.poc

import android.content.Context
import android.os.Build
import org.json.JSONArray
import java.io.File

data class Project(
  val id: String,
  val name: String,
  val framework: String,
  val url: String = "",
  /** React Native: the entry file and the component it registers. */
  val entry: String = "",
  val component: String = "",
  /** The entry's path on the dev server. */
  val devEntry: String = entry,
  /** Kotlin, Java: the activity to start, if it is not `MainActivity`. */
  val activity: String = "",
)

/** The projects Mate knows, read from `files/projects.json` (copied from the APK at every start of this POC). */
class ProjectRegistry(private val context: Context) {
  /** The PC: the emulator has a special address for it; a phone reaches it through `adb reverse`. */
  private val devHost = if (Build.MODEL.startsWith("sdk_gphone")) "10.0.2.2" else "localhost"
  private val file = File(context.filesDir, "projects.json")

  fun load(): List<Project> {
    context.assets.open("projects.json").use { input ->
      file.outputStream().use { input.copyTo(it) }
    }
    // POC-13: projects TUMR has sent
    val received = File(context.filesDir, "received").listFiles().orEmpty().map { File(it, "project.json") }.filter { it.exists() }
    return (listOf(file) + received).flatMap { read(JSONArray(it.readText())) }
  }

  private fun read(array: JSONArray) =
    List(array.length()) { i ->
      val o = array.getJSONObject(i)
      Project(
        o.getString("id"), o.getString("name"), o.getString("framework"),
        o.optString("url").replace("10.0.2.2", devHost), o.optString("entry"), o.optString("component"),
        o.optString("devEntry", o.optString("entry")), o.optString("activity"),
      )
    }
}

package com.tumr.mate.data

import android.content.Context
import android.util.Base64
import android.util.Log
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.io.IOException

/** What runs a project; [wire] is its name in the Mate link. */
enum class Engine(val wire: String) {
  WEB("web"),
  REACT_NATIVE("rn"),
  FLUTTER("dart"),
  APK("apk"),
  ;

  internal val isFile get() = this == APK || this == FLUTTER
}

/** A project TUMR has sent. */
data class Project(
  val id: String,
  val name: String,
  val engine: Engine,
  /** The dev server as this device reaches it (web, React Native, Expo). */
  val url: String,
  /** React Native: the entry's path on the dev server. */
  val entry: String,
  /** React Native: the component the entry registers. */
  val component: String,
  /** Kotlin and Java: the screen to open, its class name or the last part of it; empty: `MainActivity`. */
  val activity: String = "",
  /** MATE-050: a finished copy that runs without the PC (web, React Native, Expo); [entry] is its first file. */
  val demo: Boolean = false,
  /** MATE-139: React Native and Expo: the Expo SDK of the older engine, when it needs that one ([com.tumr.mate.engine.Older]). */
  val sdk: String = "",
) {
  /** TUMR sends the project as a file; the others come from the dev server. */
  val needsFile get() = engine.isFile || demo

  fun toJson(): JSONObject = JSONObject().put("id", id).put("name", name).put("framework", engine.wire)
    .put("url", url).put("entry", entry).put("component", component).put("activity", activity).put("demo", demo).put("sdk", sdk)

  companion object {
    /** Where a demo's files are in the project's folder. */
    const val DEMO = "demo"
    private val ID = Regex("[a-z0-9-]{1,60}")

    /** Throws [IllegalArgumentException] or [JSONException] when it is not a usable project. */
    fun from(o: JSONObject): Project {
      val id = o.getString("id")
      require(ID.matches(id)) { "bad project id" }
      val engine = o.getString("framework")
      return Project(
        id,
        o.getString("name"),
        requireNotNull(Engine.entries.find { it.wire == engine }) { "unknown framework $engine" },
        o.optString("url"),
        o.optString("entry", "index"),
        o.optString("component"),
        o.optString("activity"),
        o.optBoolean("demo"),
        o.optString("sdk"),
      )
    }
  }
}

/** Mate's own files. Everything else in the app's data folder belongs to the project in place. */
val Context.mateDir: File get() = File(dataDir, "mate").apply { mkdirs() }

/** The projects on this device; [broken] are the IDs of those that cannot be read. */
data class ProjectList(val projects: List<Project>, val broken: List<String>)

/** What TUMR has sent, each project with its description and its files. */
class Projects(context: Context) {
  private val disk = Disk()
  val folders = ProjectFolders(context.mateDir, disk)

  fun folder(id: String) = folders.folder(id)

  /** The newest first. One broken project never hides the others. */
  fun all(): ProjectList {
    val (good, broken) = folders.ids().map { it to find(it) }.partition { it.second != null }
    return ProjectList(
      good.mapNotNull { it.second }.sortedByDescending { File(folder(it.id), DESCRIPTION).lastModified() },
      broken.map { it.first },
    )
  }

  fun find(id: String): Project? = try {
    Project.from(JSONObject(File(folder(id), DESCRIPTION).readText())).also { require(it.id == id) { "another project's description" } }
  } catch (e: IOException) {
    unreadable(id, e)
  } catch (e: JSONException) {
    unreadable(id, e)
  } catch (e: IllegalArgumentException) {
    unreadable(id, e)
  }

  fun describe(folder: File, project: Project) = disk.write(File(folder, DESCRIPTION), project.toJson().toString())

  /** MATE-056: the hash of the file a project came as, so that TUMR does not send it again. */
  fun remember(folder: File, sha256: String) = disk.write(File(folder, HASH), sha256)

  fun hashes(): Map<String, String> = folders.ids().mapNotNull { id ->
    runCatching { id to File(folder(id), HASH).readText() }.getOrNull()
  }.toMap()

  /** It is the last one that was open: the first in the list. */
  fun opened(id: String) {
    File(folder(id), DESCRIPTION).setLastModified(System.currentTimeMillis())
  }

  /** Expo: the project's own app config, where `expo-constants` looks for an app's (MATE-017). */
  fun configure(folder: File, config: String) {
    if (config.isNotEmpty()) File(folder, CONFIG).apply { parentFile!!.mkdirs() }.writeText(config)
  }

  /** MATE-170: the project's own icon, a PNG that TUMR sends as text; empty: it has none (any more). */
  fun picture(folder: File, icon: String) {
    val file = File(folder, ICON)
    val png = runCatching { Base64.decode(icon, Base64.DEFAULT) }.getOrNull()?.takeIf { it.isNotEmpty() }
    if (png == null) file.delete() else file.writeBytes(png)
  }

  /** Its name and icon of now; its place in the list stays, which is when it was open last. */
  fun look(id: String, name: String, icon: String) {
    val project = find(id) ?: return
    val folder = folder(id)
    if (project.name != name) {
      val file = File(folder, DESCRIPTION)
      val last = file.lastModified()
      describe(folder, project.copy(name = name))
      file.setLastModified(last)
    }
    picture(folder, icon)
  }

  fun icon(id: String) = File(folder(id), ICON)

  private fun unreadable(id: String, e: Exception): Project? {
    Log.w("Mate", "project $id cannot be read: ${e.message}")
    return null
  }

  private companion object {
    const val DESCRIPTION = "project.json"
    const val HASH = "sha256"
    const val ICON = "icon.png"
    const val CONFIG = "assets/app.config"
  }
}

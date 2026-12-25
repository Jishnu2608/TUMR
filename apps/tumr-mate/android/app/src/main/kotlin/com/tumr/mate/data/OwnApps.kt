package com.tumr.mate.data

import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.io.IOException

/** A project that TUMR has also installed as its own app ("Full"). Mate knows it only from TUMR. */
data class OwnApp(val id: String, val name: String, val engine: Engine, val packageName: String, val activity: String) {
  fun toJson(): JSONObject = JSONObject().put("id", id).put("name", name).put("framework", engine.wire)
    .put("package", packageName).put("activity", activity)

  companion object {
    fun from(o: JSONObject) = OwnApp(
      o.getString("id"),
      o.getString("name"),
      Engine.entries.find { it.wire == o.optString("framework") } ?: Engine.APK,
      o.getString("package"),
      o.getString("activity"),
    )
  }
}

/** One line of Mate's list: a project in Mate, its own app, or both. */
data class Entry(val id: String, val name: String, val engine: Engine, val project: Project?, val own: OwnApp?, val way: Way) {
  companion object {
    /** Those in Mate first, the last used on top; then those that are only installed. */
    fun all(projects: List<Project>, own: List<OwnApp>, way: (String) -> Way?): List<Entry> {
      val apps = own.associateBy { it.id }
      val both = projects.map { p ->
        val app = apps[p.id]
        Entry(p.id, p.name, p.engine, p, app, if (app == null) Way.MATE else way(p.id) ?: Way.MATE)
      }
      val known = projects.mapTo(HashSet()) { it.id }
      return both + own.filter { it.id !in known }.map { Entry(it.id, it.name, it.engine, null, it, Way.OWN) }
    }
  }
}

/** What a tap in the list opens. */
enum class Way { MATE, OWN }

/**
 * Mate's memory about its projects, in files of its own: which ones are installed as their own app,
 * which way was used last, and the limits after which a person chose to stay (MATE-040, MATE-042).
 */
class Memory(mate: File, private val disk: Disk = Disk()) {
  private val apps = File(mate, "own-apps.json")
  private val ways = File(mate, "ways.json")
  private val stays = File(mate, "stays.json")
  private val grants = File(mate, "grants.json")

  fun ownApps(): List<OwnApp> = try {
    val all = JSONArray(apps.readText())
    (0 until all.length()).map { OwnApp.from(all.getJSONObject(it)) }
  } catch (_: IOException) {
    emptyList()
  } catch (_: JSONException) {
    emptyList()
  }

  /** TUMR sends the whole list each time: nothing can go stale. */
  fun setOwnApps(list: List<OwnApp>) = disk.write(apps, JSONArray(list.map(OwnApp::toJson)).toString())

  fun removed(id: String) = setOwnApps(ownApps().filter { it.id != id })

  fun way(id: String): Way? = Way.entries.find { it.name == read(ways).optString(id) }

  fun went(id: String, way: Way) = disk.write(ways, read(ways).put(id, way.name).toString())

  /** Whether a person has chosen to stay in Mate after this limit of the project. */
  fun stayed(id: String, limit: String) = read(stays).optJSONArray(id)?.let { a -> (0 until a.length()).any { a.getString(it) == limit } } == true

  fun stay(id: String, limit: String) {
    if (stayed(id, limit)) return
    val all = read(stays)
    disk.write(stays, all.put(id, (all.optJSONArray(id) ?: JSONArray()).put(limit)).toString())
  }

  /** What a web project may use in Mate: `camera`, `microphone` (MATE-067). Only a yes is kept. */
  fun allowed(id: String): Set<String> = read(grants).optJSONArray(id)?.let { a -> (0 until a.length()).mapTo(HashSet()) { a.getString(it) } }.orEmpty()

  fun allow(id: String, what: Set<String>) = disk.write(grants, read(grants).put(id, JSONArray((allowed(id) + what).sorted())).toString())

  fun forget(id: String) = listOf(ways, stays, grants).forEach { f -> read(f).let { if (it.has(id)) disk.write(f, it.apply { remove(id) }.toString()) } }

  private fun read(file: File) = try {
    JSONObject(file.readText())
  } catch (_: IOException) {
    JSONObject()
  } catch (_: JSONException) {
    JSONObject()
  }
}

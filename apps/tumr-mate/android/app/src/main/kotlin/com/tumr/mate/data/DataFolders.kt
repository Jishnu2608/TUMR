package com.tumr.mate.data

import java.io.File

/**
 * Every project has its own data, whatever engine it uses and without changing it (MATE-080).
 *
 * All projects run as the same Android app, so they all look into the same folders (`files`,
 * `shared_prefs`, `databases`, ...). While no project runs, the folders of the last one are moved
 * away and those of the next one into place. `data-state` says what was going on, so that a kill
 * half-way is finished the next time.
 *
 * [app] is the app's data folder, [external] its folder on the shared storage, [mate] Mate's own.
 */
class DataFolders(private val app: File, private val external: File?, mate: File, private val disk: Disk = Disk()) {
  private val store = File(mate, "data")
  private val state = File(mate, "data-state")

  // Mate's own, Android's, and what is separate already (a WebView folder per project)
  private fun stays(name: String) = name in setOf("mate", "lib", "app_flutter") || name.startsWith("app_webview")

  private fun inPlace(): Map<String, File> =
    app.listFiles().orEmpty().filter { !stays(it.name) }.associateBy { it.name } +
      external?.listFiles().orEmpty().filter { it.name != MATE_EXTERNAL }.associateBy { EXTERNAL + it.name }

  private fun home(name: String) =
    if (name.startsWith(EXTERNAL)) File(external, name.removePrefix(EXTERNAL)) else File(app, name)

  private fun shelf(id: String, name: String) =
    if (name.startsWith(EXTERNAL)) File(external, "$MATE_EXTERNAL/$id/$name") else File(store, "$id/$name")

  private fun shelved(id: String) =
    File(store, id).list().orEmpty().toList() + external?.let { File(it, "$MATE_EXTERNAL/$id").list() }.orEmpty()

  private fun move(from: File, to: File) {
    to.parentFile!!.mkdirs()
    // both exist only after a kill: the one in place is then an empty one that Android made again
    if (to.exists()) disk.delete(to)
    disk.rename(from, to)
  }

  private fun putAway(id: String) {
    disk.write(state, "away $id")
    for ((name, folder) in inPlace()) {
      if (shelf(id, name).exists()) disk.delete(folder) else move(folder, shelf(id, name))
    }
    disk.write(state, "none")
  }

  private fun bringIn(id: String) {
    disk.write(state, "in $id")
    for (name in shelved(id)) move(shelf(id, name), home(name))
    disk.write(state, "project $id")
  }

  /** Puts the data of project [id] in place. Only while no project's process runs. */
  fun change(id: String) {
    val was = if (state.exists()) state.readText().split(" ") else null
    val whose = was?.getOrNull(1).orEmpty()
    when {
      was == null -> inPlace().values.forEach { disk.delete(it) } // the first project: left by Mate itself
      was[0] == "none" -> Unit
      was[0] == "away" && whose.isNotEmpty() -> putAway(whose)
      was[0] == "in" && whose.isNotEmpty() -> {
        bringIn(whose)
        if (whose != id) putAway(whose)
      }
      was[0] == "project" && whose.isNotEmpty() -> if (whose != id) putAway(whose)
      // not Mate's own words: whose data this is, nobody knows, so it is kept apart and not given to anyone
      else -> putAway("unknown-${System.currentTimeMillis()}")
    }
    if (state.exists() && state.readText() == "project $id") return
    bringIn(id)
  }

  /** Deletes the data of project [id]. Only while no project's process runs. */
  fun forget(id: String) {
    val was = if (state.exists()) state.readText().split(" ") else emptyList()
    // in place, or on the way there or back when Mate was ended: all of it is this project's
    if (was.getOrNull(1) == id) {
      inPlace().values.forEach { disk.delete(it) }
      disk.write(state, "none")
    }
    disk.delete(File(store, id))
    external?.let { disk.delete(File(it, "$MATE_EXTERNAL/$id")) }
    disk.delete(File(app, "app_webview_$id"))
  }

  private companion object {
    const val EXTERNAL = "external-"
    const val MATE_EXTERNAL = "mate-data"
  }
}

package com.tumr.mate.poc

import android.content.Context
import android.os.Process
import android.util.Log
import java.io.File

/** Mate's own files. Everything else in the app's data folder belongs to the project that is in place. */
val Context.mateDir: File get() = File(dataDir, "mate").apply { mkdirs() }

/**
 * MATE-080: every project has its own data, whatever framework it uses and without changing it.
 *
 * All projects run as the same Android app, so they all look into the same folders (`files`,
 * `shared_prefs`, `databases`, ...). While no project runs, the folders of the last one are moved
 * away and those of the next one into place. A move inside one file system is a rename: quick, and
 * each single one happens completely or not at all. `state` says what was going on, so that a kill
 * half-way is finished the next time.
 */
class DataFolders(private val context: Context) {
  private val store = File(context.mateDir, "data")
  private val state = File(context.mateDir, "data-state")

  /** Test only: ends Mate after so many moves. */
  var killAfter = -1

  // Mate's own, Android's, and what is separate already (a WebView folder per project)
  private fun stays(name: String) = name in setOf("mate", "lib", "app_flutter") || name.startsWith("app_webview")

  private fun inPlace() = context.dataDir.listFiles().orEmpty().filter { !stays(it.name) }.associateBy { it.name } +
    // the app's folder on the shared storage
    (context.getExternalFilesDir(null)?.parentFile?.listFiles().orEmpty().filter { it.name != MATE_EXTERNAL }.associateBy { "external-${it.name}" })

  private fun home(name: String) = if (name.startsWith("external-")) File(context.getExternalFilesDir(null)!!.parentFile, name.removePrefix("external-")) else File(context.dataDir, name)

  private fun shelf(id: String, name: String) =
    if (name.startsWith("external-")) File(context.getExternalFilesDir(null)!!.parentFile, "$MATE_EXTERNAL/$id/$name") else File(store, "$id/$name")

  private fun shelved(id: String) = File(store, id).list().orEmpty().toList() +
    File(context.getExternalFilesDir(null)?.parentFile, "$MATE_EXTERNAL/$id").list().orEmpty()

  private fun write(text: String) {
    val next = File(state.path + ".new")
    next.writeText(text)
    next.renameTo(state)
  }

  private fun move(from: File, to: File) {
    to.parentFile!!.mkdirs()
    // both exist only after a kill: the one in place is then an empty one that Android made again
    if (to.exists()) to.deleteRecursively()
    check(from.renameTo(to)) { "cannot move ${from.name}" }
    if (killAfter > 0 && --killAfter == 0) {
      Log.i(TAG, "killed half-way, as asked")
      Process.killProcess(Process.myPid())
    }
  }

  private fun putAway(id: String) {
    write("away $id")
    for ((name, folder) in inPlace()) if (!shelf(id, name).exists()) move(folder, shelf(id, name)) else folder.deleteRecursively()
    write("none")
  }

  private fun bringIn(id: String) {
    write("in $id")
    for (name in shelved(id)) move(shelf(id, name), home(name))
    write("project $id")
  }

  /** Only while no project's process runs. */
  fun change(id: String) {
    val started = System.nanoTime()
    val (what, whose) = (if (state.exists()) state.readText() else "none ").let { "$it ".split(" ") }
    when (what) {
      "away" -> putAway(whose)
      "in" -> bringIn(whose)
      "none" -> if (!state.exists()) inPlace().values.forEach { it.deleteRecursively() } // left by Mate itself or an older Mate
    }
    if (what == "project" && whose == id || what == "in" && whose == id) return Unit.also { Log.i(TAG, "already in place: $id") }
    if (what == "project" || what == "in") putAway(whose)
    bringIn(id)
    Log.i(TAG, "data of $id in place after ${(System.nanoTime() - started) / 1_000_000} ms")
  }

  companion object {
    private const val TAG = "MateData"
    private const val MATE_EXTERNAL = "mate-data"
  }
}

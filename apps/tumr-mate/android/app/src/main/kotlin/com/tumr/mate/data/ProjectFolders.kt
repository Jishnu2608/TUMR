package com.tumr.mate.data

import java.io.File

/**
 * The project folders of Mate, each `projects/<id>`. A new version is put together in `incoming/<id>`
 * and takes the old one's place only when it is complete; the old one waits in `replaced/<id>` until
 * then. Wherever Mate is ended, [recover] finds a complete project: the new one or the old one.
 */
class ProjectFolders(mate: File, private val disk: Disk = Disk()) {
  private val root = File(mate, "projects")
  private val incoming = File(mate, "incoming")
  private val replaced = File(mate, "replaced")

  init {
    listOf(root, incoming, replaced).forEach { it.mkdirs() }
  }

  fun folder(id: String) = File(root, id)

  fun ids(): List<String> = root.listFiles().orEmpty().filter { it.isDirectory }.map { it.name }

  /** An empty folder for a new version of project [id]. */
  fun prepare(id: String): File {
    val folder = File(incoming, id)
    disk.delete(folder)
    check(folder.mkdirs()) { "cannot make a folder for the project" }
    return folder
  }

  /** The new version of project [id] was not usable; the one in place stays. */
  fun discard(id: String) = disk.delete(File(incoming, id))

  /** The prepared version of project [id] is complete: it takes the old one's place. */
  fun commit(id: String) {
    val (now, old) = File(root, id) to File(replaced, id)
    if (!now.exists() && old.exists()) disk.rename(old, now) // an earlier commit failed half-way
    disk.delete(old)
    if (now.exists()) disk.rename(now, old)
    disk.rename(File(incoming, id), now)
    disk.delete(old)
  }

  /** Deletes project [id] and what is left of an update of it. */
  fun forget(id: String) = listOf(incoming, replaced, root).forEach { disk.delete(File(it, id)) }

  /** Finishes or takes back what was going on when Mate was ended. Once, before anything else. */
  fun recover() {
    for (old in replaced.listFiles().orEmpty()) {
      val now = File(root, old.name)
      if (now.exists()) disk.delete(old) else disk.rename(old, now)
    }
    incoming.listFiles().orEmpty().forEach { disk.delete(it) }
  }
}

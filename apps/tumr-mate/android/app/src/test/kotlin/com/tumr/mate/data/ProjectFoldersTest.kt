package com.tumr.mate.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class ProjectFoldersTest {
  @get:Rule val temporary = TemporaryFolder()

  private fun ProjectFolders.put(id: String, version: String) {
    val folder = prepare(id)
    File(folder, "app.apk").writeText("app $version")
    File(folder, "project.json").writeText("description $version")
    commit(id)
  }

  private fun ProjectFolders.version(id: String) = File(folder(id), "app.apk").readText() to File(folder(id), "project.json").readText()

  private val v1 = "app 1" to "description 1"
  private val v2 = "app 2" to "description 2"

  @Test fun aNewVersionReplacesTheOldOneCompletelyOrNotAtAll() {
    val seen = mutableSetOf<Pair<String, String>>()
    val steps = atEveryStep { kill, disk ->
      val mate = temporary.newFolder("mate-$kill")
      ProjectFolders(mate).apply { put("a", "1"); put("other", "1") }
      val finished = survives { ProjectFolders(mate, disk).put("a", "2") }
      // Mate starts again
      val folders = ProjectFolders(mate).apply { recover() }
      assertEquals("step $kill", setOf("a", "other"), folders.ids().toSet())
      assertEquals("step $kill", v1, folders.version("other"))
      folders.version("a").let {
        assertTrue("step $kill: $it", it == v1 || it == v2)
        seen += it
      }
      assertEquals("nothing is left lying around, step $kill", 0, File(mate, "incoming").list()!!.size + File(mate, "replaced").list()!!.size)
      folders.put("a", "3")
      assertEquals("step $kill", "app 3" to "description 3", folders.version("a"))
      finished
    }
    assertTrue("only $steps steps", steps >= 4)
    assertEquals(setOf(v1, v2), seen)
  }

  @Test fun theFirstVersionIsThereCompletelyOrNotAtAll() {
    atEveryStep { kill, disk ->
      val mate = temporary.newFolder("first-$kill")
      val finished = survives { ProjectFolders(mate, disk).put("a", "1") }
      val folders = ProjectFolders(mate).apply { recover() }
      if (folders.ids().isNotEmpty()) assertEquals("step $kill", v1, folders.version("a"))
      finished
    }
  }

  @Test fun recoveringCanBeInterruptedToo() {
    atEveryStep { kill, disk ->
      val mate = temporary.newFolder("recover-$kill")
      ProjectFolders(mate).put("a", "1")
      // ended with the old version put aside and the new one waiting
      File(mate, "projects/a").renameTo(File(mate, "replaced/a"))
      File(mate, "incoming/a").mkdirs()
      val finished = survives { ProjectFolders(mate, disk).recover() }
      val folders = ProjectFolders(mate).apply { recover() }
      assertEquals("step $kill", v1, folders.version("a"))
      finished
    }
  }
}

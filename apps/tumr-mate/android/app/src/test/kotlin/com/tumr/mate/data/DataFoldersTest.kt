package com.tumr.mate.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class DataFoldersTest {
  @get:Rule val temporary = TemporaryFolder()

  private class Phone(root: File) {
    val app = File(root, "app").apply { mkdirs() }
    val external = File(root, "external").apply { mkdirs() }
    val mate = File(app, "mate").apply { mkdirs() }

    fun data(disk: Disk = Disk()) = DataFolders(app, external, mate, disk)

    /** What the open project writes. */
    fun save(text: String) {
      for (f in listOf(File(app, "files/note"), File(app, "shared_prefs/p.xml"), File(external, "files/photo"))) {
        f.parentFile!!.mkdirs()
        f.writeText(text)
      }
    }

    fun read() = listOf(File(app, "files/note"), File(app, "shared_prefs/p.xml"), File(external, "files/photo")).map { if (it.exists()) it.readText() else "none" }

    /** Android makes these again whenever the app starts. */
    fun androidStartsTheApp() = listOf(File(app, "files"), File(app, "cache"), File(external, "files")).forEach { it.mkdirs() }
  }

  private fun all(text: String) = List(3) { text }

  @Test fun eachProjectFindsItsOwnDataAfterAKillAtAnyStep() {
    for (next in listOf("a", "b")) { // the person opens the same project again, or the other one
      val steps = atEveryStep { kill, disk ->
        val phone = Phone(temporary.newFolder("$next-$kill"))
        phone.data().change("a"); phone.save("of a")
        phone.data().change("b"); phone.save("of b")
        val finished = survives { phone.data(disk).change("a") }
        phone.androidStartsTheApp()
        phone.data().change(next)
        assertEquals("step $kill, then $next", all("of $next"), phone.read())
        val other = if (next == "a") "b" else "a"
        phone.data().change(other)
        assertEquals("step $kill, then $next, then $other", all("of $other"), phone.read())
        finished
      }
      assertTrue("only $steps steps", steps >= 10)
    }
  }

  @Test fun aNewProjectStartsEmpty() {
    val phone = Phone(temporary.newFolder())
    phone.save("left by Mate itself")
    phone.data().change("a")
    assertEquals(all("none"), phone.read())
    phone.save("of a")
    phone.data().change("b")
    assertEquals(all("none"), phone.read())
  }

  @Test fun anUnreadableStateGivesNobodyTheWrongData() {
    for (broken in listOf("", "away", "proj", "{}")) {
      val phone = Phone(temporary.newFolder())
      phone.data().change("a"); phone.save("of a")
      phone.data().change("b"); phone.save("of b")
      File(phone.mate, "data-state").writeText(broken)
      phone.data().change("a")
      assertEquals("'$broken'", all("of a"), phone.read())
      // kept apart, not deleted
      val kept = File(phone.mate, "data").list()!!.single { it.startsWith("unknown-") }
      assertEquals("of b", File(phone.mate, "data/$kept/files/note").readText())
    }
  }

  @Test fun aTextIsOldOrNewNeverHalf() {
    atEveryStep { kill, disk ->
      val file = File(temporary.newFolder("text-$kill"), "state").apply { writeText("old") }
      val finished = survives { disk.write(file, "new") }
      assertEquals(if (finished) "new" else "old", file.readText())
      finished
    }
  }

  @Test fun forgettingAProjectLeavesTheOthersAlone() {
    for (last in listOf("a", "b")) { // the forgotten one is in place, or put away
      val phone = Phone(temporary.newFolder())
      phone.data().change("a"); phone.save("of a")
      phone.data().change("b"); phone.save("of b")
      phone.data().change(last)
      phone.data().forget("a")
      phone.data().change("b")
      assertEquals("after $last", all("of b"), phone.read())
      phone.data().change("a")
      assertEquals("after $last", all("none"), phone.read())
    }
  }
}

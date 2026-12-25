package com.tumr.mate.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class MemoryTest {
  @get:Rule val folder = TemporaryFolder()

  private fun project(id: String) = Project(id, id, Engine.REACT_NATIVE, "", "index", "x")
  private fun own(id: String) = OwnApp(id, id, Engine.FLUTTER, "com.$id", "com.$id.Main")

  @Test fun `stay counts for one limit of one project`() {
    val m = Memory(folder.root)
    assertFalse(m.stayed("a", "links"))
    m.stay("a", "links")
    m.stay("a", "links")
    val again = Memory(folder.root)
    assertTrue(again.stayed("a", "links"))
    assertFalse(again.stayed("a", "services"))
    assertFalse(again.stayed("b", "links"))
    again.forget("a")
    assertFalse(m.stayed("a", "links"))
  }

  @Test fun `the list has both ways and the last one used`() {
    val m = Memory(folder.root)
    m.setOwnApps(listOf(own("a"), own("c")))
    m.went("a", Way.OWN)
    val list = Entry.all(listOf(project("b"), project("a")), m.ownApps(), m::way)
    assertEquals(listOf("b" to Way.MATE, "a" to Way.OWN, "c" to Way.OWN), list.map { it.id to it.way })
    assertTrue(list[0].own == null && list[1].project != null && list[2].project == null)
    m.removed("a")
    // its own app is gone: Mate opens it, whatever was used last
    assertEquals(Way.MATE, Entry.all(listOf(project("a")), m.ownApps(), m::way).first().way)
  }

  @Test fun `a yes counts for one project and goes with it`() {
    val m = Memory(folder.root)
    m.allow("a", setOf("camera"))
    m.allow("a", setOf("microphone"))
    assertEquals(setOf("camera", "microphone"), Memory(folder.root).allowed("a"))
    assertEquals(emptySet<String>(), m.allowed("b"))
    m.forget("a")
    assertEquals(emptySet<String>(), m.allowed("a"))
  }

  @Test fun `damaged files are no reason to stop`() {
    folder.newFile("own-apps.json").writeText("[{")
    folder.newFile("stays.json").writeText("no")
    val m = Memory(folder.root)
    assertEquals(emptyList<OwnApp>(), m.ownApps())
    m.stay("a", "x")
    assertTrue(m.stayed("a", "x"))
  }
}

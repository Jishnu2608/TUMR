package com.tumr.mate.link

import com.tumr.mate.engine.demoPlace
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class DemoFileTest {
  @get:Rule val temp = TemporaryFolder()

  @Test
  fun `a demo serves its own files only`() {
    val root = temp.newFolder("demo")
    File(root, "index.html").writeText("home")
    File(root, "about").mkdir()
    File(root, "about/index.html").writeText("about")
    File(root, "a.js").writeText("js")
    File(temp.root, "secret.txt").writeText("no")
    fun place(path: String) = demoPlace(root, path, "index.html")?.relativeTo(root.canonicalFile)?.invariantSeparatorsPath
    assertEquals("index.html", place("/"))
    assertEquals("a.js", place("/a.js"))
    assertEquals("about/index.html", place("/about"))
    assertEquals("a page of the router", "index.html", place("/shop/7"))
    assertNull(place("/missing.png"))
    assertNull(place("/../secret.txt"))
  }
}

package com.tumr.mate.link

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

class UnzipTest {
  @get:Rule val folder = TemporaryFolder()

  private fun zip(name: String) = folder.newFile().apply {
    ZipOutputStream(outputStream()).use { it.putNextEntry(ZipEntry(name)); it.write("x".toByteArray()) }
  }

  @Test fun unpacksIntoTheProject() {
    val to = folder.newFolder("project")
    assertNull(MateLink.unzip(zip("fonts/a.ttf"), to))
    assertEquals("x", File(to, "fonts/a.ttf").readText())
  }

  @Test fun refusesAPathOutsideTheProject() {
    val to = folder.newFolder("project")
    assertEquals("../outside.txt", MateLink.unzip(zip("../outside.txt"), to))
    assertFalse(File(folder.root, "outside.txt").exists())
  }
}

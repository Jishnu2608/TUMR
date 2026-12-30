package com.tumr.mate.link

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class HereTest {
  private val pin = "ab".repeat(32)

  /** The line TUMR makes for this certificate: `crates/tumr-mate/src/wifi/here.txt`. */
  private val line = "TUMR1 23973 0011223344556677 276af87e796e393f22be45e65edf8246"

  @Test fun `the PC it is paired with`() = assertEquals(23973, saysHere(line + "\n", pin))

  @Test fun `any other PC and any change`() {
    assertNull(saysHere(line, "cd".repeat(32)))
    assertNull(saysHere(line.replace("23973", "23974"), pin))
    assertNull(saysHere(line.replace("0011", "0012"), pin))
    for (bad in listOf("", "TUMR1", "TUMR1 0 x y", "HELLO 1 2 3", line + " more")) assertNull(bad, saysHere(bad, pin))
  }
}

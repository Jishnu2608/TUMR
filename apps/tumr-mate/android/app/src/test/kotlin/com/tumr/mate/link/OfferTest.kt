package com.tumr.mate.link

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class OfferTest {
  private val good = mapOf("h" to "192.168.1.20,10.0.0.4", "p" to "38918", "k" to "0a".repeat(16), "f" to "5F".repeat(32), "n" to "MY-PC")

  @Test
  fun `a code of TUMR`() {
    val o = Offer.of(good::get)!!
    assertEquals(listOf("192.168.1.20", "10.0.0.4"), o.hosts)
    assertEquals("5f".repeat(32), o.pin)
    // the same pair in `crates/tumr-mate/src/wifi/tests.rs`
    assertEquals("9470", o.digits)
  }

  @Test
  fun `anything else is none`() {
    for ((key, value) in listOf("h" to "", "h" to "a b", "p" to "0", "p" to "x", "k" to "0a", "k" to "xyz".repeat(8), "f" to "5f")) {
      assertNull("$key=$value", Offer.of((good + (key to value))::get))
    }
    assertNull(Offer.of((good - "f")::get))
    assertEquals("PC", Offer.of((good - "n")::get)!!.name)
  }
}

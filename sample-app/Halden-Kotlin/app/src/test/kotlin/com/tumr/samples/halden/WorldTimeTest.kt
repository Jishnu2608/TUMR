package com.tumr.samples.halden

import java.util.TimeZone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WorldTimeTest {
  private val london = cities[0]
  private val newYork = cities[1]
  private val tokyo = cities[2]
  private val mumbai = cities[3]

  /** 2026-06-21 12:00 and 2026-12-28 20:00, both UTC. */
  private val summer = 1_782_043_200_000L
  private val winter = 1_798_488_000_000L

  @Test
  fun `local time follows summer time`() {
    assertEquals("13:00", clockText(localHours(summer, london)))
    assertEquals("20:00", clockText(localHours(winter, london)))
    assertEquals("01:30", clockText(localHours(winter, mumbai)))
  }

  @Test
  fun `differences in words`() {
    assertEquals("5 h 30 behind", differenceText(winter, london, mumbai))
    assertEquals("14 h ahead", differenceText(winter, tokyo, newYork))
    assertEquals("Same time", differenceText(winter, tokyo, tokyo))
  }

  @Test
  fun `the other day is named`() {
    assertEquals("Tomorrow", dayText(winter, tokyo, london))
    assertEquals("Yesterday", dayText(winter, newYork, mumbai))
    assertNull(dayText(winter, newYork, london))
  }

  @Test
  fun `sunrise and sunset are close to the almanac`() {
    val light = daylight(summer, london)!! // 04:43 and 21:21
    assertEquals(4.72, light.rise, 0.15)
    assertEquals(21.35, light.set, 0.15)
    assertTrue(sunHeight(winter, london) < 0)
  }

  @Test
  fun `the phone's zone chooses the city`() {
    assertEquals("Tokyo", homeCity(TimeZone.getTimeZone("Asia/Tokyo")).name)
    assertEquals("London", homeCity(TimeZone.getTimeZone("Pacific/Apia")).name)
  }
}

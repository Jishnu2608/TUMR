package com.tumr.samples.alba;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public class WeatherTest {
  private final Weather lisbon = Weather.CITIES[0];
  private final Weather innsbruck = Weather.CITIES[2];

  @Test
  public void warmestAtThreeColdestBeforeSunrise() {
    assertEquals(17, lisbon.shown(15, false));
    assertEquals(9, lisbon.shown(lisbon.sunrise - 1, false));
    for (float h = 0; h < 24; h += 0.25f) assertTrue(lisbon.celsius(h) >= 9 - 0.01f && lisbon.celsius(h) <= 17.01f);
  }

  @Test
  public void midnightHasNoStep() {
    assertEquals(lisbon.celsius(0), lisbon.celsius(23.99f), 0.05f);
    assertEquals(lisbon.sun(0), lisbon.sun(23.99f), 0.02f);
  }

  @Test
  public void fahrenheit() {
    assertEquals(63, lisbon.shown(15, true));
    assertEquals(-9, innsbruck.shown(innsbruck.sunrise - 1, false));
    assertEquals(16, innsbruck.shown(innsbruck.sunrise - 1, true));
  }

  @Test
  public void dayAndNight() {
    assertTrue(lisbon.isDay(12));
    assertFalse(lisbon.isDay(23));
    assertFalse(lisbon.isDay(3));
    assertEquals(1, lisbon.sun((lisbon.sunrise + lisbon.sunset) / 2), 0.001f);
  }

  @Test
  public void clockAndColours() {
    assertEquals("00:15", Weather.clock(24.25f));
    assertEquals("23:45", Weather.clock(-0.25f));
    assertEquals(0xFF808080, Weather.mix(0xFF000000, 0xFFFFFFFF, 0.502f));
  }
}

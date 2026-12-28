package com.tumr.samples.alba;

import java.util.Locale;

/** Made-up weather for a few cities: what it is like at any hour of the day. */
final class Weather {
  enum Falls { NOTHING, RAIN, SNOW }

  static final Weather[] CITIES = {
    new Weather("Lisbon", 7.8f, 17.4f, 9, 17, 0.25f, Falls.NOTHING, 0, 14),
    new Weather("Bergen", 9.7f, 15.6f, 3, 6, 0.85f, Falls.RAIN, 4.2f, 38),
    new Weather("Innsbruck", 8.0f, 16.5f, -9, -1, 0.6f, Falls.SNOW, 2.1f, 9),
    new Weather("Seattle", 7.9f, 16.4f, 3, 7, 0.75f, Falls.RAIN, 2.4f, 18),
    new Weather("Brisbane", 4.9f, 18.7f, 21, 30, 0.35f, Falls.NOTHING, 0, 22),
    new Weather("Mumbai", 7.2f, 18.2f, 19, 31, 0.15f, Falls.NOTHING, 0, 12),
  };

  final String city;
  final float sunrise;
  final float sunset;
  final float clouds;
  final Falls falls;
  private final float low;
  private final float high;
  private final float wet;
  private final float breeze;

  private Weather(String city, float sunrise, float sunset, float low, float high, float clouds, Falls falls, float wet, float breeze) {
    this.city = city;
    this.sunrise = sunrise;
    this.sunset = sunset;
    this.low = low;
    this.high = high;
    this.clouds = clouds;
    this.falls = falls;
    this.wet = wet;
    this.breeze = breeze;
  }

  /** Coldest shortly before sunrise, warmest at three in the afternoon. */
  float celsius(float hour) {
    float coldest = sunrise - 1;
    float up = 15 - coldest;
    float since = wrap(hour - coldest);
    double way = since < up ? Math.PI * since / up : Math.PI + Math.PI * (since - up) / (24 - up);
    return low + (high - low) * (float) (1 - Math.cos(way)) / 2;
  }

  int shown(float hour, boolean fahrenheit) {
    float c = celsius(hour);
    return Math.round(fahrenheit ? c * 9 / 5 + 32 : c);
  }

  /** Kilometres an hour; the wind gets up in the afternoon. */
  float wind(float hour) {
    return breeze * (0.75f + 0.35f * (float) Math.sin(Math.PI * (hour - 8) / 12));
  }

  /** Millimetres an hour; showers come and go. */
  float rain(float hour) {
    return Math.max(0, wet * (0.55f + 0.45f * (float) Math.sin(Math.PI * hour / 4)));
  }

  /** 1 at noon, 0 at sunrise and sunset, below 0 at night. */
  float sun(float hour) {
    float h = wrap(hour);
    if (h >= sunrise && h <= sunset) return (float) Math.sin(Math.PI * (h - sunrise) / (sunset - sunrise));
    float night = 24 - (sunset - sunrise);
    return -(float) Math.sin(Math.PI * wrap(h - sunset) / night);
  }

  boolean isDay(float hour) {
    return sun(hour) >= 0;
  }

  /** How far the sun or the moon has come on its way across the window, 0 to 1. */
  float way(float hour) {
    float h = wrap(hour);
    if (h >= sunrise && h <= sunset) return (h - sunrise) / (sunset - sunrise);
    return wrap(h - sunset) / (24 - (sunset - sunrise));
  }

  String words(float hour) {
    boolean day = isDay(hour);
    if (falls == Falls.NOTHING) return Math.abs(sun(hour)) < 0.12f ? (hour < 12 ? "Sunrise" : "Sunset") : day ? "Mostly sunny" : "Clear night";
    boolean much = rain(hour) > wet * 0.6f;
    if (falls == Falls.RAIN) return much ? "Steady rain" : "Drizzle";
    return much ? "Snowfall" : "A few flakes";
  }

  static float wrap(float hour) {
    float h = hour % 24;
    return h < 0 ? h + 24 : h;
  }

  static String clock(float hour) {
    int minutes = Math.round(wrap(hour) * 60) % (24 * 60);
    return String.format(Locale.ENGLISH, "%02d:%02d", minutes / 60, minutes % 60);
  }

  /** Between two colours, `t` from 0 to 1. */
  static int mix(int a, int b, float t) {
    int out = 0;
    for (int shift = 0; shift < 32; shift += 8) {
      int x = (a >>> shift) & 0xFF;
      int y = (b >>> shift) & 0xFF;
      out |= Math.round(x + (y - x) * Math.max(0, Math.min(1, t))) << shift;
    }
    return out;
  }
}

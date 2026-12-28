package com.tumr.samples.halden

import java.util.Calendar
import java.util.TimeZone
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.asin
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.sin

/** A place on the dial. The coordinates give its sunrise and sunset. */
data class City(val name: String, val zone: String, val latitude: Double, val longitude: Double) {
  val timeZone: TimeZone = TimeZone.getTimeZone(zone)

  /** Minutes ahead of UTC at this moment, summer time included. */
  fun offset(at: Long): Int = timeZone.getOffset(at) / MINUTE.toInt()
}

const val MINUTE = 60_000L
const val DAY = 24 * 60 * MINUTE

val cities = listOf(
  City("London", "Europe/London", 51.51, -0.13),
  City("New York", "America/New_York", 40.71, -74.01),
  City("Tokyo", "Asia/Tokyo", 35.68, 139.69),
  City("Mumbai", "Asia/Kolkata", 19.08, 72.88),
)

/** The city that shares the phone's time zone, else the first one. */
fun homeCity(phone: TimeZone = TimeZone.getDefault()): City =
  cities.firstOrNull { it.timeZone.hasSameRules(phone) } ?: cities.first()

/** Hours since local midnight, 0 to 24. */
fun localHours(at: Long, city: City): Double =
  Math.floorMod(at + city.offset(at) * MINUTE, DAY) / (60.0 * MINUTE)

fun clockText(hours: Double): String {
  val minutes = Math.floorMod((hours * 60 + 1e-6).toInt(), 24 * 60)
  return "%02d:%02d".format(minutes / 60, minutes % 60)
}

/** "5 h 30 ahead", "3 h behind", "Same time". */
fun differenceText(at: Long, city: City, base: City): String {
  val minutes = city.offset(at) - base.offset(at)
  if (minutes == 0) return "Same time"
  return spanText(abs(minutes)) + if (minutes > 0) " ahead" else " behind"
}

fun spanText(minutes: Int): String = when {
  minutes < 60 -> "$minutes min"
  minutes % 60 == 0 -> "${minutes / 60} h"
  else -> "${minutes / 60} h ${"%02d".format(minutes % 60)}"
}

/** "Tomorrow" or "Yesterday" where the date differs from the base city's; else null. */
fun dayText(at: Long, city: City, base: City): String? {
  val day = Math.floorDiv(at + city.offset(at) * MINUTE, DAY)
  val here = Math.floorDiv(at + base.offset(at) * MINUTE, DAY)
  return when {
    day > here -> "Tomorrow"
    day < here -> "Yesterday"
    else -> null
  }
}

fun calendar(at: Long, city: City): Calendar =
  Calendar.getInstance(city.timeZone).apply { timeInMillis = at }

/** The sun's height over the horizon in degrees; good to about half a degree. */
fun sunHeight(at: Long, city: City): Double {
  val rad = PI / 180
  val days = at / DAY.toDouble() + 2440587.5 - 2451545.0
  val mean = (357.528 + 0.9856003 * days) * rad
  val path = (280.460 + 0.9856474 * days + 1.915 * sin(mean) + 0.020 * sin(2 * mean)) * rad
  val tilt = 23.439 * rad
  val declination = asin(sin(tilt) * sin(path))
  val ascension = atan2(cos(tilt) * sin(path), cos(path))
  val hourAngle = ((18.697374558 + 24.06570982441908 * days) * 15 + city.longitude) * rad - ascension
  val latitude = city.latitude * rad
  return asin(sin(latitude) * sin(declination) + cos(latitude) * cos(declination) * cos(hourAngle)) / rad
}

/** Sunrise and sunset in local hours. */
data class Daylight(val rise: Double, val set: Double)

/** Looked up in steps of four minutes over the city's day; null where the sun does neither. */
fun daylight(at: Long, city: City): Daylight? {
  val midnight = at - (localHours(at, city) * 60 * MINUTE).toLong()
  var rise: Double? = null
  var set: Double? = null
  var before = sunHeight(midnight, city) > HORIZON
  for (step in 1..360) {
    val up = sunHeight(midnight + step * 4 * MINUTE, city) > HORIZON
    if (up && !before) rise = step * 4 / 60.0
    if (!up && before) set = step * 4 / 60.0
    before = up
  }
  return if (rise != null && set != null) Daylight(rise, set) else null
}

/** The sun's upper edge touches the horizon here, with the air bending its light. */
private const val HORIZON = -0.833

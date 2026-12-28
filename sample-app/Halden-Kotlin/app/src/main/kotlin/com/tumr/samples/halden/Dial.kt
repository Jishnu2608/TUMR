package com.tumr.samples.halden

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin

private val Sunny = Color(0xFFF2B134)

/** The part that stands still: 24-hour ring with day and night, minute track, hour markers, the date. */
@Composable
fun DialFace(light: Daylight?, sun: Double, date: String) {
  val measurer = rememberTextMeasurer()
  Box(
    Modifier
      .fillMaxSize()
      .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
      .drawWithCache {
        val r = size.minDimension / 2
        fun text(s: String, share: Float, color: Color, weight: FontWeight = FontWeight.Normal) =
          measurer.measure(s, TextStyle(color = color, fontSize = (r * share).toSp(), fontWeight = weight))
        val name = text("Halden", 0.098f, Ink, FontWeight.Medium)
        val day = text(date, 0.082f, InkSoft)
        val hours = listOf(12, 18, 24, 6).map { text("$it", 0.062f, Ink, FontWeight.Medium) }
        onDrawBehind {
          // 24 hours once round, noon at the top as the sun stands
          val ring = r * 0.885f
          val wide = r * 0.085f
          val box = Offset(center.x - ring, center.y - ring)
          val across = Size(ring * 2, ring * 2)
          if (light != null) {
            val dawn = angleOf(light.rise)
            val lit = ((light.set - light.rise) * 15).toFloat()
            drawArc(Sunny, dawn, lit, false, box, across, alpha = 0.34f, style = Stroke(wide))
            drawArc(Night, dawn + lit, 360 - lit, false, box, across, alpha = 0.42f, style = Stroke(wide))
          }
          for (h in 0 until 24) if (h % 6 != 0) spoke(h * 15f, ring - wide * 0.16f, ring + wide * 0.16f, Ink, 1.dp.toPx(), 0.55f)
          hours.forEachIndexed { i, t ->
            val a = i * PI / 2
            val x = center.x + ring * sin(a).toFloat()
            val y = center.y - ring * cos(a).toFloat()
            drawCircle(Color.White, wide * 0.62f, Offset(x, y), alpha = 0.72f)
            drawText(t, topLeft = Offset(x - t.size.width / 2f, y - t.size.height / 2f))
          }
          // minutes, each in four parts
          for (i in 0 until 240) {
            val minute = i % 4 == 0
            if (i % 20 != 0) {
              spoke(i * 1.5f, r * (if (minute) 0.725f else 0.745f), r * 0.765f, Ink, (if (minute) 1.1f else 0.6f).dp.toPx(), if (minute) 0.75f else 0.35f)
            }
          }
          for (h in 0 until 12) {
            if (h == 0) {
              marker(-2.6f, r)
              marker(2.6f, r)
            } else {
              marker(h * 30f, r)
            }
          }
          drawText(name, topLeft = Offset(center.x - name.size.width / 2f, center.y - r * 0.36f))
          drawText(day, topLeft = Offset(center.x - day.size.width / 2f, center.y + r * 0.25f))
        }
      },
  )
  // where the sun is now
  Canvas(Modifier.fillMaxSize().graphicsLayer { rotationZ = ((sun - 12) * 15).toFloat() }) {
    val r = size.minDimension / 2
    val p = Offset(center.x, center.y - r * 0.885f)
    val up = light == null || sun in light.rise..light.set
    drawCircle(Color.White, r * 0.044f, p)
    drawCircle(if (up) Sunny else Night, r * 0.033f, p)
  }
}

private fun angleOf(hours: Double) = ((hours - 12) * 15 - 90).toFloat()

private fun DrawScope.spoke(degrees: Float, from: Float, to: Float, color: Color, width: Float, alpha: Float) =
  rotate(degrees) { drawLine(color, Offset(center.x, center.y - from), Offset(center.x, center.y - to), width, alpha = alpha) }

/** A bar with a bright and a dark side, like cut metal. */
private fun DrawScope.marker(degrees: Float, r: Float) = rotate(degrees) {
  val half = r * 0.013f
  val top = center.y - r * 0.765f
  val long = r * 0.155f
  drawRect(Color(0xFF5B6B7B), Offset(center.x - half, top), Size(half, long))
  drawRect(Ink, Offset(center.x, top), Size(half, long))
}

/** Hour and minute hand. The angles are read while drawing: only this layer is drawn again. */
@Composable
fun Hands(hours: () -> Double) {
  Canvas(Modifier.fillMaxSize()) {
    val r = size.minDimension / 2
    val h = hours()
    hand((h * 30).toFloat(), r * 0.47f, r * 0.034f, r)
    hand((h * 360).mod(360.0).toFloat(), r * 0.70f, r * 0.024f, r)
    drawCircle(Ink, r * 0.045f)
  }
}

private fun DrawScope.hand(degrees: Float, long: Float, half: Float, r: Float) {
  fun side(way: Float) = Path().apply {
    moveTo(center.x, center.y + r * 0.10f)
    lineTo(center.x + way * half * 0.55f, center.y + r * 0.08f)
    lineTo(center.x + way * half, center.y - long * 0.22f)
    lineTo(center.x, center.y - long)
    close()
  }
  val left = side(-1f)
  val right = side(1f)
  // the shadow falls down, wherever the hand points
  for (i in 1..3) {
    translate(top = r * 0.011f * i) {
      rotate(degrees) {
        drawPath(left, Ink, alpha = 0.055f)
        drawPath(right, Ink, alpha = 0.055f)
      }
    }
  }
  rotate(degrees) {
    drawPath(left, Color(0xFF4A5A6A))
    drawPath(right, Ink)
  }
}

/** The second hand: drawn once, then only turned. */
@Composable
fun SecondHand(degrees: () -> Float) {
  Canvas(Modifier.fillMaxSize().graphicsLayer { rotationZ = degrees() }) {
    val r = size.minDimension / 2
    drawLine(Signal, Offset(center.x, center.y + r * 0.17f), Offset(center.x, center.y - r * 0.745f), 1.6f.dp.toPx(), StrokeCap.Round)
    drawLine(Signal, Offset(center.x, center.y + r * 0.19f), Offset(center.x, center.y + r * 0.10f), 4.5f.dp.toPx(), StrokeCap.Round)
    drawCircle(Signal, r * 0.030f)
    drawCircle(Color.White, r * 0.010f)
  }
}

/** The small clock of a city: bright by day, dark by night. */
@Composable
fun SmallDial(hours: Double, day: Boolean, modifier: Modifier = Modifier) {
  Canvas(modifier) {
    val r = size.minDimension / 2
    val line = if (day) Ink else Color.White
    drawCircle(if (day) Color(0xFFFFFDF7) else Night, r)
    drawCircle(if (day) Ink.copy(alpha = 0.18f) else Color.White.copy(alpha = 0.5f), r - 0.5f.dp.toPx(), style = Stroke(1.dp.toPx()))
    for (h in 0 until 12) spoke(h * 30f, r * 0.74f, r * 0.88f, line, 1.2f.dp.toPx(), if (h % 3 == 0) 1f else 0.45f)
    rotate((hours * 30).toFloat()) { drawLine(line, center, Offset(center.x, center.y - r * 0.45f), 2.4f.dp.toPx(), StrokeCap.Round) }
    rotate((hours * 360).mod(360.0).toFloat()) { drawLine(line, center, Offset(center.x, center.y - r * 0.70f), 1.5f.dp.toPx(), StrokeCap.Round) }
    drawCircle(Signal, r * 0.08f)
  }
}

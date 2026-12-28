package com.tumr.samples.halden

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import kotlin.math.cos
import kotlin.math.sin

val Ink = Color(0xFF16222E)
val InkSoft = Color(0xFF526170)
val Signal = Color(0xFFD9452B)
val Night = Color(0xFF2B3F63)

/** What lies behind the glass: the size of the screen, how much day it is, how close the sun is to the horizon. */
data class Sky(val size: Size, val globe: Offset, val radius: Float, val day: Float, val dusk: Float)

/** A pale sky with the fine lines of a globe. The glass bends these lines. */
fun DrawScope.sky(s: Sky) {
  if (s.size.isEmpty()) return
  val top = lerp(Color(0xFFCFD6EC), Color(0xFFCBE2F2), s.day)
  val bottom = lerp(Color(0xFFE9E4F1), Color(0xFFF5F2EA), s.day)
  drawRect(Brush.verticalGradient(listOf(top, bottom), 0f, s.size.height), size = s.size)
  val wide = s.size.maxDimension
  drawRect(
    Brush.radialGradient(
      listOf(Color(0xFFFFBE94).copy(alpha = 0.20f + 0.45f * s.dusk), Color.Transparent),
      Offset(s.size.width, s.size.height * 0.72f),
      wide * 0.6f,
    ),
    size = s.size,
  )
  val line = Stroke(1.dp.toPx())
  val color = Ink.copy(alpha = 0.13f)
  for (i in 0..8) {
    val half = s.radius * sin(Math.PI * i / 16).toFloat()
    drawOval(color, Offset(s.globe.x - half, s.globe.y - s.radius), Size(half * 2, s.radius * 2), style = line)
  }
  for (i in 1..11) {
    val angle = Math.PI * i / 12
    val y = s.globe.y - s.radius * cos(angle).toFloat()
    val half = s.radius * sin(angle).toFloat()
    drawLine(color, Offset(s.globe.x - half, y), Offset(s.globe.x + half, y), line.width)
  }
}

/**
 * Liquid glass without blur and without a shader: the sky is drawn again inside the shape, smaller
 * towards the edge, as a thick lens shows it. It is drawn once and kept as a picture, so a moving
 * hand above it costs nothing here.
 */
@Composable
fun Glass(sky: Sky, corner: Dp, modifier: Modifier = Modifier, veil: Float = 0.5f, content: @Composable BoxScope.() -> Unit) {
  var at by remember { mutableStateOf(Offset.Zero) }
  Box(modifier.onGloballyPositioned { at = it.positionInRoot() }) {
    Box(Modifier.matchParentSize().drawBehind { shadow(corner.toPx()) })
    Box(
      Modifier
        .matchParentSize()
        .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
        .drawBehind { lens(sky, at, corner.toPx(), veil) },
    )
    content()
  }
}

private fun DrawScope.shape(inset: Float, corner: Float, down: Float = 0f) = Path().apply {
  val r = (minOf(corner, size.minDimension / 2) - inset).coerceAtLeast(0f)
  addRoundRect(RoundRect(Rect(inset, inset + down, size.width - inset, size.height - inset + down), CornerRadius(r)))
}

private fun DrawScope.shadow(corner: Float) {
  for (i in 1..9) {
    drawPath(shape(-i * 2.2f.dp.toPx(), corner, 7.dp.toPx()), Color(0xFF3A4470), alpha = 0.010f)
  }
}

private fun DrawScope.lens(sky: Sky, at: Offset, corner: Float, veil: Float) {
  val band = minOf(16.dp.toPx(), size.minDimension / 5)
  val rings = 6
  for (i in 0..rings) {
    val t = i / rings.toFloat()
    val zoom = lerp(0.80f, 1.05f, 1 - (1 - t) * (1 - t))
    clipPath(shape(band * t, corner)) {
      translate(-at.x, -at.y) { scale(zoom, zoom, at + center) { sky(sky) } }
    }
  }
  val whole = shape(0f, corner)
  drawPath(whole, Brush.verticalGradient(listOf(Color.White.copy(alpha = veil + 0.18f), Color.White.copy(alpha = veil - 0.12f))))
  // light collects at the upper left edge and leaves at the lower right one
  val light = Brush.linearGradient(
    0f to Color.White,
    0.35f to Color.White.copy(alpha = 0.25f),
    0.65f to Color.White.copy(alpha = 0.15f),
    1f to Color.White.copy(alpha = 0.9f),
    start = Offset.Zero,
    end = Offset(size.width, size.height),
  )
  drawPath(shape(3.dp.toPx(), corner), light, alpha = 0.55f, style = Stroke(4.dp.toPx()))
  drawPath(shape(0.75f.dp.toPx(), corner), light, style = Stroke(1.5f.dp.toPx()))
  drawPath(whole, Ink.copy(alpha = 0.10f), style = Stroke(0.75f.dp.toPx()))
}

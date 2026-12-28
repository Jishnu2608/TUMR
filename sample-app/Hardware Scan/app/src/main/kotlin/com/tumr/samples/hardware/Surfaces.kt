package com.tumr.samples.hardware

import android.graphics.BlurMaskFilter
import android.graphics.Paint
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** One light falls on the whole case, from the top left. */
object Tone {
    val case = Color(0xFFE6E5DF)
    val lit = Color(0xFFFFFFFF)
    val shade = Color(0xFFB4B2A6)
    val well = Color(0xFFD2D1C8)
    val side = Color(0xFFB9B7AB)
    val print = Color(0xFF34372F)
    val glass = Color(0xFFF1F5E6)
    val ink = Color(0xFF1F3B2C)
    val dim = Color(0xFF56695C)
    val ok = Color(0xFF17703A)
    val attention = Color(0xFF8F4E00)
    val failed = Color(0xFFB3261E)
    val signal = Color(0xFFF07A3E)
}

private fun blurred(color: Color, blur: Float) = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    this.color = color.toArgb()
    maskFilter = BlurMaskFilter(blur, BlurMaskFilter.Blur.NORMAL)
}

private fun outline(size: Size, r: Float) =
    Path().apply { addRoundRect(RoundRect(0f, 0f, size.width, size.height, CornerRadius(r))) }

/** Grows out of the case: a lit edge at the top left, a shadow at the bottom right. */
fun Modifier.raised(radius: Dp, depth: Dp = 6.dp, top: Color = Color(0xFFF1F0EB), bottom: Color = Color(0xFFDDDCD4)) =
    drawWithCache {
        val d = depth.toPx()
        val r = radius.toPx()
        val lit = blurred(Tone.lit, d * 1.4f)
        val shade = blurred(Tone.shade.copy(alpha = .75f), d * 1.4f)
        val face = Brush.linearGradient(listOf(top, bottom), Offset.Zero, Offset(size.width, size.height))
        onDrawBehind {
            drawIntoCanvas {
                it.nativeCanvas.drawRoundRect(-d / 2, -d / 2, size.width - d, size.height - d, r, r, lit)
                it.nativeCanvas.drawRoundRect(d, d, size.width + d / 2, size.height + d / 2, r, r, shade)
            }
            drawRoundRect(face, cornerRadius = CornerRadius(r))
        }
    }

/** Pressed into the case: the shadow lies inside, at the top left. */
fun Modifier.sunken(radius: Dp, fill: Color, depth: Dp = 4.dp) = drawWithCache {
    val d = depth.toPx()
    val r = radius.toPx()
    val shape = outline(size, r)
    val native = shape.asAndroidPath()
    fun edge(color: Color) = blurred(color, d).apply { style = Paint.Style.STROKE; strokeWidth = d * 1.6f }
    val shade = edge(Color(0xFF6F6D61).copy(alpha = .6f))
    val lit = edge(Tone.lit.copy(alpha = .9f))
    onDrawBehind {
        drawPath(shape, fill)
        clipPath(shape) {
            drawIntoCanvas {
                val c = it.nativeCanvas
                c.save(); c.translate(-d * .7f, -d * .7f); c.drawPath(native, lit); c.restore()
                c.save(); c.translate(d * .7f, d * .7f); c.drawPath(native, shade); c.restore()
            }
        }
    }
}

/** The glass over the picture tube: fine lines and one reflection, both under the text. */
fun Modifier.glass(radius: Dp) = drawWithCache {
    val shape = outline(size, radius.toPx())
    val gap = 3.dp.toPx()
    val hair = 1.dp.toPx()
    val glow = Brush.radialGradient(
        listOf(Color.White.copy(alpha = .75f), Color.Transparent),
        Offset(size.width * .4f, size.height * .3f),
        size.maxDimension * .75f,
    )
    val glare = Path().apply {
        moveTo(size.width * .62f, 0f)
        lineTo(size.width * .86f, 0f)
        lineTo(size.width * .5f, size.height)
        lineTo(size.width * .26f, size.height)
        close()
    }
    onDrawBehind {
        clipPath(shape) {
            drawRect(glow)
            var y = 0f
            while (y < size.height) {
                drawRect(Tone.ink.copy(alpha = .035f), Offset(0f, y), Size(size.width, hair))
                y += gap
            }
            drawPath(glare, Color.White.copy(alpha = .28f))
        }
    }
}

/** A small lamp in a metal ring. */
@Composable
fun Light(color: Color?, modifier: Modifier = Modifier, size: Dp = 9.dp) {
    Box(
        modifier.size(size).drawBehind {
            val r = this.size.minDimension / 2
            if (color != null) {
                drawCircle(Brush.radialGradient(listOf(color.copy(alpha = .55f), Color.Transparent), center, r * 2.4f), r * 2.4f)
            }
            drawCircle(Brush.verticalGradient(listOf(Color(0xFF8E8C80), Color(0xFFF7F6F1))), r)
            val lens = color ?: Color(0xFFA9A89C)
            val shine = Offset(center.x - r * .25f, center.y - r * .3f)
            drawCircle(Brush.radialGradient(listOf(lerpWhite(lens), lens), shine, r * .9f), r * .76f)
        },
    )
}

private fun lerpWhite(c: Color) = androidx.compose.ui.graphics.lerp(c, Color.White, .6f)

/** A slotted screw, one in each corner of the case. */
@Composable
fun Screw(turn: Float, modifier: Modifier = Modifier) {
    Box(
        modifier.size(11.dp).drawBehind {
            val r = size.minDimension / 2
            drawCircle(Color(0xFF98968A), r, center + Offset(0f, 1.dp.toPx() * .6f))
            drawCircle(Brush.linearGradient(listOf(Color(0xFFFBFAF6), Color(0xFFB9B7AC))), r * .92f)
            val a = Math.toRadians(turn.toDouble())
            val v = Offset((Math.cos(a) * r * .7).toFloat(), (Math.sin(a) * r * .7).toFloat())
            drawLine(Color(0xFF7B796E), center - v, center + v, 1.4.dp.toPx())
        },
    )
}

package com.tumr.samples.halden

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameMillis
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.toSize
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

class MainActivity : ComponentActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val bars = SystemBarStyle.light(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT)
    enableEdgeToEdge(bars, bars)
    setContent { HaldenScreen() }
  }
}

/** A mechanical watch beats eight times a second; so does the second hand. */
private const val BEAT = 125L

@Composable
fun HaldenScreen() {
  var beat by remember { mutableLongStateOf(System.currentTimeMillis()) }
  // changes once a minute: everything but the hands follows this one
  var minute by remember { mutableLongStateOf(System.currentTimeMillis() / MINUTE * MINUTE) }
  // the long hands move every five seconds and are drawn again only then
  val step by remember { derivedStateOf { beat / 5000 } }
  LaunchedEffect(Unit) {
    while (true) {
      withFrameMillis { } // no frames, no beats: the clock rests in the background
      beat = System.currentTimeMillis() / BEAT * BEAT
      minute = beat / MINUTE * MINUTE
      delay(BEAT - System.currentTimeMillis() % BEAT)
    }
  }

  var place by rememberSaveable { mutableStateOf(homeCity().name) }
  val city = cities.first { it.name == place }
  var travel by rememberSaveable { mutableStateOf(0) } // minutes from now
  val at = minute + travel * MINUTE

  // the hands run to another city instead of jumping
  val shift by animateFloatAsState(
    (city.offset(at) + travel).toFloat(),
    spring(dampingRatio = 0.85f, stiffness = Spring.StiffnessMediumLow, visibilityThreshold = 0.1f),
    label = "hands",
  )

  val height = sunHeight(at, city).toFloat()
  var screen by remember { mutableStateOf(Size.Zero) }
  var dial by remember { mutableStateOf(Offset.Zero to 0f) }
  // the globe stays clear of the title above and the time strip below
  var room by remember { mutableFloatStateOf(0f) }
  val globe = minOf(dial.second * 1.2f, room - with(LocalDensity.current) { 14.dp.toPx() })
  val sky = Sky(
    screen,
    dial.first,
    globe,
    day = ((height + 8) / 20).coerceIn(0f, 1f),
    dusk = (1 - abs(height) / 14).coerceIn(0f, 1f),
  )

  Box(
    Modifier
      .fillMaxSize()
      .onSizeChanged { screen = it.toSize() },
  ) {
    Box(Modifier.fillMaxSize().graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawBehind { sky(sky) })
    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding().padding(20.dp)) {
      val clock = @Composable { modifier: Modifier ->
        Box(modifier.onSizeChanged { room = if (it.height > it.width) it.height / 2f else Float.MAX_VALUE }, contentAlignment = Alignment.Center) {
          Glass(
            sky,
            corner = 1000.dp,
            veil = 0.52f,
            modifier = Modifier
              .aspectRatio(1f)
              .onGloballyPositioned {
                val half = it.size.width / 2f
                dial = it.positionInRoot() + Offset(half, half) to half
              }
              .semantics { contentDescription = "${city.name}, ${clockText(localHours(at, city))}" },
          ) {
            DialFace(remember(city, at / DAY) { daylight(at, city) }, localHours(at, city), dateText(at, city, "%ta %<te"))
            Hands { (step * 5000 / 60_000.0 + shift) / 60 % 12 }
            SecondHand { beat % MINUTE / 1000f * 6f }
          }
        }
      }
      val rest = @Composable {
        TimeStrip(sky, travel) { travel = it }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
          for (other in cities) if (other != city) {
            CityCard(sky, other, city, at, Modifier.weight(1f)) { place = other.name }
          }
        }
      }
      if (maxWidth > maxHeight) {
        Row(horizontalArrangement = Arrangement.spacedBy(28.dp)) {
          clock(Modifier.fillMaxHeight().aspectRatio(1f, matchHeightConstraintsFirst = true))
          Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically)) {
            Header(city, at)
            rest()
          }
        }
      } else {
        Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(16.dp)) {
          Header(city, at)
          clock(Modifier.fillMaxWidth().weight(1f))
          rest()
        }
      }
    }
  }
}

private fun dateText(at: Long, city: City, pattern: String) = String.format(Locale.ENGLISH, pattern, calendar(at, city))

@Composable
private fun Header(city: City, at: Long) {
  val light = remember(city, at / DAY) { daylight(at, city) }
  Column {
    Text(city.name, color = Ink, fontSize = 34.sp, fontWeight = FontWeight.Light)
    Text(
      dateText(at, city, "%tA %<te %<tB") + (light?.let { ", sun ${clockText(it.rise)} to ${clockText(it.set)}" } ?: ""),
      color = InkSoft,
      fontSize = 15.sp,
    )
  }
}

/** Pull it to look ahead or back, up to a day; all clocks follow. A tap returns to now. */
@Composable
private fun TimeStrip(sky: Sky, travel: Int, onTravel: (Int) -> Unit) {
  val touch = LocalHapticFeedback.current
  val density = LocalDensity.current.density
  var pulled by remember { mutableFloatStateOf(0f) }
  fun go(minutes: Float) {
    pulled = minutes.coerceIn(-1440f, 1440f)
    val next = (pulled / 5).roundToInt() * 5
    if (next != travel) {
      if (next / 60 != travel / 60) touch.performHapticFeedback(HapticFeedbackType.TextHandleMove)
      onTravel(next)
    }
  }
  val label = when {
    travel == 0 -> "Now"
    travel > 0 -> "In ${spanText(travel)}"
    else -> "${spanText(-travel)} ago"
  }
  Glass(sky, corner = 30.dp, veil = 0.42f, modifier = Modifier.fillMaxWidth().height(60.dp)) {
    Canvas(
      Modifier
        .fillMaxSize()
        .clip(RoundedCornerShape(30.dp))
        .clickable(null, ripple(color = Color.White), onClickLabel = "Back to now", role = Role.Button) { go(0f) }
        .draggable(
          rememberDraggableState { go(pulled - it / PIXELS_PER_MINUTE / density) },
          Orientation.Horizontal,
          onDragStarted = { pulled = travel.toFloat() },
        )
        .semantics {
          contentDescription = "Time travel"
          stateDescription = label
          progressBarRangeInfo = ProgressBarRangeInfo(travel.toFloat(), -1440f..1440f)
          setProgress { go(it); true }
        },
    ) {
      val step = 15 * PIXELS_PER_MINUTE * density
      val first = travel / 15f
      for (i in -96..96) {
        val x = center.x + (i - first) * step
        if (x < 0 || x > size.width) continue
        val hour = i % 4 == 0
        val fade = 1 - abs(x - center.x) / center.x
        drawLine(Ink, Offset(x, size.height - 8.dp.toPx()), Offset(x, size.height - (if (hour) 20 else 14).dp.toPx()), 1.2f.dp.toPx(), StrokeCap.Round, alpha = fade * if (hour) 0.8f else 0.4f)
      }
      drawLine(Signal, Offset(center.x, size.height - 5.dp.toPx()), Offset(center.x, size.height - 24.dp.toPx()), 2.dp.toPx(), StrokeCap.Round)
    }
    Text(label, color = Ink, fontSize = 15.sp, fontWeight = FontWeight.Medium, modifier = Modifier.align(Alignment.TopCenter).padding(top = 8.dp))
  }
}

private const val PIXELS_PER_MINUTE = 0.7f

private val Numbers = TextStyle(fontFeatureSettings = "tnum")

@Composable
private fun CityCard(sky: Sky, city: City, base: City, at: Long, modifier: Modifier, onClick: () -> Unit) {
  val hours = localHours(at, city)
  Glass(sky, corner = 26.dp, veil = 0.34f, modifier = modifier) {
    Column(
      Modifier
        .fillMaxWidth()
        .clip(RoundedCornerShape(26.dp))
        .clickable(null, ripple(color = Color.White), onClickLabel = "Show on the large dial", role = Role.Button, onClick = onClick)
        .padding(horizontal = 6.dp, vertical = 14.dp),
      horizontalAlignment = Alignment.CenterHorizontally,
    ) {
      SmallDial(hours, sunHeight(at, city) > -0.833, Modifier.size(58.dp))
      Text(city.name, color = Ink, fontSize = 15.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 10.dp))
      Text(clockText(hours), color = Ink, fontSize = 24.sp, fontWeight = FontWeight.Light, style = Numbers)
      Text(differenceText(at, city, base), color = InkSoft, fontSize = 12.sp, maxLines = 1)
      Text(dayText(at, city, base) ?: "Today", color = InkSoft, fontSize = 12.sp, maxLines = 1)
    }
  }
}

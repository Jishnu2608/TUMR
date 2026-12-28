package com.tumr.samples.hardware

import android.view.HapticFeedbackConstants
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

private val type = TextStyle(
    fontFamily = FontFamily.Monospace, fontSize = 13.sp, lineHeight = 18.sp, color = Tone.ink,
    // every line of the screen is equally high, also in a text of several lines
    lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None),
)

/** The whole device: a light case with a screen and keys. Upright one above the other, else side by side. */
@Composable
fun Panel(app: MainActivity) {
    BoxWithConstraints(
        Modifier.fillMaxSize().background(Tone.case)
            .windowInsetsPadding(WindowInsets.systemBars.union(WindowInsets.displayCutout))
            .padding(horizontal = 16.dp, vertical = 8.dp),
    ) {
        if (maxWidth > maxHeight) {
            Row(horizontalArrangement = Arrangement.spacedBy(20.dp)) {
                Column(Modifier.weight(1f).fillMaxHeight()) {
                    Plate()
                    Screen(app, Modifier.weight(1f))
                }
                Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) { Keys(app, 48.dp) }
            }
        } else {
            val key = if (maxHeight < 700.dp) 46.dp else 54.dp
            Column {
                Plate()
                Screen(app, Modifier.weight(1f))
                Spacer(Modifier.height(16.dp))
                Keys(app, key)
            }
        }
    }
}

/** The name, engraved: the light catches its lower edge. */
@Composable
private fun Plate() {
    Row(Modifier.fillMaxWidth().padding(bottom = 10.dp).height(34.dp), verticalAlignment = Alignment.CenterVertically) {
        Screw(35f)
        Spacer(Modifier.width(10.dp))
        Text("Hardware Scan", style = type.copy(
            fontSize = 19.sp, fontWeight = FontWeight.Bold, color = Tone.print,
            shadow = Shadow(Color.White, Offset(1.5f, 2.5f), 1f),
        ))
        Spacer(Modifier.weight(1f))
        Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
            repeat(7) { Box(Modifier.width(4.dp).height(20.dp).sunken(2.dp, Color(0xFF8B897D), 1.dp)) }
        }
        Spacer(Modifier.width(10.dp))
        Screw(-20f)
    }
}

@Composable
private fun Screen(app: MainActivity, modifier: Modifier) {
    Box(modifier.fillMaxWidth().raised(22.dp).padding(11.dp)) {
        Column(Modifier.fillMaxSize().sunken(14.dp, Tone.glass, 5.dp).glass(14.dp).padding(horizontal = 14.dp, vertical = 12.dp)) {
            val list = rememberLazyListState()
            val lines = app.console.lines
            LaunchedEffect(lines.size, lines.lastOrNull()) { if (lines.isNotEmpty()) list.animateScrollToItem(lines.lastIndex) }
            LazyColumn(Modifier.weight(1f).fillMaxWidth(), list) {
                items(lines.size) { i ->
                    val l = lines[i]
                    Text(
                        l.text,
                        Modifier.padding(top = if (l.ink == Ink.Command && i > 0) 8.dp else 0.dp),
                        style = type.copy(
                            color = when (l.ink) {
                                Ink.Command, Ink.Plain -> Tone.ink
                                Ink.Dim -> Tone.dim
                                Ink.Ok -> Tone.ok
                                Ink.Attention -> Tone.attention
                                Ink.Failed -> Tone.failed
                            },
                            fontWeight = if (l.ink == Ink.Command) FontWeight.Bold else FontWeight.Normal,
                        ),
                    )
                }
            }
            Status(app)
            Prompt(app)
        }
    }
}

@Composable
private fun Status(app: MainActivity) {
    val now = app.current?.let { "running ${it.key}" } ?: "idle"
    Row(
        Modifier.fillMaxWidth().padding(vertical = 6.dp).background(Tone.ink, RoundedCornerShape(3.dp))
            .padding(horizontal = 8.dp, vertical = 3.dp),
    ) {
        val s = type.copy(color = Tone.glass, fontSize = 12.sp, lineHeight = 16.sp)
        Text(now, Modifier.weight(1f), style = s, maxLines = 1)
        if (app.scanning) Text("${progressBar(app.scanDone, app.scanTotal, 10)} ${app.scanDone}/${app.scanTotal}", style = s, maxLines = 1)
    }
}

@Composable
private fun Prompt(app: MainActivity) {
    Row(Modifier.fillMaxWidth().height(32.dp), verticalAlignment = Alignment.CenterVertically) {
        Text("> ", style = type.copy(fontWeight = FontWeight.Bold))
        BasicTextField(
            value = app.typed,
            onValueChange = app::type,
            modifier = Modifier.weight(1f).semantics { contentDescription = "Type: $PHRASE, or a command" },
            textStyle = type,
            singleLine = true,
            cursorBrush = SolidColor(Tone.ink),
            keyboardOptions = KeyboardOptions(KeyboardCapitalization.None, autoCorrectEnabled = false, imeAction = ImeAction.Go),
            keyboardActions = KeyboardActions { app.enter() },
            decorationBox = { field ->
                Box(Modifier.fillMaxHeight(), contentAlignment = Alignment.CenterStart) {
                    if (app.typed.isEmpty()) Text("help, or $PHRASE", style = type.copy(color = Tone.dim), maxLines = 1)
                    field()
                }
            },
        )
    }
}

@Composable
private fun Keys(app: MainActivity, height: Dp) {
    Column(verticalArrangement = Arrangement.spacedBy(7.dp)) {
        for (row in app.tests.chunked(3)) {
            Row(horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                for (t in row) Key(t.key, t.label, app.lamps[t.id] ?: Lamp.Off, height, Modifier.weight(1f)) { app.runTest(t) }
            }
        }
        Row(Modifier.padding(top = 3.dp), horizontalArrangement = Arrangement.spacedBy(7.dp)) {
            if (app.scanning) {
                Key("Stop", "Stop the scan", null, height, Modifier.weight(2f).padding(end = 3.5.dp), signal = true) { app.stopScan() }
            } else {
                Key("Scan all", "Run every test that needs nobody's hands", null, height, Modifier.weight(2f).padding(end = 3.5.dp), signal = true) { app.scan() }
            }
            Key("Clear", "Clear the screen", null, height, Modifier.weight(1f)) { app.console.clear() }
        }
    }
}

/** A key with travel: the cap sinks into its well and its side disappears. */
@Composable
private fun Key(
    name: String,
    about: String,
    lamp: Lamp?,
    height: Dp,
    modifier: Modifier,
    signal: Boolean = false,
    press: () -> Unit,
) {
    val touch = remember { MutableInteractionSource() }
    val pressed by touch.collectIsPressedAsState()
    val focused by touch.collectIsFocusedAsState()
    val down by animateFloatAsState(if (pressed) 1f else 0f, tween(if (pressed) 40 else 140), label = "key")
    val view = LocalView.current
    Box(
        modifier.height(height).sunken(13.dp, Tone.well, 3.dp)
            .clickable(touch, null, role = Role.Button) {
                view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                press()
            }
            .semantics {
                contentDescription = about
                if (lamp != null) stateDescription = lamp.name
            }
            .padding(4.dp),
    ) {
        // the side of the cap, seen while it stands up
        Box(Modifier.fillMaxSize().background(if (signal) Color(0xFFB34E1C) else Tone.side, RoundedCornerShape(10.dp)))
        val cap = if (signal) Color(0xFFFF9A63) to Tone.signal else Color(0xFFFDFCF9) to Color(0xFFE9E8E1)
        Box(
            Modifier.fillMaxSize().padding(bottom = 5.dp).graphicsLayer { translationY = down * 4.dp.toPx() }
                .raised(10.dp, 1.dp, cap.first, cap.second)
                .then(if (focused) Modifier.border(2.dp, Tone.ink, RoundedCornerShape(10.dp)) else Modifier),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                name,
                Modifier.padding(top = if (lamp != null) 7.dp else 0.dp),
                style = type.copy(fontSize = 12.sp, fontWeight = FontWeight.Bold, color = if (signal) Color(0xFF2A1206) else Tone.print),
                maxLines = 1,
                softWrap = false,
            )
            if (lamp != null) Lens(lamp, Modifier.align(Alignment.TopEnd).offset((-7).dp, 6.dp))
        }
    }
}

@Composable
private fun Lens(lamp: Lamp, modifier: Modifier) {
    if (lamp == Lamp.Running) {
        val beat by rememberInfiniteTransition(label = "lamp").animateFloat(
            .35f, 1f, infiniteRepeatable(tween(380), RepeatMode.Reverse), label = "beat",
        )
        Light(Color(0xFFF5A300), modifier.graphicsLayer { alpha = beat }, 8.dp)
    } else {
        Light(
            when (lamp) {
                Lamp.Ok -> Color(0xFF27B35A)
                Lamp.Attention -> Color(0xFFF5A300)
                Lamp.Failed -> Color(0xFFE0362B)
                else -> null
            },
            modifier,
            8.dp,
        )
    }
}

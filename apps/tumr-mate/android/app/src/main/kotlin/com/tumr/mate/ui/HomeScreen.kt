package com.tumr.mate.ui

import android.graphics.BitmapFactory
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.core.graphics.drawable.toBitmap
import com.tumr.mate.R
import com.tumr.mate.data.Engine
import com.tumr.mate.data.Entry
import com.tumr.mate.data.OwnApp
import com.tumr.mate.data.Project
import com.tumr.mate.data.Projects
import com.tumr.mate.data.Way
import com.tumr.mate.link.Choice
import com.tumr.mate.link.Crash
import com.tumr.mate.link.Limit
import com.tumr.mate.link.Offer
import com.tumr.mate.link.Running
import com.tumr.mate.link.Wifi
import com.tumr.mate.link.WifiState
import kotlinx.coroutines.delay

/** What a person can do in Mate's list. */
interface HomeActions {
  fun open(entry: Entry, way: Way)
  fun forget(project: Project)
  fun remove(apps: List<OwnApp>)
  fun chosen(limit: Limit, choice: Choice)
  fun sideBySide(entry: Entry)
  fun pair(offer: Offer)
  fun connect(on: Boolean)
  fun forgetPc()
  fun read()
}

/** MATE-133: the logo. A custom Mate has a name of its own. */
@Composable
private fun Heading(name: String) {
  if (name != "TUMR Mate") return Text(name, Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineLarge)
  // as wide as it is drawn, wider with larger type, and never wider than the screen
  Image(
    painterResource(R.drawable.logo_mate), name,
    Modifier.semantics { heading() }.widthIn(max = 294.dp * LocalDensity.current.fontScale.coerceAtLeast(1f)).fillMaxWidth().aspectRatio(562f / 88f),
  )
}

/** Mate's own screen: the projects TUMR has sent, or how to send the first one. */
@Composable
fun HomeScreen(list: List<Entry>, broken: List<String>, working: Boolean, act: HomeActions, onAbout: () -> Unit) {
  val crash = Running.crash
  val opening = Running.opening
  val busy = working || opening != null
  var forget by remember { mutableStateOf<Project?>(null) }
  forget?.let { p -> ForgetDialog(p, onNo = { forget = null }) { forget = null; act.forget(p) } }
  Wifi.offer?.let { o -> PairDialog(o, onNo = { Wifi.offer = null }) { act.pair(o) } }
  val own = list.mapNotNull { it.own }
  var cleaning by remember { mutableStateOf(false) }
  if (cleaning) CleanDialog(own, onNo = { cleaning = false }) { cleaning = false; act.remove(it) }
  Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
    Box {
      Column(
        Modifier.safeDrawingPadding().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
      ) {
        Heading(LocalContext.current.run { applicationInfo.loadLabel(packageManager).toString() })
        PcLine(busy, act)
        Spacer(Modifier.height(4.dp))
        if (crash != null) {
          CrashCard(crash, busy, onOpen = list.find { it.id == crash.id && it.project != null }?.let { { act.open(it, Way.MATE) } }, act::read)
        }
        Running.limit?.let { LimitCard(it) { choice -> act.chosen(it, choice) } }
        broken.forEach { Text(stringResource(R.string.broken, it), color = MaterialTheme.colorScheme.error) }
        if (list.isEmpty()) {
          Text(stringResource(R.string.empty_title), Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge)
        } else {
          Text(stringResource(R.string.projects), Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge)
          list.forEach { e -> ProjectRow(e, enabled = !busy, onForget = { forget = e.project }, act) }
          if (own.isNotEmpty()) TextButton({ cleaning = true }, enabled = !busy, contentPadding = PaddingValues(0.dp), shape = RoundedCornerShape(4.dp)) { Text(stringResource(R.string.clean_up)) }
          Spacer(Modifier.height(12.dp))
        }
        // MATE-159: under the list, as its coming and going would move every project
        Wifi.pc?.takeIf { Wifi.state == WifiState.UNREACHABLE }?.let {
          Text(stringResource(R.string.wifi_unreachable_help, it.name), color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Text(stringResource(R.string.empty_text), color = MaterialTheme.colorScheme.onSurfaceVariant)
        Surface(Modifier.fillMaxWidth(), shape = RoundedCornerShape(10.dp)) {
          Text(stringResource(R.string.empty_command), Modifier.padding(16.dp), fontFamily = FontFamily.Monospace)
        }
        Text(stringResource(R.string.shared_title), Modifier.padding(top = 12.dp).semantics { heading() }, style = MaterialTheme.typography.titleMedium)
        Text(stringResource(R.string.shared), color = MaterialTheme.colorScheme.onSurfaceVariant)
        TextButton(onAbout, contentPadding = PaddingValues(0.dp), shape = RoundedCornerShape(4.dp)) { Text(stringResource(R.string.about)) }
        Spacer(Modifier.height(96.dp)) // room under the last line for what stands at the bottom
      }
      Now(opening, Modifier.align(Alignment.BottomCenter))
    }
  }
}

/**
 * What happens now, at the bottom and over the list. MATE-159: above the list it pushed every
 * project down, and a second tap in the same place opened its neighbour.
 */
@Composable
private fun Now(opening: String?, modifier: Modifier) {
  val going = opening?.let { stringResource(R.string.opening, it) }
    ?: Running.asked?.let { stringResource(R.string.pc_starts, it.name) }
    ?: Running.building?.let { stringResource(R.string.own_builds, it) }
  val failure = Running.failure.takeIf { going == null }
  val text = going ?: failure ?: return
  Surface(
    modifier.safeDrawingPadding().padding(16.dp).fillMaxWidth().semantics { liveRegion = if (failure == null) LiveRegionMode.Polite else LiveRegionMode.Assertive },
    shape = RoundedCornerShape(10.dp),
    color = if (failure == null) MaterialTheme.colorScheme.surfaceContainerHigh else MaterialTheme.colorScheme.errorContainer,
    contentColor = if (failure == null) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onErrorContainer,
    shadowElevation = 6.dp,
  ) {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
      Text(text)
      if (failure == null) LinearProgressIndicator(Modifier.fillMaxWidth())
      else TextButton({ Running.failure = null }, contentPadding = PaddingValues(0.dp), shape = RoundedCornerShape(4.dp)) { Text(stringResource(R.string.dismiss)) }
    }
  }
}

/** What happened, where, and the way back into the project. */
@OptIn(ExperimentalLayoutApi::class) // FlowRow, in the Compose of the older engine
@Composable
private fun CrashCard(crash: Crash, busy: Boolean, onOpen: (() -> Unit)?, onRead: () -> Unit) {
  var details by rememberSaveable(crash) { mutableStateOf(false) }
  Surface(
    Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Assertive },
    shape = RoundedCornerShape(10.dp),
    color = MaterialTheme.colorScheme.errorContainer,
    contentColor = MaterialTheme.colorScheme.onErrorContainer,
  ) {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
      Text(stringResource(R.string.crashed, crash.name), style = MaterialTheme.typography.titleMedium, modifier = Modifier.semantics { heading() })
      SelectionContainer {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
          Text(crash.reason)
          if (crash.place != null) Text(crash.place, fontFamily = FontFamily.Monospace)
          if (details) {
            Text(
              crash.details,
              Modifier.heightIn(max = 320.dp).verticalScroll(rememberScrollState()).horizontalScroll(rememberScrollState()),
              fontFamily = FontFamily.Monospace,
              style = MaterialTheme.typography.bodySmall,
              softWrap = false,
            )
          }
        }
      }
      FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        val colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.onErrorContainer)
        if (onOpen != null) TextButton(onOpen, enabled = !busy, colors = colors) { Text(stringResource(R.string.open_again)) }
        if (crash.details.isNotEmpty()) {
          TextButton({ details = !details }, colors = colors) { Text(stringResource(if (details) R.string.hide_details else R.string.details)) }
        }
        TextButton(onRead, colors = colors) { Text(stringResource(R.string.dismiss)) }
      }
    }
  }
}

/** The project ended at something that does not work in Mate: what, and the way out (MATE-040). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun LimitCard(limit: Limit, onChoice: (Choice) -> Unit) = Surface(
  Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
  shape = RoundedCornerShape(10.dp),
  border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
) {
  Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
    Text(stringResource(R.string.limit_ended, limit.name), style = MaterialTheme.typography.titleMedium, modifier = Modifier.semantics { heading() })
    Text(limit.text)
    Text(stringResource(R.string.limit_more), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
      TextButton({ onChoice(Choice.OWN_APP) }) { Text(stringResource(R.string.limit_own)) }
      TextButton({ onChoice(Choice.STAY) }) { Text(stringResource(R.string.limit_stay)) }
    }
  }
}

/** MATE-170: the project's own icon, small; one without shows its first letter, quietly. */
@Composable
private fun ProjectIcon(entry: Entry) {
  val app = LocalContext.current.applicationContext
  val file = remember(entry.id) { Projects(app).icon(entry.id) }
  val icon = remember(entry.id, file.lastModified()) {
    BitmapFactory.decodeFile(file.path)?.asImageBitmap()
      ?: entry.own?.let { runCatching { app.packageManager.getApplicationIcon(it.packageName).toBitmap(128, 128).asImageBitmap() }.getOrNull() }
  }
  Box(
    Modifier.padding(start = 14.dp).size(38.dp).clip(RoundedCornerShape(9.dp)).background(MaterialTheme.colorScheme.surfaceContainerHighest).clearAndSetSemantics {},
    contentAlignment = Alignment.Center,
  ) {
    if (icon != null) Image(icon, null, Modifier.fillMaxSize())
    else Text(entry.name.firstOrNull(Char::isLetterOrDigit)?.uppercase() ?: "T", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.titleMedium)
  }
}

@Composable
private fun ProjectRow(entry: Entry, enabled: Boolean, onForget: () -> Unit, act: HomeActions) {
  var menu by remember { mutableStateOf(false) }
  val more = stringResource(R.string.more, entry.name)
  val place = stringResource(
    when {
      entry.project?.demo == true -> R.string.demo
      entry.own == null -> R.string.in_mate
      entry.project == null -> R.string.own_app
      entry.way == Way.OWN -> R.string.both_own
      else -> R.string.both_mate
    },
  )
  Surface(onClick = { act.open(entry, entry.way) }, enabled = enabled, modifier = Modifier.fillMaxWidth(), shape = RoundedCornerShape(10.dp)) {
    Row(verticalAlignment = Alignment.CenterVertically) {
      ProjectIcon(entry)
      Column(Modifier.weight(1f).padding(horizontal = 14.dp, vertical = 14.dp)) {
        Text(entry.name, style = MaterialTheme.typography.titleMedium)
        Text(stringResource(R.string.kind_and_place, engineName(entry.engine), place), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
      }
      TextButton({ menu = true }, Modifier.semantics { contentDescription = more }, enabled = enabled) {
        Text("⋮", style = MaterialTheme.typography.titleLarge)
        DropdownMenu(menu, { menu = false }) {
          if (entry.project != null) DropdownMenuItem({ Text(stringResource(R.string.open_mate)) }, onClick = { menu = false; act.open(entry, Way.MATE) })
          if (entry.own != null) DropdownMenuItem({ Text(stringResource(R.string.open_own)) }, onClick = { menu = false; act.open(entry, Way.OWN) })
          if (entry.own != null && entry.project != null) DropdownMenuItem({ Text(stringResource(R.string.side_by_side)) }, onClick = { menu = false; act.sideBySide(entry) })
          if (entry.project != null) DropdownMenuItem({ Text(stringResource(R.string.forget)) }, onClick = { menu = false; onForget() })
          if (entry.own != null) DropdownMenuItem({ Text(stringResource(R.string.remove_own)) }, onClick = { menu = false; act.remove(listOf(entry.own)) })
        }
      }
    }
  }
}

/** The PC this phone is paired with, and whether it is there (MATE-101). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun PcLine(busy: Boolean, act: HomeActions) {
  val pc = Wifi.pc
  Column(Modifier.semantics { liveRegion = LiveRegionMode.Polite }) {
    Wifi.problem?.let { said ->
      Text(said, color = MaterialTheme.colorScheme.error)
      // an old code was opened, and the PC from before is there: read once, it is of no more use
      LaunchedEffect(said, Wifi.state) {
        if (Wifi.state == WifiState.CONNECTED) {
          delay(8_000)
          Wifi.problem = null
        }
      }
    }
    if (pc == null) return@Column
    // one line each: the list under it stays where it is
    val text = when (Wifi.state) {
      WifiState.CONNECTED -> R.string.wifi_connected
      WifiState.CONNECTING -> R.string.wifi_connecting
      WifiState.UNREACHABLE -> R.string.wifi_unreachable
      WifiState.FORGOTTEN -> R.string.wifi_forgotten
      WifiState.OFF -> R.string.wifi_off
    }
    Text(stringResource(text, pc.name), color = MaterialTheme.colorScheme.onSurfaceVariant)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
      val none = PaddingValues(0.dp)
      when (Wifi.state) {
        WifiState.CONNECTED, WifiState.CONNECTING -> TextButton({ act.connect(false) }, enabled = !busy, contentPadding = none, shape = RoundedCornerShape(4.dp)) { Text(stringResource(R.string.wifi_disconnect)) }
        WifiState.FORGOTTEN -> Unit
        else -> TextButton({ act.connect(true) }, enabled = !busy, contentPadding = none, shape = RoundedCornerShape(4.dp)) { Text(stringResource(R.string.wifi_connect)) }
      }
      if (Wifi.state != WifiState.CONNECTED) TextButton(act::forgetPc, enabled = !busy, contentPadding = none, shape = RoundedCornerShape(4.dp)) { Text(stringResource(R.string.wifi_forget)) }
    }
  }
}

@Composable
private fun PairDialog(offer: Offer, onNo: () -> Unit, onYes: () -> Unit) = AlertDialog(
  onDismissRequest = onNo,
  title = { Text(stringResource(R.string.pair_title, offer.name)) },
  text = {
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
      Text(stringResource(R.string.pair_text))
      // read out digit by digit
      val spoken = offer.digits.toList().joinToString(" ")
      Text(offer.digits, Modifier.semantics { contentDescription = spoken }, fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.headlineMedium)
    }
  },
  confirmButton = { TextButton(onYes) { Text(stringResource(R.string.wifi_connect)) } },
  dismissButton = { TextButton(onNo) { Text(stringResource(R.string.cancel)) } },
)

@Composable
private fun ForgetDialog(project: Project, onNo: () -> Unit, onYes: () -> Unit) = AlertDialog(
  onDismissRequest = onNo,
  title = { Text(stringResource(R.string.forget_title, project.name)) },
  text = { Text(stringResource(R.string.forget_text)) },
  confirmButton = { TextButton(onYes) { Text(stringResource(R.string.forget), color = MaterialTheme.colorScheme.error) } },
  dismissButton = { TextButton(onNo) { Text(stringResource(R.string.cancel)) } },
)

/** Which own apps to remove. None is chosen at first, and Android asks about each. */
@Composable
private fun CleanDialog(apps: List<OwnApp>, onNo: () -> Unit, onYes: (List<OwnApp>) -> Unit) {
  var chosen by remember { mutableStateOf(emptySet<String>()) }
  AlertDialog(
    onDismissRequest = onNo,
    title = { Text(stringResource(R.string.clean_title)) },
    text = {
      Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(stringResource(R.string.clean_text))
        apps.forEach { a ->
          val on = a.id in chosen
          Row(
            Modifier.fillMaxWidth().heightIn(min = 48.dp).toggleable(on, role = Role.Checkbox) { chosen = if (it) chosen + a.id else chosen - a.id },
            verticalAlignment = Alignment.CenterVertically,
          ) {
            Checkbox(on, onCheckedChange = null)
            Text(a.name, Modifier.padding(start = 12.dp))
          }
        }
      }
    },
    confirmButton = {
      TextButton({ onYes(apps.filter { it.id in chosen }) }, enabled = chosen.isNotEmpty()) { Text(stringResource(R.string.remove)) }
    },
    dismissButton = { TextButton(onNo) { Text(stringResource(R.string.cancel)) } },
  )
}

private fun engineName(engine: Engine) = when (engine) {
  Engine.WEB -> "Web"
  Engine.REACT_NATIVE -> "React Native"
  Engine.FLUTTER -> "Flutter"
  Engine.APK -> "Kotlin / Java"
}

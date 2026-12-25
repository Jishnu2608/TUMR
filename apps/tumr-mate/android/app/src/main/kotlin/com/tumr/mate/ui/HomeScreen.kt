package com.tumr.mate.ui

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import com.tumr.mate.R
import com.tumr.mate.data.Engine
import com.tumr.mate.data.Project
import com.tumr.mate.data.ProjectList
import com.tumr.mate.link.Crash
import com.tumr.mate.link.Running

/** Mate's own screen: the projects TUMR has sent, or how to send the first one. */
@Composable
fun HomeScreen(list: ProjectList, working: Boolean, onOpen: (Project) -> Unit, onForget: (Project) -> Unit, onRead: () -> Unit, onAbout: () -> Unit) {
  val crash = Running.crash
  val opening = Running.opening
  val busy = working || opening != null
  var forget by remember { mutableStateOf<Project?>(null) }
  forget?.let { p -> ForgetDialog(p, onNo = { forget = null }) { forget = null; onForget(p) } }
  Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
    Column(
      Modifier.safeDrawingPadding().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 32.dp),
      verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
      Text(LocalContext.current.run { applicationInfo.loadLabel(packageManager).toString() }, style = MaterialTheme.typography.headlineLarge, modifier = Modifier.semantics { heading() })
      Spacer(Modifier.height(12.dp))
      if (crash != null) {
        CrashCard(crash, busy, onOpen = list.projects.find { it.id == crash.id }?.let { { onOpen(it) } }, onRead)
      }
      if (opening != null) {
        Column(Modifier.semantics { liveRegion = LiveRegionMode.Polite }, verticalArrangement = Arrangement.spacedBy(12.dp)) {
          Text(stringResource(R.string.opening, opening), style = MaterialTheme.typography.titleLarge)
          LinearProgressIndicator(Modifier.fillMaxWidth())
        }
      } else {
        Running.failure?.let {
          Text(it, Modifier.semantics { liveRegion = LiveRegionMode.Assertive }, color = MaterialTheme.colorScheme.error)
        }
      }
      list.broken.forEach { Text(stringResource(R.string.broken, it), color = MaterialTheme.colorScheme.error) }
      if (list.projects.isEmpty()) {
        Text(stringResource(R.string.empty_title), style = MaterialTheme.typography.titleLarge)
      } else {
        Text(stringResource(R.string.projects), style = MaterialTheme.typography.titleLarge)
        list.projects.forEach { ProjectRow(it, enabled = !busy, onForget = { forget = it }) { onOpen(it) } }
        Spacer(Modifier.height(12.dp))
      }
      Text(stringResource(R.string.empty_text), color = MaterialTheme.colorScheme.onSurfaceVariant)
      Surface(Modifier.fillMaxWidth(), shape = RoundedCornerShape(10.dp)) {
        Text(stringResource(R.string.empty_command), Modifier.padding(16.dp), fontFamily = FontFamily.Monospace)
      }
      Text(stringResource(R.string.shared_title), Modifier.padding(top = 12.dp).semantics { heading() }, style = MaterialTheme.typography.titleMedium)
      Text(stringResource(R.string.shared), color = MaterialTheme.colorScheme.onSurfaceVariant)
      TextButton(onAbout, contentPadding = PaddingValues(0.dp)) { Text(stringResource(R.string.about)) }
    }
  }
}

/** What happened, where, and the way back into the project. */
@OptIn(ExperimentalLayoutApi::class) // FlowRow, in the Compose of the Mate for Expo SDK 57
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

@Composable
private fun ProjectRow(project: Project, enabled: Boolean, onForget: () -> Unit, onOpen: () -> Unit) {
  var menu by remember { mutableStateOf(false) }
  val more = stringResource(R.string.more, project.name)
  Surface(onClick = onOpen, enabled = enabled, modifier = Modifier.fillMaxWidth(), shape = RoundedCornerShape(10.dp)) {
    Row(verticalAlignment = Alignment.CenterVertically) {
      Column(Modifier.weight(1f).padding(horizontal = 16.dp, vertical = 14.dp)) {
        Text(project.name, style = MaterialTheme.typography.titleMedium)
        Text(engineName(project.engine), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
      }
      TextButton({ menu = true }, Modifier.semantics { contentDescription = more }, enabled = enabled) {
        Text("⋮", style = MaterialTheme.typography.titleLarge)
        DropdownMenu(menu, { menu = false }) {
          DropdownMenuItem({ Text(stringResource(R.string.forget)) }, onClick = { menu = false; onForget() })
        }
      }
    }
  }
}

@Composable
private fun ForgetDialog(project: Project, onNo: () -> Unit, onYes: () -> Unit) = AlertDialog(
  onDismissRequest = onNo,
  title = { Text(stringResource(R.string.forget_title, project.name)) },
  text = { Text(stringResource(R.string.forget_text)) },
  confirmButton = { TextButton(onYes) { Text(stringResource(R.string.forget), color = MaterialTheme.colorScheme.error) } },
  dismissButton = { TextButton(onNo) { Text(stringResource(R.string.cancel)) } },
)

private fun engineName(engine: Engine) = when (engine) {
  Engine.WEB -> "Web"
  Engine.REACT_NATIVE -> "React Native"
  Engine.FLUTTER -> "Flutter"
  Engine.APK -> "Kotlin / Java"
}

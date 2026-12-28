package com.tumr.mate.ui

import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import com.tumr.mate.R
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** Software of others in Mate; [text] is the asset with its licence. Written by the build (`Notices`). */
private data class Notice(val name: String, val version: String, val inside: String, val licence: String, val text: String)

private class About(val version: String, val engines: List<Pair<String, String>>, val notices: List<Notice>)

private fun Context.asset(name: String) = assets.open(name).use { it.readBytes().decodeToString() }

private fun load(context: Context): About {
  val modules = JSONObject(context.asset("native-modules.json"))
  val older = runCatching { JSONObject(context.asset("older/native-modules.json")) }.getOrNull()
  val list = JSONArray(context.asset("notices/index.json"))
  return About(
    context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty(),
    listOf("React Native" to "react-native", "Expo" to "expo", "Flutter" to "flutter").map { (name, key) ->
      // MATE-139: two versions of React Native and Expo are inside
      name to listOfNotNull(modules.optString(key), older?.optString(key)).distinct().joinToString(", ")
    },
    List(list.length()) { i ->
      list.getJSONObject(i).run { Notice(getString("name"), getString("version"), getString("in"), getString("licence"), getString("text")) }
    },
  )
}

/** Asset name of Mate's own licence (`apps/tumr-mate/LICENSE`); no library has it as its name. */
private const val OWN = "tumr-mate"

/** Versions, what projects share, Mate's licence, and the software of others in Mate. */
@Composable
fun AboutScreen(onBack: () -> Unit) {
  val context = LocalContext.current
  var open by rememberSaveable { mutableStateOf<String?>(null) }
  val about by produceState<About?>(null) { value = withContext(Dispatchers.IO) { load(context) } }
  val text = open
  if (text == OWN) {
    LicenceText(stringResource(R.string.own_licence), OWN) { open = null }
    return
  }
  if (text != null) {
    val notice = about?.notices?.find { it.name == text }
    if (notice != null) LicenceText(notice.name, notice.text) { open = null }
    return
  }
  BackHandler(onBack = onBack)
  Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
    LazyColumn(Modifier.safeDrawingPadding(), contentPadding = PaddingValues(horizontal = 24.dp, vertical = 16.dp)) {
      item {
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
          Head(stringResource(R.string.about), onBack)
          about?.let { a ->
            Text(stringResource(R.string.version, a.version))
            Text(stringResource(R.string.engines), style = MaterialTheme.typography.titleMedium, modifier = Modifier.semantics { heading() })
            a.engines.forEach { (name, version) -> Text("$name $version", color = MaterialTheme.colorScheme.onSurfaceVariant) }
          }
          Text(stringResource(R.string.shared_title), style = MaterialTheme.typography.titleMedium, modifier = Modifier.semantics { heading() })
          Text(stringResource(R.string.shared), color = MaterialTheme.colorScheme.onSurfaceVariant)
          Column(Modifier.fillMaxWidth().clickable(role = Role.Button) { open = OWN }.padding(vertical = 12.dp), Arrangement.spacedBy(4.dp)) {
            Text(stringResource(R.string.own_licence), style = MaterialTheme.typography.titleMedium)
            Text(stringResource(R.string.own_licence_short), color = MaterialTheme.colorScheme.onSurfaceVariant)
          }
          Text(
            stringResource(R.string.notices),
            Modifier.padding(top = 12.dp).semantics { heading() },
            style = MaterialTheme.typography.titleMedium,
          )
        }
      }
      items(about?.notices.orEmpty(), key = { it.name }) { n ->
        Column(Modifier.fillMaxWidth().clickable { open = n.name }.padding(vertical = 12.dp)) {
          Text(listOf(n.name, n.version).filter { it.isNotEmpty() }.joinToString(" "))
          val inside = if (n.inside.isEmpty()) "" else ", " + stringResource(R.string.part_in, n.inside)
          Text(n.licence + inside, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      }
    }
  }
}

@Composable
private fun LicenceText(title: String, asset: String, onBack: () -> Unit) {
  BackHandler(onBack = onBack)
  val context = LocalContext.current
  // by lines: Flutter's text has more than twenty thousand
  val lines by produceState(emptyList<String>(), asset) { value = withContext(Dispatchers.IO) { context.asset("notices/$asset.txt").lines() } }
  Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
    LazyColumn(Modifier.safeDrawingPadding(), contentPadding = PaddingValues(horizontal = 24.dp, vertical = 16.dp)) {
      item { Head(title, onBack) }
      items(lines) { Text(it, fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodySmall) }
    }
  }
}

@Composable
private fun Head(title: String, onBack: () -> Unit) = Column {
  Text(
    stringResource(R.string.back),
    Modifier.clickable(role = Role.Button, onClick = onBack).padding(vertical = 14.dp),
    color = MaterialTheme.colorScheme.primary,
    style = MaterialTheme.typography.labelLarge,
  )
  Text(title, Modifier.padding(bottom = 8.dp).semantics { heading() }, style = MaterialTheme.typography.headlineMedium)
}

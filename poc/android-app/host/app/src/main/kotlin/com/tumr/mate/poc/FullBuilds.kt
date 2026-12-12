package com.tumr.mate.poc

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.Log
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.LifecycleResumeEffect
import org.json.JSONObject
import java.io.File

private const val TAG = "MateFull"

/** POC-15: a development build TUMR installed. Mate knows it only because TUMR told it. */
data class FullBuild(val id: String, val name: String, val packageName: String, val activity: String)

object FullBuilds {
  private fun folder(context: Context) = File(context.filesDir, "full").apply { mkdirs() }

  fun save(context: Context, o: JSONObject) = File(folder(context), o.getString("id") + ".json").writeText(o.toString())

  fun load(context: Context) = folder(context).listFiles().orEmpty().sorted().map {
    val o = JSONObject(it.readText())
    FullBuild(o.getString("id"), o.getString("name"), o.getString("package"), o.getString("activity"))
  }

  fun forget(context: Context, build: FullBuild) = File(folder(context), build.id + ".json").delete()
}

@Composable
fun FullList() {
  val context = LocalContext.current
  var builds by remember { mutableStateOf(FullBuilds.load(context)) }
  var message by remember { mutableStateOf("") }
  var removing by remember { mutableStateOf<FullBuild?>(null) }
  LifecycleResumeEffect(Unit) {
    builds = FullBuilds.load(context)
    onPauseOrDispose { }
  }
  // Android itself asks the user; Mate cannot remove anything alone
  val remove = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
    val build = removing ?: return@rememberLauncherForActivityResult
    if (it.resultCode == Activity.RESULT_OK) FullBuilds.forget(context, build)
    message = if (it.resultCode == Activity.RESULT_OK) "${build.name} removed" else "${build.name} kept"
    Log.i(TAG, message)
    builds = FullBuilds.load(context)
  }
  if (message.isNotEmpty()) Text(message)
  builds.forEach { build ->
    Row {
      Button(onClick = {
        try {
          context.startActivity(
            Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER).setComponent(ComponentName(build.packageName, build.activity)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
          )
          Log.i(TAG, "opened ${build.name}")
        } catch (e: ActivityNotFoundException) {
          message = "${build.name} is no longer installed"
          Log.i(TAG, message)
          FullBuilds.forget(context, build)
          builds = FullBuilds.load(context)
        }
      }) { Text("Open ${build.name} (Full)") }
      OutlinedButton(onClick = {
        removing = build
        @Suppress("DEPRECATION")
        remove.launch(Intent(Intent.ACTION_UNINSTALL_PACKAGE, Uri.fromParts("package", build.packageName, null)).putExtra(Intent.EXTRA_RETURN_RESULT, true))
      }) { Text("Remove ${build.name}") }
    }
  }
}

package com.tumr.mate.poc

import android.content.Intent
import android.hardware.camera2.CameraManager
import android.media.AudioManager
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.tumr.mate.poc.ui.theme.MateHostTheme
import kotlinx.coroutines.delay
import kotlin.concurrent.thread

private const val TAG = "MateHost"

/** POC-01: the smallest host. Lists projects, opens one, closes it again. No engine yet. */
class MainActivity : ComponentActivity() {
  // POC-20: the pairing link of the QR code opens Mate again
  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    intent.data?.takeIf { it.scheme == "tumrmate" }?.let { WifiLink.pair(this, it) }
  }

  @Deprecated("Deprecated in Java")
  override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<String>, grantResults: IntArray) {
    super.onRequestPermissionsResult(requestCode, permissions, grantResults)
    if (requestCode == 37) WifiLink.permissionAnswered(grantResults.firstOrNull() == android.content.pm.PackageManager.PERMISSION_GRANTED)
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    enableEdgeToEdge()
    MateLink.start(this)
    intent?.data?.takeIf { it.scheme == "tumrmate" }?.let { WifiLink.pair(this, it) }
    val projects = ProjectRegistry(this).load()
    setContent {
      MateHostTheme {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
          Host(projects)
        }
      }
    }
  }
}

@Composable
private fun Host(projects: List<Project>) {
  var openId by rememberSaveable { mutableStateOf<String?>(null) }
  val open = projects.find { it.id == openId }
  if (open?.framework == "web") {
    BackHandler { openId = null }
    WebProject(open) { openId = null }
    return
  }
  Column(
    Modifier.safeDrawingPadding().verticalScroll(rememberScrollState()).padding(24.dp),
    verticalArrangement = Arrangement.spacedBy(1.dp),
  ) {
    if (open == null) {
      var mode by rememberSaveable { mutableStateOf(RnMode.SWAP) }
      val context = LocalContext.current
      var refused by rememberSaveable { mutableStateOf("") }
      if (refused.isNotEmpty()) Text("$refused: built with another Flutter version")
      ProjectList(projects, mode, { mode = RnMode.entries[(mode.ordinal + 1) % RnMode.entries.size] }) {
        when (it.framework) {
          "rn" -> RnActivity.open(context, it, mode)
          "apk" -> thread { HostedApk.open(context, it) }
          "dart" -> if ((context.applicationContext as MateApplication).flutter.fits(it)) {
            FlutterProjectActivity.open(context, it, mode)
          } else {
            refused = it.name
          }
          "web" -> when (mode) { // Stage 6: in Mate, or in its own process with and without its own data folder
            RnMode.PROCESS, RnMode.BOTH -> WebProcess.open(context, it, ownData = mode == RnMode.PROCESS)
            else -> openId = it.id
          }
          else -> openId = it.id
        }
      }
    } else OpenProject(open) { openId = null }
  }
}

@Composable
private fun ProjectList(projects: List<Project>, mode: RnMode, onMode: () -> Unit, onOpen: (Project) -> Unit) {
  Text("TUMR Mate POC", style = MaterialTheme.typography.headlineMedium)
  Text("Edit cycle 10")
  FullList()
  projects.chunked(2).forEach { pair ->
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
      pair.forEach { p ->
        Button(onClick = { onOpen(p) }, modifier = Modifier.weight(1f)) {
          Text("Open ${p.name} (${p.framework})")
        }
      }
    }
  }
  val context = LocalContext.current
  var recording by remember { mutableIntStateOf(0) }
  val inUse = remember { mutableStateListOf<String>() }
  DisposableEffect(Unit) { // POC-09: does any project still hold a camera?
    val cameras = context.getSystemService(CameraManager::class.java)
    val callback = object : CameraManager.AvailabilityCallback() {
      override fun onCameraUnavailable(cameraId: String) { inUse.add(cameraId) }
      override fun onCameraAvailable(cameraId: String) { inUse.removeAll { it == cameraId } }
    }
    cameras.registerAvailabilityCallback(callback, Handler(Looper.getMainLooper()))
    onDispose { cameras.unregisterAvailabilityCallback(callback) }
  }
  LaunchedEffect(Unit) {
    while (true) { // POC-09: does any project still hold the microphone?
      recording = context.getSystemService(AudioManager::class.java).activeRecordingConfigurations.size
      delay(500)
    }
  }
  Text("Recording now: $recording; cameras in use: ${inUse.size}")
  LaunchedEffect(recording, inUse.size) { Log.i(TAG, "held microphones=$recording cameras=${inUse.size}") }
  Row {
    OutlinedButton(onClick = onMode) { Text("RN mode: $mode") }
    OutlinedButton(onClick = {
      context.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)))
    }) { Text("App settings") }
  }
  OutlinedButton(onClick = ::crashOnPurpose) { Text("Crash on purpose") }
}

@Composable
private fun OpenProject(project: Project, onClose: () -> Unit) {
  var taps by rememberSaveable(project.id) { mutableIntStateOf(0) }
  BackHandler(onBack = onClose)
  DisposableEffect(project.id) {
    Log.i(TAG, "loaded ${project.id}")
    onDispose { Log.i(TAG, "unloaded ${project.id}") }
  }
  Text(project.name, style = MaterialTheme.typography.headlineMedium)
  Text("Taps: $taps")
  Button(onClick = { taps++ }) { Text("Tap") }
  OutlinedButton(onClick = onClose) { Text("Close project") }
}

private fun crashOnPurpose() {
  error("POC-01 crash on purpose")
}

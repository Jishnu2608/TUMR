package com.example.kotlink

import android.Manifest
import android.annotation.SuppressLint
import android.app.Application
import android.content.Intent
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Bundle
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.colorResource
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewmodel.compose.viewModel
import com.example.kotlink.ui.theme.KotlinKTheme
import java.io.File

/** An ordinary app: nothing here knows about TUMR Mate. */
class KApp : Application() {
  override fun onCreate() {
    super.onCreate()
    started = true
  }

  companion object {
    var started = false
  }
}

object Native {
  external fun hello(): String
}

class CounterModel : ViewModel() {
  var count by mutableIntStateOf(0)
}

class MainActivity : ComponentActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    setContent {
      KotlinKTheme { Surface(Modifier.fillMaxSize()) { Screen() } }
    }
  }
}

class SecondActivity : ComponentActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    setContent { Text("Second screen of K", Modifier.padding(40.dp)) }
  }
}

private var held: AudioRecord? = null

/** Never stops recording: Mate has to cope with careless projects. */
@SuppressLint("MissingPermission")
private fun holdMicrophone() {
  held = AudioRecord(MediaRecorder.AudioSource.MIC, 16000, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, 32000).apply { startRecording() }
}

@Composable
private fun Screen(model: CounterModel = viewModel()) {
  val context = LocalContext.current
  var native by remember { mutableStateOf("not used") }
  var file by remember { mutableStateOf("not used") }
  var second by remember { mutableStateOf("not used") }
  var mic by remember { mutableStateOf("not used") }
  val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
    mic = if (granted) { holdMicrophone(); "holding" } else "denied"
  }
  LaunchedEffect(Unit) { Log.i("KotlinK", "shown K at=${System.currentTimeMillis()}") }
  Column(Modifier.verticalScroll(rememberScrollState()).padding(start = 20.dp, top = 90.dp)) {
    Text("Kotlin edit 6", style = MaterialTheme.typography.headlineMedium)
    Text(stringResource(R.string.own_text), color = colorResource(R.color.own_colour))
    Image(painterResource(R.drawable.own_shape), contentDescription = "Own picture")
    Text("Count: ${model.count}")
    FullFeatures()
    Text("Saved before: ${if (File(context.filesDir, "k.txt").exists()) "yes" else "no"}")
    Text("Package: ${context.packageName}")
    Text("App class: ${if (KApp.started) "started" else "not started"}")
    Text("Native: $native")
    Text("File: $file")
    Text("Second: $second")
    Text("Mic: $mic")
    Button(onClick = { model.count++ }) { Text("Add one") }
    Button(onClick = { native = runCatching { System.loadLibrary("kotlink"); Native.hello() }.getOrElse { "$it" } }) { Text("Use C++") }
    Button(onClick = {
      File(context.filesDir, "k.txt").writeText("saved by K")
      file = File(context.filesDir, "k.txt").readText()
    }) { Text("Save a file") }
    Button(onClick = {
      second = runCatching { context.startActivity(Intent(context, SecondActivity::class.java)); "opened" }.getOrElse { it.javaClass.simpleName }
    }) { Text("Second screen") }
    Button(onClick = { mic = "asking"; ask.launch(Manifest.permission.RECORD_AUDIO) }) { Text("Hold microphone") }
    Button(onClick = { error("POC-06 error in K") }) { Text("Throw in K") }
  }
}

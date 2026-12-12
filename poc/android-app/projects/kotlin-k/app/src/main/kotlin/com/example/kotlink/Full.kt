package com.example.kotlink

import android.Manifest
import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.IBinder
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp

// POC-15: features Android ties to the app's own manifest. An ordinary app again: no Mate in here.

private fun notification(context: Context, text: String): Notification {
  val manager = context.getSystemService(NotificationManager::class.java)
  manager.createNotificationChannel(NotificationChannel("k", "K", NotificationManager.IMPORTANCE_DEFAULT))
  return Notification.Builder(context, "k").setSmallIcon(R.drawable.own_shape).setContentTitle("Kotlin K").setContentText(text).build()
}

class ThirdActivity : ComponentActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    setContent { Text("Third screen of K", Modifier.padding(40.dp)) }
  }
}

class KService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    startForeground(1, notification(this, "K works in the background"))
    Log.i("KotlinK", "service runs")
    return START_NOT_STICKY
  }
}

class KReminder : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    Log.i("KotlinK", "reminder fired")
    context.getSystemService(NotificationManager::class.java).notify(2, notification(context, "Reminder from K"))
  }
}

@Composable
fun FullFeatures() {
  val context = LocalContext.current
  var result by remember { mutableStateOf("not used") }
  val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { result = if (it) "notifications allowed" else "notifications denied" }
  fun attempt(name: String, action: () -> Unit) {
    result = runCatching { action(); "$name started" }.getOrElse { "$name: ${it.javaClass.simpleName}" }
    Log.i("KotlinK", "full $result")
  }
  Text("Full: $result")
  Row {
    Button(onClick = { ask.launch(Manifest.permission.POST_NOTIFICATIONS) }) { Text("Ask") }
    Button(onClick = { attempt("third") { context.startActivity(Intent(context, ThirdActivity::class.java)) } }) { Text("Third") }
    Button(onClick = {
      attempt("service") { checkNotNull(context.startForegroundService(Intent(context, KService::class.java))) { "no such service" } }
    }) { Text("Service") }
    Button(onClick = {
      attempt("reminder") {
        val pending = PendingIntent.getBroadcast(context, 0, Intent(context, KReminder::class.java), PendingIntent.FLAG_IMMUTABLE)
        context.getSystemService(AlarmManager::class.java).setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, System.currentTimeMillis() + 15_000, pending)
      }
    }) { Text("Remind") }
  }
}

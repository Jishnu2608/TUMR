package com.tumr.mate.poc

import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.Process
import android.util.Log
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.mutableIntStateOf

/**
 * Stage 6: a web project in its own process. Android lets only one process use a WebView data
 * folder, so each project gets its own; `ownData = false` shows what happens without that.
 */
class WebProcess : ComponentActivity() {
  private val reload = mutableIntStateOf(0)

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val project = ProjectRegistry(this).load().first { it.id == intent.getStringExtra("id") }
    Log.i("MateWeb", "open ${project.id} at=${intent.getLongExtra("tapped", 0)} start=${System.currentTimeMillis()}")
    if (intent.getBooleanExtra("ownData", true) && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P && savedInstanceState == null) {
      WebView.setDataDirectorySuffix(project.id)
    }
    MateLink.obey(this) { reload.intValue++ }
    setContent { WebProject(project, reload.intValue) { finish() } }
  }

  override fun onDestroy() {
    super.onDestroy()
    if (isFinishing) Process.killProcess(Process.myPid())
  }

  companion object {
    fun open(context: Context, project: Project, ownData: Boolean) = context.startActivity(
      Intent(context, WebProcess::class.java).putExtra("id", project.id).putExtra("ownData", ownData).putExtra("tapped", System.currentTimeMillis()),
    )
  }
}

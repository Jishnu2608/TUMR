package com.tumr.mate.engine

import android.os.Bundle
import android.os.SystemClock
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.widget.FrameLayout
import android.widget.Toast
import androidx.activity.addCallback
import androidx.appcompat.app.AppCompatActivity
import com.facebook.react.ReactHost
import com.facebook.react.interfaces.fabric.ReactSurface
import com.facebook.react.modules.core.DefaultHardwareBackBtnHandler
import com.facebook.react.modules.core.PermissionAwareActivity
import com.facebook.react.modules.core.PermissionListener
import com.tumr.mate.MateApplication
import com.tumr.mate.R
import com.tumr.mate.data.Projects
import com.tumr.mate.data.mateDir
import com.tumr.mate.link.LiveLine
import com.tumr.mate.link.OpenProject
import com.tumr.mate.link.Report
import java.net.HttpURLConnection
import java.net.URL
import kotlin.concurrent.thread

/** One React Native or Expo project. Expo's modules accept only an [AppCompatActivity]. */
open class ReactActivity : AppCompatActivity(), DefaultHardwareBackBtnHandler, PermissionAwareActivity {
  private var host: ReactHost? = null
  private var surface: ReactSurface? = null
  private var permissionListener: PermissionListener? = null
  private var live: LiveLine? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(null) // React Native keeps its own state
    val project = Projects(this).find(OpenProject.idIn(intent)) ?: return finish()
    OpenProject.ownWebData(project.id)
    OpenProject.obey(this, project.id) { host?.reload("TUMR") }
    val engine = (application as MateApplication).reactEngine
    val host = engine.hostFor(project) { e ->
      Report.failure(mateDir, e.stackTraceToString())
      runOnUiThread { finish() }
    }.also { host = it }
    surface = host.createSurface(this, project.component, null).also {
      setContentView(it.view, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
      if (project.demo) {
        it.start()
      } else {
        whenServed(project.url) {
          it.start()
          live?.start()
        }
      }
      val loading = Loading(this, project.name)
      Report.drawnWith(it.view!!) { ((it.view as? ViewGroup)?.childCount != 0).also { there -> if (there) loading.done() } }
    }
    if (!project.demo) live = LiveLine(project.url) {
      runOnUiThread {
        if (isDestroyed) return@runOnUiThread
        Toast.makeText(this, getString(R.string.opened_again, project.name), Toast.LENGTH_LONG).show()
        host.reload("live changes had stopped")
      }
    }
    onBackPressedDispatcher.addCallback(this) { if (!host.onBackPressed()) finish() }
  }

  /**
   * MATE-056: TUMR opens the project while its dev server still starts; asked too early, React
   * Native would show an error page. After [SERVED_MS] it is asked in any case and says what is wrong.
   */
  private fun whenServed(url: String, then: () -> Unit) = thread(name = "mate-served", isDaemon = true) {
    val end = SystemClock.elapsedRealtime() + SERVED_MS
    while (!isDestroyed && SystemClock.elapsedRealtime() < end && !served(url)) Thread.sleep(150)
    runOnUiThread { if (!isDestroyed) then() }
  }

  private fun served(url: String) = runCatching {
    val c = URL("http://$url/status").openConnection() as HttpURLConnection
    c.connectTimeout = 1000
    c.readTimeout = 2000
    try {
      "packager-status:running" in c.inputStream.bufferedReader().readText()
    } finally {
      c.disconnect()
    }
  }.getOrDefault(false)

  private companion object {
    const val SERVED_MS = 60_000L
  }

  override fun onResume() {
    super.onResume()
    host?.onHostResume(this, this)
    live?.front()
  }

  override fun onPause() {
    super.onPause()
    host?.onHostPause(this)
    live?.behind()
  }

  override fun onDestroy() {
    live?.close()
    super.onDestroy()
    OpenProject.ended(this)
  }

  override fun invokeDefaultOnBackPressed() = finish()

  /** React Native asks through this; without it a project cannot show a permission prompt. */
  override fun requestPermissions(permissions: Array<String>, requestCode: Int, listener: PermissionListener?) {
    permissionListener = listener
    requestPermissions(permissions, requestCode)
  }

  override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<String>, grantResults: IntArray) {
    super.onRequestPermissionsResult(requestCode, permissions, grantResults)
    if (permissionListener?.onRequestPermissionsResult(requestCode, permissions, grantResults) == true) permissionListener = null
  }
}

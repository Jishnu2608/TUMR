package com.tumr.mate.poc

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.util.Log
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import com.facebook.react.ReactHost
import com.facebook.react.interfaces.fabric.ReactSurface
import com.facebook.react.modules.core.DefaultHardwareBackBtnHandler
import com.facebook.react.modules.core.PermissionAwareActivity
import com.facebook.react.modules.core.PermissionListener

/**
 * Shows one React Native or Expo project. Closing it applies the mode's clean-up.
 * Expo Modules accept only an [AppCompatActivity].
 */
open class RnActivity : AppCompatActivity(), DefaultHardwareBackBtnHandler, PermissionAwareActivity {
  private lateinit var project: Project
  private lateinit var mode: RnMode
  private lateinit var status: TextView
  private var host: ReactHost? = null
  private var surface: ReactSurface? = null
  private var failed = false
  private val engine get() = (application as MateApplication).rn

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(null)
    val started = System.currentTimeMillis()
    MateLink.obey(this)
    mode = RnMode.valueOf(intent.getStringExtra("mode")!!)
    project = ProjectRegistry(this).load().first { it.id == intent.getStringExtra("id") }
    if (mode == RnMode.LIVE || mode == RnMode.PROCESS) MateLink.ownWebData(project.id)
    val root = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      fitsSystemWindows = true
    }
    root.addView(Button(this).apply { text = "Close project"; isAllCaps = false; setOnClickListener { finish() } })
    status = TextView(this).apply { text = "RN: ${project.name} $mode pid ${android.os.Process.myPid()}" }
    root.addView(status, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
    setContentView(root)

    engine.onFailure = { message ->
      runOnUiThread {
        failed = true
        status.text = "RN: stopped: ${message.lineSequence().first().take(80)}"
        surface?.view?.let(root::removeView)
      }
    }
    Log.i(RnEngine.TAG, "open ${project.entry.uppercase()} $mode at=${intent.getLongExtra("tapped", started)} start=$started")
    host = engine.hostFor(project, mode)
    surface = host!!.createSurface(this, project.component, null).also {
      root.addView(it.view, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
      it.start()
    }
  }

  override fun onResume() {
    super.onResume()
    if (!failed) host?.onHostResume(this, this)
  }

  override fun onPause() {
    super.onPause()
    if (!failed) host?.onHostPause(this)
  }

  override fun onDestroy() {
    if (!failed) surface?.stop()
    surface?.clear()
    surface?.detach()
    if (!failed) host?.onHostDestroy(this)
    engine.onFailure = null
    engine.release(project, mode, failed)
    Log.i(RnEngine.TAG, "closed ${project.id} $mode")
    super.onDestroy()
    if (mode == RnMode.PROCESS || mode == RnMode.LIVE) android.os.Process.killProcess(android.os.Process.myPid())
  }

  @Deprecated("Deprecated in Java")
  override fun onBackPressed() {
    if (failed || host?.onBackPressed() != true) finish()
  }

  override fun invokeDefaultOnBackPressed() = finish()

  private var permissionListener: PermissionListener? = null

  /** React Native asks through this; without it a project cannot show a permission prompt at all. */
  override fun requestPermissions(permissions: Array<String>, requestCode: Int, listener: PermissionListener?) {
    permissionListener = listener
    requestPermissions(permissions, requestCode)
  }

  override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<String>, grantResults: IntArray) {
    super.onRequestPermissionsResult(requestCode, permissions, grantResults)
    if (permissionListener?.onRequestPermissionsResult(requestCode, permissions, grantResults) == true) permissionListener = null
  }

  companion object {
    fun open(context: Context, project: Project, mode: RnMode) {
      val target = when {
        mode == RnMode.LIVE -> RnProcess1::class.java
        mode != RnMode.PROCESS -> RnActivity::class.java
        project.entry == "a" -> RnProcess1::class.java
        else -> RnProcess2::class.java
      }
      context.startActivity(Intent(context, target).putExtra("id", project.id).putExtra("mode", mode.name).putExtra("tapped", System.currentTimeMillis()))
    }
  }
}

class RnProcess1 : RnActivity()

class RnProcess2 : RnActivity()

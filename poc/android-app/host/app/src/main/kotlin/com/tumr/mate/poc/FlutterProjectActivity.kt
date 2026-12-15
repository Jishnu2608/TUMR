package com.tumr.mate.poc

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.util.Log
import android.view.Gravity
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.FrameLayout
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine

/**
 * Shows one Flutter project in an engine of its own. Closing it destroys the engine, keeps it
 * ([RnMode.BOTH]) or ends the whole process ([RnMode.PROCESS]).
 */
open class FlutterProjectActivity : FlutterActivity() {
  private val project by lazy { ProjectRegistry(this).load().first { it.id == intent.getStringExtra("id") } }

  private val mode by lazy { RnMode.valueOf(intent.getStringExtra("mode")!!) }

  override fun provideFlutterEngine(context: Context): FlutterEngine {
    Log.i(FlutterEngines.TAG, "open ${project.component} at=${intent.getLongExtra("tapped", 0)} start=${System.currentTimeMillis()}")
    val engines = (application as MateApplication).flutter
    return if (mode == RnMode.BOTH) engines.keep(project) else engines.start(project)
  }

  override fun onFlutterUiDisplayed() {
    super.onFlutterUiDisplayed()
    Log.i(FlutterEngines.TAG, "drawn ${project.component} at=${System.currentTimeMillis()}")
  }

  // no plugins in this POC; the default looks for a class that only a Flutter app has
  // POC-17: a custom Mate also has the plugins of the projects it was built for
  override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
    CustomParts.flutterPlugins().forEach { flutterEngine.plugins.add(it) }
  }

  override fun shouldDestroyEngineWithHost() = mode != RnMode.BOTH

  override fun onCreate(savedInstanceState: Bundle?) {
    if (mode == RnMode.PROCESS) MateLink.ownWebData(project.id)
    super.onCreate(savedInstanceState)
    MateLink.obey(this)
    val close = Button(this).apply { text = "Close project"; isAllCaps = false; setOnClickListener { finish() } }
    addContentView(close, FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.TOP or Gravity.END).apply { topMargin = 90 })
  }

  override fun onDestroy() {
    super.onDestroy()
    Log.i(FlutterEngines.TAG, "closed ${project.component}")
    if (mode == RnMode.PROCESS) android.os.Process.killProcess(android.os.Process.myPid())
  }

  companion object {
    fun open(context: Context, project: Project, mode: RnMode) {
      val target = if (mode == RnMode.PROCESS) FlutterProcess::class.java else FlutterProjectActivity::class.java
      context.startActivity(Intent(context, target).putExtra("id", project.id).putExtra("mode", mode.name).putExtra("tapped", System.currentTimeMillis()))
    }
  }
}

class FlutterProcess : FlutterProjectActivity()

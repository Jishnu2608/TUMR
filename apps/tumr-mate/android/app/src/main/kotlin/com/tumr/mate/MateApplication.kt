package com.tumr.mate

import android.app.Application
import android.content.res.Configuration
import com.tumr.mate.data.mateDir
import com.tumr.mate.engine.FlutterEngines
import com.tumr.mate.engine.ReactEngine
import com.tumr.mate.link.CrashNote
import expo.modules.ApplicationLifecycleDispatcher

/** One per process. The engines are created on first use, so Mate's own process never loads them. */
class MateApplication : Application() {
  private val react = lazy { ReactEngine(this).also { ApplicationLifecycleDispatcher.onApplicationCreate(this) } }

  val reactEngine by react
  val flutterEngines by lazy { FlutterEngines(this) }

  override fun onCreate() {
    super.onCreate()
    if (":" in getProcessName()) CrashNote.install(mateDir) // a project's process
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    if (react.isInitialized()) ApplicationLifecycleDispatcher.onConfigurationChanged(this, newConfig)
  }
}

package com.tumr.mate.poc

import android.app.Application
import android.content.res.Configuration
import expo.modules.ApplicationLifecycleDispatcher

class MateApplication : Application() {
  /** Created on first use, so processes without a React Native project never load it. */
  val rn by lazy {
    RnEngine(this).also { ApplicationLifecycleDispatcher.onApplicationCreate(this) }
  }

  val flutter by lazy { FlutterEngines(this) }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    ApplicationLifecycleDispatcher.onConfigurationChanged(this, newConfig)
  }
}

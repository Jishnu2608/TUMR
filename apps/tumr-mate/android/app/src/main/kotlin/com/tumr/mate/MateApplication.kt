package com.tumr.mate

import android.app.Application
import android.content.res.Configuration
import com.tumr.mate.data.mateDir
import com.tumr.mate.engine.FlutterEngines
import com.tumr.mate.engine.ProjectInstrumentation
import com.tumr.mate.engine.ReactEngine
import com.tumr.mate.link.CrashNote
import com.tumr.mate.link.Running
import com.tumr.mate.link.Wifi
import expo.modules.ApplicationLifecycleDispatcher
import expo.modules.kotlin.ModulesProvider

/** One per process. The engines are created on first use, so Mate's own process never loads them. */
class MateApplication : Application() {
  private val react = lazy { ReactEngine(this).also { ApplicationLifecycleDispatcher.onApplicationCreate(this) } }

  val reactEngine by react
  val flutterEngines by lazy { FlutterEngines(this) }

  /** MATE-027: what every project's process needs, before anybody knows which project it will be. */
  fun warm() {
    ReactEngine.load(this)
    // the classes a React Native, Expo or web project uses until its first picture: reading and
    // linking these 9 000 is most of the work. Only loaded, so nothing of them runs yet, but for
    // Kotlin's own, which know nothing of Android. A name
    // that a newer library no longer has is passed over (`scripts/mate-warm-classes.py` lists them)
    assets.open("warm-classes.txt").bufferedReader().useLines { names ->
      names.forEach { runCatching { Class.forName(it, it.startsWith("kotlin."), classLoader) } }
    }
    System.loadLibrary("flutter")
    // Expo describes each of its modules at every start; doing it once here makes that quick. A
    // description names functions and runs none
    val modules = Class.forName("expo.modules.ExpoModulesPackageList").getConstructor().newInstance() as ModulesProvider
    modules.getModulesMap().keys.forEach {
      runCatching { it.getDeclaredConstructor().newInstance().definition() }
    }
  }

  override fun onCreate() {
    super.onCreate()
    if (":" in getProcessName()) { // a project's process
      CrashNote.install(mateDir)
      ProjectInstrumentation.install(null)
    } else {
      // MATE-130: made here, before any thread. When the PC's connection made them while the list
      // was being drawn, Compose stopped Mate ("a state that was created after the snapshot")
      checkNotNull(Running.events)
      checkNotNull(Wifi.state)
    }
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    if (react.isInitialized()) ApplicationLifecycleDispatcher.onConfigurationChanged(this, newConfig)
  }
}

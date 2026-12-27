package com.tumr.mate.engine

import android.app.Application
import android.util.Log
import com.facebook.react.ReactHost
import com.facebook.react.ReactPackage
import com.facebook.react.ReactPackageTurboModuleManagerDelegate
import com.facebook.react.bridge.JSBundleLoader
import com.facebook.react.common.annotations.UnstableReactNativeAPI
import com.facebook.react.defaults.DefaultComponentsRegistry
import com.facebook.react.defaults.DefaultNewArchitectureEntryPoint
import com.facebook.react.defaults.DefaultTurboModuleManagerDelegate
import com.facebook.react.fabric.ComponentFactory
import com.facebook.react.runtime.BindingsInstaller
import com.facebook.react.runtime.JSRuntimeFactory
import com.facebook.react.runtime.ReactHostDelegate
import com.facebook.react.runtime.ReactHostImpl
import com.facebook.react.runtime.hermes.HermesInstance
import com.facebook.react.shell.MainReactPackage
import com.facebook.react.soloader.OpenSourceMergedSoMapping
import com.facebook.soloader.SoLoader
import com.tumr.mate.data.Project
import com.tumr.mate.data.Projects
import expo.modules.ExpoModulesPackage
import java.io.File

/**
 * React Native and Expo in this process, with code and Fast Refresh from the project's dev server.
 * `DefaultReactHost` is not used: it is made for the one app it is built into.
 */
@OptIn(UnstableReactNativeAPI::class)
class ReactEngine(private val app: Application) {
  init {
    load(app)
  }

  fun hostFor(project: Project, onFailure: (Exception) -> Unit): ReactHost {
    // the place where React Native itself looks for the dev server's address
    @Suppress("DEPRECATION")
    android.preference.PreferenceManager.getDefaultSharedPreferences(app).edit().putString("debug_http_host", project.url).commit()
    val components = ComponentFactory()
    DefaultComponentsRegistry.register(components)
    // a demo has its code beside it, all others get it from the dev server
    val bundle = if (project.demo) File(Projects(app).folder(project.id), "${Project.DEMO}/${project.entry}") else File(app.cacheDir, "no-bundle")
    val delegate = MateDelegate(project.entry, bundle.path) { e ->
      Log.e(TAG, "${project.id}: React Native instance failed", e)
      onFailure(e)
    }
    // React Native keeps only the application, and Expo's own part reads the project's app config
    // from its assets. The process is the project's alone
    val folder = Projects(app).folder(project.id)
    if (File(folder, "assets").isDirectory) app.resources.addLoaders(assetsIn(folder))
    return ReactHostImpl(app, delegate, components, !project.demo, !project.demo)
  }

  companion object {
    private const val TAG = "MateReact"
    private var loaded = false

    /** Its native code, once per process; before any project is known (MATE-027). */
    @Synchronized
    fun load(app: Application) {
      if (loaded) return
      loaded = true
      SoLoader.init(app, OpenSourceMergedSoMapping)
      DefaultNewArchitectureEntryPoint.load()
      SoLoader.loadLibrary("hermesvm")
    }
  }
}

@OptIn(UnstableReactNativeAPI::class)
private class MateDelegate(
  override val jsMainModulePath: String,
  noBundle: String,
  private val onError: (Exception) -> Unit,
) : ReactHostDelegate {
  override val jsBundleLoader: JSBundleLoader = JSBundleLoader.createFileLoader(noBundle)
  override val reactPackages: List<ReactPackage> = listOf(MainReactPackage(), ExpoModulesPackage()) + LinkedParts.reactPackages
  override val jsRuntimeFactory: JSRuntimeFactory = HermesInstance()
  override val bindingsInstaller: BindingsInstaller? = null
  override val turboModuleManagerDelegateBuilder: ReactPackageTurboModuleManagerDelegate.Builder = DefaultTurboModuleManagerDelegate.Builder()

  override fun handleInstanceException(error: Exception) = onError(error)
}

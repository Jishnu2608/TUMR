package com.tumr.mate.poc

import android.app.Application
import android.preference.PreferenceManager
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
import expo.modules.ExpoModulesPackage
import java.io.File

/** POC-03: the ways to switch between React Native projects. */
enum class RnMode {
  /** One `ReactHost`; its bundle is changed, then it reloads. */
  SWAP,

  /** A new `ReactHost` per project; the old one is destroyed first. */
  FRESH,

  /** A `ReactHost` per project, all kept alive in one process. */
  BOTH,

  /** Each project in its own Android process, which ends when the project closes. */
  PROCESS,

  /** FRESH with React Native's developer support: code from the PC's dev server, Fast Refresh. */
  DEV,

  /** POC-13: DEV in a process of its own, with the dev server TUMR named. */
  LIVE,
}

/** `ReactHost`s of this process. `DefaultReactHost` is not used: it keeps a single static host. */
@OptIn(UnstableReactNativeAPI::class)
class RnEngine(private val app: Application) {
  private val hosts = mutableMapOf<String, Pair<ReactHost, SwitchableDelegate>>()
  var onFailure: ((String) -> Unit)? = null

  init {
    SoLoader.init(app, OpenSourceMergedSoMapping)
    DefaultNewArchitectureEntryPoint.load()
  }

  fun hostFor(project: Project, mode: RnMode): ReactHost {
    val key = if (mode == RnMode.SWAP) "shared" else project.id
    if (mode == RnMode.LIVE) {
      // the place where React Native itself looks for the dev server's address
      PreferenceManager.getDefaultSharedPreferences(app).edit().putString("debug_http_host", project.url).commit()
    }
    val loader = JSBundleLoader.createFileLoader(if (mode == RnMode.LIVE) "no-bundle" else bundleFile(project).path)
    hosts[key]?.let { (host, delegate) ->
      if (mode == RnMode.SWAP && delegate.jsBundleLoader !== loader) {
        delegate.jsBundleLoader = loader
        host.reload("open ${project.id}")
      }
      return host
    }
    val delegate = SwitchableDelegate(project.devEntry, loader) { e ->
      Log.e(TAG, "${project.id}: React Native instance failed", e)
      onFailure?.invoke(e.message ?: e.toString())
    }
    val components = ComponentFactory()
    DefaultComponentsRegistry.register(components)
    val host = ReactHostImpl(app, delegate, components, true, mode == RnMode.DEV || mode == RnMode.LIVE)
    hosts[key] = host to delegate
    return host
  }

  /** Called when a project closes or fails. */
  fun release(project: Project, mode: RnMode, failed: Boolean) {
    val key = if (mode == RnMode.SWAP) "shared" else project.id
    val keep = mode == RnMode.BOTH || mode == RnMode.SWAP
    if (keep && !failed) return
    hosts.remove(key)?.first?.invalidate()
  }

  /** Copies the bundle to app storage, read-only, as if TUMR had sent it. */
  private fun bundleFile(project: Project): File {
    val file = File(app.mateDir, "rn/${project.entry}-${android.os.Process.myPid()}.bundle")
    file.parentFile?.mkdirs()
    file.delete()
    app.assets.open("rn/${project.entry}.bundle").use { input -> file.outputStream().use { input.copyTo(it) } }
    file.setReadOnly()
    return file
  }

  companion object {
    const val TAG = "MateRn"
  }
}

@OptIn(UnstableReactNativeAPI::class)
private class SwitchableDelegate(
  override val jsMainModulePath: String,
  override var jsBundleLoader: JSBundleLoader,
  private val onError: (Exception) -> Unit,
) : ReactHostDelegate {
  override val reactPackages: List<ReactPackage> = listOf(MainReactPackage(), ExpoModulesPackage()) + CustomParts.reactPackages
  override val jsRuntimeFactory: JSRuntimeFactory = HermesInstance()
  override val bindingsInstaller: BindingsInstaller? = null
  override val turboModuleManagerDelegateBuilder: ReactPackageTurboModuleManagerDelegate.Builder =
    DefaultTurboModuleManagerDelegate.Builder()

  override fun handleInstanceException(error: Exception) = onError(error)
}

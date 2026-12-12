package com.tumr.mate.poc

import android.app.Application
import android.content.Context
import android.content.ContextWrapper
import android.content.res.AssetManager
import android.content.res.Configuration
import android.content.res.Resources
import android.content.res.loader.ResourcesLoader
import android.content.res.loader.ResourcesProvider
import android.os.Build
import android.system.Os
import android.util.Log
import androidx.annotation.RequiresApi
import io.flutter.FlutterInjector
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.embedding.engine.FlutterJNI
import io.flutter.embedding.engine.dart.DartExecutor.DartEntrypoint
import java.io.File

/**
 * POC-05: starts Flutter projects whose Dart code is not in Mate's APK. Not a documented use:
 *
 * A debug engine reads its Dart code from one fixed file, `app_flutter/flutter_assets/kernel_blob.bin`,
 * each time an engine starts. That file is pointed at the project first. (It must already exist when
 * Flutter initialises, so the APK carries a placeholder.) The project's images and fonts come
 * through an [AssetManager] that also looks into the project's folder (Android 11 or newer).
 */
class FlutterEngines(private val app: Application) {

  /**
   * Whether the project was built with Mate's Flutter version: its Dart SDK hash is at bytes 8 to 17.
   * Starting an engine with another one freezes the whole app (measured), so check first.
   */
  fun fits(project: Project): Boolean {
    val kernel = File(received(project), "assets/flutter_assets/kernel_blob.bin")
    val hash = (if (kernel.exists()) kernel.inputStream() else app.assets.open("flutter/${project.entry}/kernel_blob.bin")).use { input ->
      input.skip(8)
      ByteArray(10).also { input.read(it) }.decodeToString()
    }
    return hash == app.assets.open("flutter_assets/sdk_hash").use { it.readBytes().decodeToString() }
  }

  private fun received(project: Project) = File(app.filesDir, "received/${project.id}")

  private val kept = mutableMapOf<String, FlutterEngine>()

  /** Each new engine costs about 4 MB of native memory that is not given back (measured), so it can be kept. */
  fun keep(project: Project): FlutterEngine = kept.getOrPut(project.id) { start(project) }

  fun start(project: Project): FlutterEngine {
    val folder = unpack(project)
    val loader = FlutterInjector.instance().flutterLoader()
    loader.startInitialization(app)
    loader.ensureInitializationComplete(app, null)

    val kernel = File(app.getDir("flutter", Context.MODE_PRIVATE), "flutter_assets/kernel_blob.bin")
    kernel.delete()
    Os.symlink(File(folder, "assets/flutter_assets/kernel_blob.bin").path, kernel.path)

    val context = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) ProjectContext(app, folder) else app
    val engine = FlutterEngine(context, loader, FlutterJNI(), null, false)
    engine.dartExecutor.executeDartEntrypoint(DartEntrypoint(loader.findAppBundlePath(), "main"))
    return engine
  }

  /** Copies the project's bundle to app storage once per install of Mate, as if TUMR had sent it. */
  private fun unpack(project: Project): File {
    if (File(received(project), "assets").exists()) return received(project)
    val folder = File(app.filesDir, "flutter/${project.entry}")
    val stamp = File(folder, "installed")
    val installed = app.packageManager.getPackageInfo(app.packageName, 0).lastUpdateTime.toString()
    if (stamp.exists() && stamp.readText() == installed) return folder
    val started = System.currentTimeMillis()
    folder.deleteRecursively()
    copy(app.assets, "flutter/${project.entry}", File(folder, "assets/flutter_assets"))
    stamp.writeText(installed)
    Log.i(TAG, "unpacked ${project.entry} in ${System.currentTimeMillis() - started} ms")
    return folder
  }

  private fun copy(assets: AssetManager, from: String, to: File) {
    val children = assets.list(from).orEmpty()
    if (children.isEmpty()) {
      to.parentFile!!.mkdirs()
      assets.open(from).use { input -> to.outputStream().use { input.copyTo(it) } }
    } else {
      children.forEach { copy(assets, "$from/$it", File(to, it)) }
    }
  }

  companion object {
    const val TAG = "MateFlutter"
  }
}

/** Mate's context with one project's `flutter_assets` in front of the APK's assets. */
@RequiresApi(Build.VERSION_CODES.R)
private class ProjectContext(app: Application, folder: File) : ContextWrapper(app) {
  private val projectResources: Resources = app.createConfigurationContext(Configuration()).resources.apply {
    addLoaders(ResourcesLoader().apply { addProvider(ResourcesProvider.loadFromDirectory(folder.path, null)) })
  }

  override fun getResources() = projectResources

  override fun getAssets(): AssetManager = projectResources.assets

  /** `FlutterEngine` takes its assets from here. */
  override fun createPackageContext(packageName: String, flags: Int): Context = this
}

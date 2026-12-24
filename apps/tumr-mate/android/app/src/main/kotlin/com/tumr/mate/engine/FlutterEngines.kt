package com.tumr.mate.engine

import android.app.Application
import android.content.Context
import android.content.ContextWrapper
import android.content.res.AssetManager
import android.content.res.Configuration
import android.content.res.Resources
import android.content.res.loader.ResourcesLoader
import android.content.res.loader.ResourcesProvider
import android.system.Os
import com.tumr.mate.data.Project
import com.tumr.mate.data.Projects
import io.flutter.FlutterInjector
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.embedding.engine.FlutterJNI
import io.flutter.embedding.engine.dart.DartExecutor.DartEntrypoint
import java.io.File

/**
 * Starts Flutter projects whose Dart code is not in Mate's APK. Not a documented use (OD-7):
 *
 * A debug engine reads its Dart code from one fixed file, `app_flutter/flutter_assets/kernel_blob.bin`,
 * each time an engine starts. That file is pointed at the project first. (It must already exist when
 * Flutter initialises, so the APK carries a placeholder.) The project's images and fonts come
 * through an [AssetManager] that also looks into the project's folder.
 */
class FlutterEngines(private val app: Application) {
  private fun kernel(project: Project) = File(Projects(app).folder(project.id), "assets/flutter_assets/kernel_blob.bin")

  /**
   * Whether the project was built with Mate's Flutter version: its Dart SDK hash is at bytes 8 to 17.
   * Starting an engine with another one freezes the whole app (measured in POC-05), so check first.
   */
  fun fits(project: Project): Boolean {
    val file = kernel(project)
    if (!file.isFile) return false
    val header = file.inputStream().use { it.readNBytesCompat(HASH_AT + HASH_LENGTH) }
    if (header.size < HASH_AT + HASH_LENGTH) return false
    val mine = app.assets.open("flutter_assets/sdk_hash").use { it.readBytes().decodeToString() }
    return header.copyOfRange(HASH_AT, HASH_AT + HASH_LENGTH).decodeToString() == mine
  }

  fun start(project: Project): FlutterEngine {
    val loader = FlutterInjector.instance().flutterLoader()
    loader.startInitialization(app)
    loader.ensureInitializationComplete(app, null)

    val fixed = File(app.getDir("flutter", Context.MODE_PRIVATE), "flutter_assets/kernel_blob.bin")
    val next = File(fixed.path + ".new")
    next.delete()
    Os.symlink(kernel(project).path, next.path)
    Os.rename(next.path, fixed.path) // Flutter does not start when the file is missing

    val context = ProjectContext(app, Projects(app).folder(project.id))
    val engine = FlutterEngine(context, loader, FlutterJNI(), null, false)
    engine.dartExecutor.executeDartEntrypoint(DartEntrypoint(loader.findAppBundlePath(), "main"))
    return engine
  }

  private companion object {
    const val HASH_AT = 8
    const val HASH_LENGTH = 10
  }
}

/** `readNBytes` needs Android 13. */
private fun java.io.InputStream.readNBytesCompat(n: Int): ByteArray {
  val bytes = ByteArray(n)
  var got = 0
  while (got < n) {
    val r = read(bytes, got, n - got)
    if (r < 0) break
    got += r
  }
  return bytes.copyOf(got)
}

/** Mate's context with one project's `flutter_assets` in front of the APK's assets. */
private class ProjectContext(app: Application, folder: File) : ContextWrapper(app) {
  private val projectResources: Resources = app.createConfigurationContext(Configuration()).resources.apply {
    addLoaders(ResourcesLoader().apply { addProvider(ResourcesProvider.loadFromDirectory(folder.path, null)) })
  }

  override fun getResources() = projectResources

  override fun getAssets(): AssetManager = projectResources.assets

  /** `FlutterEngine` takes its assets from here. */
  override fun createPackageContext(packageName: String, flags: Int): Context = this
}

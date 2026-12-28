package com.tumr.mate.engine

import android.app.Application
import android.content.Context
import android.content.res.loader.ResourcesLoader
import android.system.Os
import com.tumr.mate.data.Project
import com.tumr.mate.data.Projects
import io.flutter.FlutterInjector
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.embedding.engine.FlutterJNI
import io.flutter.embedding.engine.dart.DartExecutor.DartEntrypoint
import org.json.JSONObject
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
  fun fits(project: Project) = fits(kernel(project))

  /** The same for a project that has just arrived and has no place yet; [file] is its `kernel_blob.bin`. */
  fun fits(file: File): Boolean {
    if (!file.isFile) return false
    val header = file.inputStream().use { it.readNBytesCompat(HASH_AT + HASH_LENGTH) }
    if (header.size < HASH_AT + HASH_LENGTH) return false
    val mine = app.assets.open("flutter_assets/sdk_hash").use { it.readBytes().decodeToString() }
    return header.copyOfRange(HASH_AT, HASH_AT + HASH_LENGTH).decodeToString() == mine
  }

  /** Mate's own version, for the person who has to change something. */
  fun refusal(): String {
    val mine = JSONObject(app.assets.open("native-modules.json").use { it.readBytes().decodeToString() }).optString("flutter")
    return "built with another Flutter version than this Mate has ($mine)"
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

    val folder = Projects(app).folder(project.id)
    // MATE-151: a plugin may ask the application itself for the project's files (`video_player`
    // does), so they are there too; Mate's own stay where the project has none of the same name
    shown?.let { app.resources.removeLoaders(it) }
    shown = assetsIn(folder).also { app.resources.addLoaders(it) }
    val context = ProjectContext(app, folder)
    val engine = FlutterEngine(context, loader, FlutterJNI(), null, false)
    (flutterPlugins() + LinkedParts.flutterPlugins()).forEach { engine.plugins.add(it) }
    engine.dartExecutor.executeDartEntrypoint(DartEntrypoint(loader.findAppBundlePath(), "main"))
    return engine
  }

  private companion object {
    const val HASH_AT = 8
    const val HASH_LENGTH = 10

    /** The files of the project that this process shows. */
    var shown: ResourcesLoader? = null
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

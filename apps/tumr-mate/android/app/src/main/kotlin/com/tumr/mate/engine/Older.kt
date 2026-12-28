package com.tumr.mate.engine

import android.app.Activity
import android.app.Application
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.res.Resources
import android.content.res.loader.ResourcesLoader
import android.content.res.loader.ResourcesProvider
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.ParcelFileDescriptor
import android.os.Process
import android.os.SystemClock
import android.util.Log
import com.tumr.mate.R
import com.tumr.mate.data.mateDir
import dalvik.system.DexClassLoader
import java.io.File
import java.io.IOException

/**
 * MATE-139: React Native and Expo of the older Expo SDK, inside the same Mate. One app can hold a
 * library or a class only once per name, so they come as a pack in the APK's assets: this same app,
 * built with the older engines (`sdk57/android`, `:app:pack`). The process `:older` is made of the
 * pack alone, its classes, libraries and resources (numbered from 0x7d; Mate's are 0x7e). Nothing of
 * it is in any other process, and the newest engine is never in this one.
 */
object Older {
  private const val TAG = "MateOlder"
  private const val PACK = "older"
  private const val STAMP = "stamp"

  /** Whether this process is the older engine's. */
  fun here() = Application.getProcessName().endsWith(":older")

  private fun folder(mate: File) = File(mate, PACK)
  internal fun libraries(mate: File) = File(folder(mate), "lib")

  /** The Expo SDK of the pack; null in a Mate without one (a custom Mate). */
  fun sdk(context: Context): String? =
    runCatching { context.assets.open("$PACK/sdk").use { it.readBytes().decodeToString().trim() } }.getOrNull()

  /** For the whole process, before anything of the app exists. */
  fun loader(info: ApplicationInfo): ClassLoader {
    val mate = File(info.dataDir, "mate")
    val code = folder(mate).listFiles().orEmpty().filter { it.name.endsWith(".dex") }.sortedWith(compareBy({ it.name.length }, { it.name }))
    return DexClassLoader(code.joinToString(File.pathSeparator), null, libraries(mate).path, Activity::class.java.classLoader)
  }

  internal fun addResources(context: Context, to: Resources) {
    val file = File(folder(context.mateDir), "res.apk")
    val provider = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY).use { ResourcesProvider.loadFromApk(it) }
    to.addLoaders(ResourcesLoader().apply { addProvider(provider) })
  }

  /**
   * Puts the pack where Android can load it from, once per version of Mate; about a second. Only
   * people with such a project need the space. Throws [java.io.IOException], such as for a full
   * storage. Not on the main thread, and only while `:older` does not run.
   */
  @Synchronized
  fun unpack(app: Context) {
    val to = folder(app.mateDir)
    val stamp = app.assets.open("$PACK/$STAMP").use { it.readBytes().decodeToString() }
    if (runCatching { File(to, STAMP).readText() }.getOrNull() == stamp) return
    val begun = SystemClock.elapsedRealtime()
    // the old version first: both together may not fit
    to.deleteRecursively()
    val part = File(to.path + ".part").apply { deleteRecursively(); resolve("lib").mkdirs() }
    try {
      val abi = if (Process.is64Bit()) Build.SUPPORTED_64_BIT_ABIS[0] else Build.SUPPORTED_ABIS[0]
      fun put(from: String, file: File) = app.assets.open(from).use { input ->
        file.outputStream().use { input.copyTo(it, 1 shl 16) }
        file.setReadOnly() // Android 14 and newer load only read-only code
      }
      app.assets.list(PACK).orEmpty().filter { it.endsWith(".dex") || it == "res.apk" }.forEach { put("$PACK/$it", File(part, it)) }
      app.assets.list("$PACK/lib/$abi").orEmpty().forEach { put("$PACK/lib/$abi/$it", File(part, "lib/$it")) }
      File(part, STAMP).writeText(stamp)
      if (!part.renameTo(to)) throw IOException("the older engine could not be put in place")
    } finally {
      part.deleteRecursively()
    }
    Log.i(TAG, "unpacked in ${SystemClock.elapsedRealtime() - begun} ms")
  }
}

/** A React Native or Expo project of the older SDK. Android gets this class from the pack. */
class ReactOlder : ReactActivity()

/** Like [HostedResources]: before `Application.onCreate`, in `:older`, from the pack. */
class OlderResources : ContentProvider() {
  override fun onCreate(): Boolean {
    val app = context!!.applicationContext as Application
    Older.addResources(app, app.resources)
    // React Native's loader and others look for the app's libraries here
    app.applicationInfo.nativeLibraryDir = Older.libraries(app.mateDir).path
    app.registerActivityLifecycleCallbacks(object : Application.ActivityLifecycleCallbacks {
      override fun onActivityPreCreated(activity: Activity, savedInstanceState: Bundle?) {
        Older.addResources(activity, activity.resources)
        activity.setTheme(R.style.Theme_Mate_Older) // the manifest's is Mate's, whose AppCompat this process does not have
      }
      override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) = Unit
      override fun onActivityStarted(activity: Activity) = Unit
      override fun onActivityResumed(activity: Activity) = Unit
      override fun onActivityPaused(activity: Activity) = Unit
      override fun onActivityStopped(activity: Activity) = Unit
      override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) = Unit
      override fun onActivityDestroyed(activity: Activity) = Unit
    })
    return true
  }

  override fun query(uri: Uri, p: Array<String>?, s: String?, a: Array<String>?, o: String?) = null
  override fun getType(uri: Uri): String? = null
  override fun insert(uri: Uri, values: ContentValues?): Uri? = null
  override fun delete(uri: Uri, s: String?, a: Array<String>?) = 0
  override fun update(uri: Uri, values: ContentValues?, s: String?, a: Array<String>?) = 0
}

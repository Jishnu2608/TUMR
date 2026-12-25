package com.tumr.mate.engine

import android.app.Activity
import android.app.Application
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.content.res.Resources
import android.content.res.loader.ResourcesLoader
import android.content.res.loader.ResourcesProvider
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.ParcelFileDescriptor
import android.os.Process
import android.util.Log
import androidx.core.app.AppComponentFactory
import com.tumr.mate.data.Disk
import com.tumr.mate.data.Project
import com.tumr.mate.data.Projects
import com.tumr.mate.data.mateDir
import com.tumr.mate.link.CrashNote
import com.tumr.mate.link.OpenProject
import com.tumr.mate.link.Report
import dalvik.system.DexClassLoader
import org.json.JSONObject
import java.io.File

/**
 * Runs an ordinary Android app from its APK, without installing it, in the process `:apk`.
 *
 * Only public Android APIs are used: the process gets its `Application` and activities from
 * [MateComponentFactory], loaded by a class loader that sees nothing of Mate, and its resources
 * from [ResourcesLoader]. The process ends when the project closes.
 */
class HostedApk private constructor(
  private val file: File,
  private val activity: String,
  private val appClass: String,
  private val theme: Int,
  private val label: String,
  val id: String,
) {
  private val loader: ClassLoader by lazy {
    val abi = if (Process.is64Bit()) Build.SUPPORTED_64_BIT_ABIS[0] else Build.SUPPORTED_ABIS[0]
    DexClassLoader(file.path, null, "${file.path}!/lib/$abi", Activity::class.java.classLoader)
  }

  /**
   * What Android and Android's own classes use to find a class by its name in this process: a
   * fragment or a view that a layout names, for example (MATE-092). The project's classes first.
   */
  fun classes(mate: ClassLoader): ClassLoader = object : ClassLoader(mate.parent) {
    override fun loadClass(name: String, resolve: Boolean): Class<*> {
      if (name.startsWith("com.tumr.mate.")) return mate.loadClass(name)
      return try {
        loader.loadClass(name)
      } catch (_: ClassNotFoundException) {
        mate.loadClass(name)
      }
    }
  }

  fun newActivity() = loader.loadClass(activity).getDeclaredConstructor().newInstance() as Activity

  fun newApplication() = loader.loadClass(appClass).getDeclaredConstructor().newInstance() as Application

  fun addResources(resources: Resources) {
    val provider = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY).use { ResourcesProvider.loadFromApk(it) }
    resources.addLoaders(ResourcesLoader().apply { addProvider(provider) })
  }

  /** Gives each of the project's activities its resources and theme before its `onCreate`. */
  fun callbacks() = object : Application.ActivityLifecycleCallbacks {
    override fun onActivityPreCreated(activity: Activity, savedInstanceState: Bundle?) {
      addResources(activity.resources)
      if (theme != 0) activity.setTheme(theme)
      activity.title = label
    }

    override fun onActivityPostCreated(activity: Activity, savedInstanceState: Bundle?) {
      OpenProject.obey(activity, id)
      Report.drawnWith(activity.window.decorView)
    }

    override fun onActivityDestroyed(activity: Activity) = OpenProject.ended(activity)

    override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) = Unit
    override fun onActivityStarted(activity: Activity) = Unit
    override fun onActivityResumed(activity: Activity) = Unit
    override fun onActivityPaused(activity: Activity) = Unit
    override fun onActivityStopped(activity: Activity) = Unit
    override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) = Unit
  }

  companion object {
    /** The project of this process; set only in `:apk`. */
    var running: HostedApk? = null

    /** What the new process reads before anything of the app exists. */
    private fun current(mate: File) = File(mate, "apk-current.json")

    fun read(dataDir: String): HostedApk {
      val o = JSONObject(current(File(dataDir, "mate")).readText())
      return HostedApk(File(o.getString("file")), o.getString("activity"), o.getString("app"), o.getInt("theme"), o.getString("label"), o.getString("id"))
    }

    /** Opens the project's APK, which is in Mate's storage, read-only. */
    fun start(screen: Activity, project: Project) {
      val file = File(Projects(screen).folder(project.id), "app.apk")
      val packages = screen.packageManager
      val info = requireNotNull(packages.getPackageArchiveInfo(file.path, PackageManager.GET_ACTIVITIES)) { "its APK cannot be read" }
      val wanted = project.activity.ifEmpty { "MainActivity" }
      val activity = requireNotNull(info.activities?.firstOrNull { it.name == wanted || it.name.endsWith(".$wanted") || it.name.endsWith("$$wanted") }) { "it has no $wanted" }
      // the label is a resource of the APK, so Android has to be told where that is
      val app = info.applicationInfo!!.apply { sourceDir = file.path; publicSourceDir = file.path }
      activity.applicationInfo = app
      val json = JSONObject()
        .put("id", project.id).put("file", file.path).put("activity", activity.name).put("theme", activity.themeResource)
        .put("label", activity.loadLabel(packages).toString()).put("app", app.className ?: "android.app.Application")
      Disk().write(current(screen.mateDir), json.toString())
      screen.startActivity(Intent(screen, ApkActivity::class.java))
    }
  }
}

/** Declared in the manifest for `:apk`; [MateComponentFactory] replaces it with the project's activity. */
class ApkActivity : Activity() {
  // seen only when no project could be read: back to Mate
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    finish()
  }

  override fun onDestroy() {
    super.onDestroy()
    OpenProject.ended(this)
  }
}

/** Decides what the process `:apk` is made of; every other process is left as it is. */
class MateComponentFactory : AppComponentFactory() {
  override fun instantiateClassLoader(cl: ClassLoader, aInfo: ApplicationInfo): ClassLoader {
    if (Application.getProcessName().endsWith(":apk")) {
      CrashNote.install(File(aInfo.dataDir, "mate"))
      HostedApk.running = runCatching { HostedApk.read(aInfo.dataDir) }.onFailure { Log.e("MateApk", "no project to start", it) }.getOrNull()
    }
    return super.instantiateClassLoader(HostedApk.running?.classes(cl) ?: cl, aInfo)
  }

  override fun instantiateApplicationCompat(cl: ClassLoader, className: String): Application {
    val hosted = HostedApk.running ?: return super.instantiateApplicationCompat(cl, className)
    OpenProject.ownWebData(hosted.id)
    return hosted.newApplication().also { it.registerActivityLifecycleCallbacks(hosted.callbacks()) }
  }

  override fun instantiateActivityCompat(cl: ClassLoader, className: String, intent: Intent?): Activity =
    if (className == ApkActivity::class.java.name) HostedApk.running?.newActivity() ?: ApkActivity() else super.instantiateActivityCompat(cl, className, intent)
}

/** Android creates providers before `Application.onCreate`: the moment to add the project's resources to it. */
class HostedResources : ContentProvider() {
  override fun onCreate(): Boolean {
    HostedApk.running?.addResources(context!!.applicationContext.resources)
    return true
  }

  override fun query(uri: Uri, p: Array<String>?, s: String?, a: Array<String>?, o: String?) = null
  override fun getType(uri: Uri): String? = null
  override fun insert(uri: Uri, values: ContentValues?): Uri? = null
  override fun delete(uri: Uri, s: String?, a: Array<String>?) = 0
  override fun update(uri: Uri, values: ContentValues?, s: String?, a: Array<String>?) = 0
}

package com.tumr.mate.poc

import android.app.Activity
import android.app.Application
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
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
import android.provider.Settings
import android.util.Log
import android.view.Gravity
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.FrameLayout
import androidx.annotation.RequiresApi
import androidx.core.app.AppComponentFactory
import dalvik.system.DexClassLoader
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

private const val TAG = "MateApk"

/**
 * POC-06: runs an ordinary Android app from its APK, without installing it, in the process `:apk`.
 *
 * Only public Android APIs are used: the process gets its `Application` and activities from
 * [MateComponentFactory], loaded by a class loader that sees nothing of Mate, and its resources
 * from [ResourcesLoader] (Android 11 or newer). The process ends when the project closes.
 */
class HostedApk(private val file: File, private val activity: String, private val appClass: String, private val theme: Int, private val label: String, val id: String) {
  val loader: ClassLoader by lazy {
    val abi = if (Process.is64Bit()) Build.SUPPORTED_64_BIT_ABIS[0] else Build.SUPPORTED_ABIS[0]
    DexClassLoader(file.path, null, "${file.path}!/lib/$abi", Activity::class.java.classLoader)
  }

  fun newActivity() = loader.loadClass(activity).getDeclaredConstructor().newInstance() as Activity

  fun newApplication() = loader.loadClass(appClass).getDeclaredConstructor().newInstance() as Application

  @RequiresApi(Build.VERSION_CODES.R)
  fun addResources(resources: Resources) {
    val provider = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY).use { ResourcesProvider.loadFromApk(it) }
    resources.addLoaders(ResourcesLoader().apply { addProvider(provider) })
  }

  /** Gives each of the project's activities its resources and theme before its `onCreate`. */
  @RequiresApi(Build.VERSION_CODES.R)
  fun callbacks() = object : Application.ActivityLifecycleCallbacks {
    override fun onActivityPreCreated(activity: Activity, savedInstanceState: Bundle?) {
      addResources(activity.resources)
      if (theme != 0) activity.setTheme(theme)
      activity.title = label
    }

    override fun onActivityPostCreated(activity: Activity, savedInstanceState: Bundle?) {
      MateLink.obey(activity)
      val close = Button(activity).apply { text = "Close project"; isAllCaps = false; setOnClickListener { activity.finish() } }
      val settings = Button(activity).apply {
        text = "App settings"
        isAllCaps = false
        setOnClickListener { activity.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", activity.packageName, null))) }
      }
      (activity.window.decorView as ViewGroup).addView(settings, FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.TOP or Gravity.END).apply { topMargin = 220 })
      // above the app's own title bar
      (activity.window.decorView as ViewGroup).addView(close, FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.TOP or Gravity.END).apply { topMargin = 90 })
    }

    override fun onActivityDestroyed(activity: Activity) {
      if (activity.isFinishing) Process.killProcess(Process.myPid())
    }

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

    private fun current(dataDir: String) = File(dataDir, "files/apk/current.json")

    /** Called in the new process, before anything of the app exists. */
    fun read(dataDir: String): HostedApk {
      val o = JSONObject(current(dataDir).readText())
      return HostedApk(File(o.getString("file")), o.getString("activity"), o.getString("app"), o.getInt("theme"), o.getString("label"), o.optString("id", "apk"))
    }

    /** Called in Mate: fetches the APK (dev server first, then the copy in Mate) and opens it. Not on the main thread. */
    fun open(context: Context, project: Project) {
      Log.i(TAG, "open ${project.component} at=${System.currentTimeMillis()}")
      val folder = File(context.filesDir, "apk").apply { mkdirs() }
      val file = File(folder, "${project.entry}.apk")
      file.delete()
      val bytes = fetch(project.url) ?: context.assets.open("apk/${project.entry}.apk").use { it.readBytes() }
      file.createNewFile()
      val out = file.outputStream()
      file.setReadOnly() // Android 14 and newer load only read-only code; set before writing
      out.use { it.write(bytes) }
      start(context, project, file)
    }

    /** Opens an APK that is already in Mate's storage, read-only. */
    fun start(context: Context, project: Project, file: File) {
      File(context.filesDir, "apk").mkdirs()
      val info = context.packageManager.getPackageArchiveInfo(file.path, PackageManager.GET_ACTIVITIES)!!
      val activity = info.activities!!.first { if (project.activity.isEmpty()) it.name.endsWith(".MainActivity") else it.name == project.activity }
      // the label is a resource of the APK, so Android has to be told where that is
      val app = info.applicationInfo!!.apply { sourceDir = file.path; publicSourceDir = file.path }
      val json = JSONObject()
        .put("label", (activity.apply { applicationInfo = app }).loadLabel(context.packageManager).toString())
        .put("id", project.id).put("file", file.path).put("activity", activity.name).put("theme", activity.themeResource)
        .put("app", app.className ?: "android.app.Application")
      current(context.dataDir.path).writeText(json.toString())
      context.startActivity(Intent(context, ApkActivity::class.java))
    }

    private fun fetch(url: String): ByteArray? = if (url.isEmpty()) null else try {
      (URL(url).openConnection() as HttpURLConnection).run { connectTimeout = 500; inputStream.use { it.readBytes() } }
    } catch (e: java.io.IOException) {
      null
    }
  }
}

/** Declared in the manifest for `:apk`; [MateComponentFactory] replaces it with the project's activity. */
class ApkActivity : Activity()

/** Decides what the process `:apk` is made of; every other process is left as it is. */
@RequiresApi(Build.VERSION_CODES.R)
class MateComponentFactory : AppComponentFactory() {
  override fun instantiateClassLoader(cl: ClassLoader, aInfo: ApplicationInfo): ClassLoader {
    if (Application.getProcessName().endsWith(":apk")) HostedApk.running = HostedApk.read(aInfo.dataDir)
    return super.instantiateClassLoader(cl, aInfo)
  }

  override fun instantiateApplicationCompat(cl: ClassLoader, className: String): Application =
    HostedApk.running?.run { MateLink.ownWebData(id); newApplication().also { it.registerActivityLifecycleCallbacks(callbacks()) } }
      ?: super.instantiateApplicationCompat(cl, className)

  override fun instantiateActivityCompat(cl: ClassLoader, className: String, intent: Intent?): Activity =
    if (className == ApkActivity::class.java.name) HostedApk.running!!.newActivity() else super.instantiateActivityCompat(cl, className, intent)
}

/** Android creates providers before `Application.onCreate`: the moment to add the project's resources to it. */
class HostedResources : ContentProvider() {
  override fun onCreate(): Boolean {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HostedApk.running?.addResources(context!!.applicationContext.resources)
    return true
  }

  override fun query(uri: Uri, p: Array<String>?, s: String?, a: Array<String>?, o: String?) = null
  override fun getType(uri: Uri): String? = null
  override fun insert(uri: Uri, values: ContentValues?): Uri? = null
  override fun delete(uri: Uri, s: String?, a: Array<String>?) = 0
  override fun update(uri: Uri, values: ContentValues?, s: String?, a: Array<String>?) = 0
}

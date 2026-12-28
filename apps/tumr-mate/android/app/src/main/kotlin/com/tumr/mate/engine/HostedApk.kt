package com.tumr.mate.engine

import android.annotation.SuppressLint
import android.app.Activity
import android.app.Application
import android.app.Instrumentation
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.content.pm.ProviderInfo
import android.content.res.Resources
import android.content.res.loader.ResourcesLoader
import android.content.res.loader.ResourcesProvider
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.IBinder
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
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Method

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
  /** Every activity of the project: class name to its look, in the order of its manifest. */
  private val screens: Map<String, Look>,
  private val providers: List<Provider>,
  val id: String,
) {
  /** What Android would read from the project's manifest for an activity. */
  class Look(val theme: Int, val label: String, val orientation: Int, val keyboard: Int)

  /** A provider of the project's manifest: libraries that start by themselves use one (MATE-070). */
  class Provider(val name: String, val authorities: String, val meta: Map<String, String>)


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

  /** The project's activity for a screen of Mate's manifest: the one [intent] names, else the first. */
  fun newActivity(intent: Intent?): Activity {
    intent?.setExtrasClassLoader(loader) // the project's own classes can be in it
    val name = intent?.getStringExtra(SCREEN) ?: activity
    return loader.loadClass(name).getDeclaredConstructor().newInstance() as Activity
  }

  /**
   * MATE-023: the project opens one of its other activities. Android knows only Mate's manifest, so
   * the intent goes to one of Mate's empty screens and says which activity it stands for. Each
   * activity always gets the same one: "clear top" and "single top" then mean what they should.
   */
  fun redirect(intent: Intent): Intent {
    val target = intent.component?.className ?: return intent
    // another app's, such as the project's own app beside this one
    if (intent.component?.packageName != Application.getProcessName().substringBefore(':')) return intent
    val at = screens.keys.indexOf(target)
    if (at < 0 || intent.hasExtra(SCREEN)) return intent
    starting = true
    // its first one stands on the screen that Mate opened: back to it, not a second one on top
    val stand = if (target == activity) ApkActivity::class.java else SCREENS[at % SCREENS.size]
    return Intent(intent).setClassName(intent.component!!.packageName, stand.name).putExtra(SCREEN, target)
  }

  /** MATE-070: what Android does with the providers of an installed app before its `onCreate`. */
  fun startProviders(context: Context) = providers.forEach { p ->
    try {
      if (p.name == STARTUP) {
        // it would read its list from the manifest of the installed app, which is Mate
        val startup = loader.loadClass("androidx.startup.AppInitializer")
        val it = startup.getMethod("getInstance", Context::class.java).invoke(null, context)
        val start = startup.getMethod("initializeComponent", Class::class.java)
        val starters = p.meta.filterValues { v -> v == "androidx.startup" }.keys.mapNotNull { name -> runCatching { loader.loadClass(name) }.getOrNull() }
        // some refuse to start unless it has found them in the manifest itself
        runCatching {
          @Suppress("UNCHECKED_CAST")
          (startup.getDeclaredField("mDiscovered").apply { isAccessible = true }.get(it) as MutableSet<Class<*>>) += starters
        }
        starters.forEach { c -> runCatching { start.invoke(it, c) }.onFailure { e -> Log.w(TAG, "${c.name} did not start", e) } }
      } else {
        val info = ProviderInfo().apply {
          name = p.name
          packageName = context.packageName
          authority = p.authorities
          applicationInfo = context.applicationInfo
          metaData = Bundle().apply { p.meta.forEach { (k, v) -> putString(k, v) } }
        }
        (loader.loadClass(p.name).getDeclaredConstructor().newInstance() as ContentProvider).attachInfo(context, info)
      }
      Log.i(TAG, "started ${p.name}")
    } catch (e: Throwable) { // a library that needs more than Mate has must not end the project
      Log.w(TAG, "${p.name} did not start", e)
    }
  }

  fun newApplication() = loader.loadClass(appClass).getDeclaredConstructor().newInstance() as Application

  fun addResources(resources: Resources) {
    val provider = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY).use { ResourcesProvider.loadFromApk(it) }
    resources.addLoaders(ResourcesLoader().apply { addProvider(provider) })
  }

  /** Gives each of the project's activities its resources and theme before its `onCreate`. */
  fun callbacks() = object : Application.ActivityLifecycleCallbacks {
    override fun onActivityPreCreated(activity: Activity, savedInstanceState: Bundle?) {
      addResources(activity.resources)
      open += activity
      starting = false
      val look = screens[activity.javaClass.name] ?: return
      if (look.theme != 0) activity.setTheme(look.theme)
      activity.title = look.label
      if (look.orientation != ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED) activity.requestedOrientation = look.orientation
      if (look.keyboard != 0) activity.window.setSoftInputMode(look.keyboard)
      // as the project knows it
      activity.intent?.takeIf { it.hasExtra(SCREEN) }?.apply { setClassName(activity.packageName, activity.javaClass.name); removeExtra(SCREEN) }
    }

    override fun onActivityPostCreated(activity: Activity, savedInstanceState: Bundle?) {
      OpenProject.obey(activity, id)
      Report.drawnWith(activity.window.decorView)
    }

    override fun onActivityDestroyed(activity: Activity) {
      open -= activity
      if (open.isEmpty() && !starting) OpenProject.ended(activity)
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

    private const val TAG = "MateApk"
    private const val SCREEN = "com.tumr.mate.SCREEN"
    private const val STARTUP = "androidx.startup.InitializationProvider"
    private val SCREENS = listOf(
      ApkScreen1::class.java, ApkScreen2::class.java, ApkScreen3::class.java, ApkScreen4::class.java,
      ApkScreen5::class.java, ApkScreen6::class.java, ApkScreen7::class.java, ApkScreen8::class.java,
    )

    /** The project's screens that exist now, in `:apk`. */
    private val open = mutableSetOf<Activity>()

    /** One more is on its way: a start screen ends before the screen after it exists. */
    private var starting = false

    /** Whether another screen of the project stays when [activity] goes. */
    fun othersThan(activity: Activity) = starting || open.any { it !== activity && !it.isFinishing }

    fun notStarted() {
      starting = false
    }

    /** The project has crashed: Android would start one of these again. */
    fun finishAll() = open.toList().forEach { if (!it.isFinishing) it.finish() }

    /** What the new process reads before anything of the app exists. */
    private fun current(mate: File) = File(mate, "apk-current.json")

    fun read(dataDir: String): HostedApk {
      val o = JSONObject(current(File(dataDir, "mate")).readText())
      fun list(name: String) = o.getJSONArray(name).let { a -> List(a.length()) { a.getJSONObject(it) } }
      val screens = list("screens").associate { it.getString("name") to Look(it.getInt("theme"), it.getString("label"), it.getInt("orientation"), it.getInt("keyboard")) }
      val providers = list("providers").map { p ->
        val meta = p.getJSONObject("meta")
        Provider(p.getString("name"), p.getString("authorities"), meta.keys().asSequence().associateWith(meta::getString))
      }
      return HostedApk(File(o.getString("file")), o.getString("activity"), o.getString("app"), screens, providers, o.getString("id"))
    }

    /** Opens the project's APK, which is in Mate's storage, read-only. */
    fun start(screen: Activity, project: Project) {
      val file = File(Projects(screen).folder(project.id), "app.apk")
      val packages = screen.packageManager
      val info = requireNotNull(packages.getPackageArchiveInfo(file.path, PackageManager.GET_ACTIVITIES or PackageManager.GET_PROVIDERS or PackageManager.GET_META_DATA)) { "its APK cannot be read" }
      val wanted = project.activity.ifEmpty { "MainActivity" }
      val activity = requireNotNull(info.activities?.firstOrNull { it.name == wanted || it.name.endsWith(".$wanted") || it.name.endsWith("$$wanted") }) { "it has no $wanted" }
      // the label is a resource of the APK, so Android has to be told where that is
      val app = info.applicationInfo!!.apply { sourceDir = file.path; publicSourceDir = file.path }
      val screens = info.activities.orEmpty().map { a ->
        a.applicationInfo = app
        JSONObject().put("name", a.targetActivity ?: a.name).put("theme", a.themeResource).put("label", a.loadLabel(packages).toString())
          .put("orientation", a.screenOrientation).put("keyboard", a.softInputMode)
      }
      val providers = info.providers.orEmpty().filter { !it.name.endsWith("FileProvider") }.map { p ->
        val meta = JSONObject()
        p.metaData?.keySet()?.forEach { k -> p.metaData.getString(k)?.let { meta.put(k, it) } }
        // the project's package name is in them; in this process it is Mate's
        JSONObject().put("name", p.name).put("meta", meta).put("authorities", p.authority.orEmpty().replace(info.packageName, screen.packageName))
      }
      val json = JSONObject()
        .put("id", project.id).put("file", file.path).put("activity", activity.targetActivity ?: activity.name)
        .put("screens", JSONArray(screens)).put("providers", JSONArray(providers)).put("app", app.className ?: "android.app.Application")
      Disk().write(current(screen.mateDir), json.toString())
      screen.startActivity(Intent(screen, ApkActivity::class.java))
    }
  }
}

/** Declared in the manifest for `:apk`; [MateComponentFactory] replaces it with the project's activity. */
open class ApkActivity : Activity() {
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

// the project's other activities stand on these, see HostedApk.redirect
class ApkScreen1 : ApkActivity()
class ApkScreen2 : ApkActivity()
class ApkScreen3 : ApkActivity()
class ApkScreen4 : ApkActivity()
class ApkScreen5 : ApkActivity()
class ApkScreen6 : ApkActivity()
class ApkScreen7 : ApkActivity()
class ApkScreen8 : ApkActivity()

/**
 * MATE-023: sees each activity the project opens before Android does. The two places used here are
 * not in Android's documentation, but open to apps (its "unsupported" list) and unchanged since
 * Android 4; when a phone refuses them, only the project's first screen opens, as before.
 */
class ProjectInstrumentation private constructor(private val android: Instrumentation, private val project: HostedApk?) : Instrumentation() {
  /** For an activity, and for a part of one (a fragment, a question for a permission), which has a name. */
  private fun method(from: Class<*>): Method = Instrumentation::class.java.getDeclaredMethod(
    "execStartActivity", Context::class.java, IBinder::class.java, IBinder::class.java, from,
    Intent::class.java, Int::class.javaPrimitiveType, Bundle::class.java,
  ).apply { isAccessible = true }

  private val byActivity = method(Activity::class.java)
  private val byName = method(String::class.java)

  // Android calls these two: the same methods as in Instrumentation, which the SDK does not show
  @Suppress("unused")
  fun execStartActivity(who: Context?, thread: IBinder?, token: IBinder?, from: Activity?, intent: Intent, code: Int, options: Bundle?) =
    start(byActivity, who, thread, token, from, intent, code, options)

  @Suppress("unused")
  fun execStartActivity(who: Context?, thread: IBinder?, token: IBinder?, from: String?, intent: Intent, code: Int, options: Bundle?) =
    start(byName, who, thread, token, from, intent, code, options)

  private fun start(how: Method, who: Context?, thread: IBinder?, token: IBinder?, from: Any?, intent: Intent, code: Int, options: Bundle?): ActivityResult? {
    unknownPermission(who, intent)?.let { Log.w(TAG, "None of [$it is in the app's manifest") }
    return try {
      how.invoke(android, who, thread, token, from, project?.redirect(intent) ?: intent, code, options) as ActivityResult?
    } catch (e: InvocationTargetException) {
      HostedApk.notStarted()
      if (intent.action == Intent.ACTION_VIEW) Log.w(TAG, "START u0 {act=${Intent.ACTION_VIEW} dat=${intent.scheme}:} result code=-91")
      throw e.targetException // such as ActivityNotFoundException, which apps catch
    }
  }

  /**
   * MATE-095: over a cable TUMR reads Android's own words about what does not work here. Over Wi-Fi
   * it reads only the log of Mate's processes, so the same words are written there too.
   */
  private fun unknownPermission(who: Context?, intent: Intent): String? {
    if (who == null || intent.action != "android.content.pm.action.REQUEST_PERMISSIONS") return null
    val asked = intent.getStringArrayExtra("android.content.pm.extra.REQUEST_PERMISSIONS_NAMES") ?: return null
    val info = who.packageManager.getPackageInfo(who.applicationContext.packageName, PackageManager.GET_PERMISSIONS)
    return asked.find { it !in info.requestedPermissions.orEmpty() }
  }

  // only Android's own knows the process, and with it MateComponentFactory
  override fun newActivity(cl: ClassLoader, name: String, intent: Intent?): Activity = android.newActivity(cl, name, intent)

  companion object {
    private const val TAG = "MateLimits"

    @SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    fun install(project: HostedApk?) = runCatching {
      val threadClass = Class.forName("android.app.ActivityThread")
      val thread = threadClass.getDeclaredMethod("currentActivityThread").apply { isAccessible = true }.invoke(null)
      val field = threadClass.getDeclaredField("mInstrumentation").apply { isAccessible = true }
      field.set(thread, ProjectInstrumentation(field.get(thread) as Instrumentation, project))
    }.onFailure { Log.w("MateApk", "the project's other screens will not open", it) }
  }
}

/** Decides what the processes `:apk` and `:older` are made of; every other one is left as it is. */
class MateComponentFactory : AppComponentFactory() {
  override fun instantiateClassLoader(cl: ClassLoader, aInfo: ApplicationInfo): ClassLoader {
    if (Older.here()) return super.instantiateClassLoader(Older.loader(aInfo), aInfo)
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
    if (className.startsWith("com.tumr.mate.engine.Apk")) HostedApk.running?.newActivity(intent) ?: ApkActivity() else super.instantiateActivityCompat(cl, className, intent)
}

/** Android creates providers before `Application.onCreate`: the moment to add the project's resources to it. */
class HostedResources : ContentProvider() {
  override fun onCreate(): Boolean {
    HostedApk.running?.let {
      it.addResources(context!!.applicationContext.resources)
      ProjectInstrumentation.install(it)
      // libraries ask whether this is the app's main process, and do nothing in any other
      context!!.applicationContext.applicationInfo.processName = Application.getProcessName()
      it.startProviders(context!!.applicationContext)
    }
    return true
  }

  override fun query(uri: Uri, p: Array<String>?, s: String?, a: Array<String>?, o: String?) = null
  override fun getType(uri: Uri): String? = null
  override fun insert(uri: Uri, values: ContentValues?): Uri? = null
  override fun delete(uri: Uri, s: String?, a: Array<String>?) = 0
  override fun update(uri: Uri, values: ContentValues?, s: String?, a: Array<String>?) = 0
}

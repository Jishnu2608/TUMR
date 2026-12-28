package com.tumr.mate.link

import android.app.Activity
import android.app.ActivityManager
import android.app.Application
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.Process
import android.util.Log
import android.webkit.WebView
import androidx.core.content.ContextCompat
import com.tumr.mate.MainActivity
import com.tumr.mate.MateApplication
import com.tumr.mate.R
import com.tumr.mate.data.DataFolders
import com.tumr.mate.data.Disk
import com.tumr.mate.data.Engine
import com.tumr.mate.data.Memory
import com.tumr.mate.data.Project
import com.tumr.mate.data.Projects
import com.tumr.mate.data.Way
import com.tumr.mate.data.mateDir
import com.tumr.mate.engine.FlutterProjectActivity
import com.tumr.mate.engine.HostedApk
import com.tumr.mate.engine.Older
import com.tumr.mate.engine.ReactActivity
import com.tumr.mate.engine.ReactOlder
import com.tumr.mate.engine.WebActivity
import java.io.IOException

/** The one project that is open, as Mate's own process sees it: it runs in another process. */
object OpenProject {
  private const val TAG = "Mate"
  const val CLOSE = "com.tumr.mate.CLOSE"
  const val RELOAD = "com.tumr.mate.RELOAD"
  const val BESIDE = "com.tumr.mate.BESIDE"
  private const val ID = "project"
  private const val CLOSES_MS = 6000L
  private const val STOPS_MS = 1200L
  private const val STORES_MS = 400L
  private val main by lazy { Handler(Looper.getMainLooper()) }
  private const val ASK_AGAIN_MS = 400L
  private const val STARTS_MS = 20_000L // the first time after a fresh install Android checks the code

  /** Closes the open project and opens [project]. Returns why it did not, or null. Not on the main thread. */
  @Synchronized
  fun open(screen: Activity, project: Project): String? {
    Running.failure = null
    Running.asked = null
    Running.opening = project.name
    val problem = try {
      openNow(screen, project)
    } catch (e: IOException) {
      Log.e(TAG, "opening ${project.id} failed", e)
      if (Disk.isFull(e)) screen.getString(R.string.storage_full) else e.message ?: e.javaClass.simpleName
    } finally {
      Running.opening = null
    }
    // a crash has its own card
    if (problem != null && Running.crash == null) Running.failure = screen.getString(R.string.open_failed, project.name, problem)
    return problem
  }

  private fun openNow(screen: Activity, project: Project): String? {
    val app = screen.applicationContext
    close(app)
    if (runs(app)) return "the open project did not end; its data is not touched"
    CrashNote.clear(app.mateDir)
    Running.crash = null
    Running.limit = null
    Running.building = null
    if (project.engine == Engine.APK || project.sdk.isNotEmpty()) cool(app) // it gets a process of another kind
    DataFolders(app.dataDir, app.getExternalFilesDir(null)?.parentFile, app.mateDir).change(project.id)
    val release = Warm.take(app)
    try {
      return openIn(screen, app, project)
    } finally {
      release()
    }
  }

  private fun openIn(screen: Activity, app: Context, project: Project): String? {
    val warm = processes(app).isNotEmpty()
    when (project.engine) {
      Engine.WEB -> start(screen, WebActivity::class.java, project)
      Engine.REACT_NATIVE -> if (project.sdk.isEmpty()) {
        start(screen, ReactActivity::class.java, project)
      } else {
        if (Older.sdk(app) != project.sdk) return "this TUMR Mate has no engine for Expo SDK ${project.sdk}"
        Older.unpack(app)
        start(screen, ReactOlder::class.java, project)
      }
      Engine.FLUTTER -> {
        if (!(app as MateApplication).flutterEngines.fits(project)) return app.flutterEngines.refusal()
        start(screen, FlutterProjectActivity::class.java, project)
      }
      Engine.APK -> HostedApk.start(screen, project)
    }
    // Android drops the request without an error when Mate is not in front: do not claim success
    var pid = 0
    until(STARTS_MS) {
      processes(app).firstOrNull()?.let { pid = it.pid }
      pid != 0 && (Running.pid == pid || !runs(app))
    }
    if (pid == 0 || (warm && Running.pid == null && runs(app))) {
      processes(app).forEach { Process.killProcess(it.pid) }
      return "Android did not open it: is Mate in front?"
    }
    if (Running.pid != pid && !runs(app)) {
      // it ended before it had a screen, so nobody else reports it
      val (kind, text) = Running.end(app, pid)
      Running.ended(app, kind, project.id, text)
      return "it ended while it started: ${text.lineSequence().firstOrNull().orEmpty().ifEmpty { "no reason known" }}"
    }
    Projects(app).opened(project.id)
    Memory(app.mateDir).went(project.id, Way.MATE)
    Log.i(TAG, "opened ${project.id}")
    return null
  }

  /** MATE-027: has the next project's process ready. False: the last one's is still ending. Not on the main thread. */
  @Synchronized
  fun warm(app: Context): Boolean {
    if (Running.project != null || runs(app)) return false
    Warm.start(app)
    return true
  }

  /** Without the process that waits, whose memory another app can use. Not on the main thread. */
  @Synchronized
  fun cool(app: Context) {
    val release = Warm.take(app)
    release()
    if (Running.project == null) processes(app).forEach { Process.killProcess(it.pid) }
    until(2000) { !runs(app) }
  }

  private fun start(screen: Activity, target: Class<out Activity>, project: Project) =
    screen.startActivity(Intent(screen, target).putExtra(ID, project.id))

  /** Deletes the project's files and data on this device; closes it first. Not on the main thread. */
  @Synchronized
  fun forget(app: Context, project: Project) {
    if (Running.project == project.id) close(app)
    if (runs(app)) return
    if (Running.crash?.id == project.id) Running.crash = null
    DataFolders(app.dataDir, app.getExternalFilesDir(null)?.parentFile, app.mateDir).forget(project.id)
    Projects(app).folders.forget(project.id)
    Memory(app.mateDir).forget(project.id)
  }

  /** Its own app was opened: that is what a tap opens next, and the project is the last one used. */
  fun usedAsOwnApp(app: Context, id: String) {
    Memory(app.mateDir).went(id, Way.OWN)
    Projects(app).run { if (find(id) != null) opened(id) }
  }

  /** The project's ID in the intent that opened a project screen. */
  fun idIn(intent: Intent): String = intent.getStringExtra(ID).orEmpty()

  fun reload(app: Context) = app.sendBroadcast(Intent(RELOAD).setPackage(app.packageName))

  /**
   * Asks the open project to finish and waits until its process is gone. Asks again and again, because
   * a project that is still starting does not listen yet; ends its process if it never answers.
   */
  @Synchronized
  fun close(app: Context) {
    Running.closing()
    var asked = 0L
    val closed = until(CLOSES_MS) {
      val gone = !runs(app)
      if (!gone && System.currentTimeMillis() - asked > ASK_AGAIN_MS) {
        asked = System.currentTimeMillis()
        app.sendBroadcast(Intent(CLOSE).setPackage(app.packageName))
      }
      gone
    }
    if (closed) return
    Log.w(TAG, "the project did not close by itself: ending its process")
    processes(app).forEach { Process.killProcess(it.pid) }
    until(2000) { !runs(app) }
  }

  fun runs(app: Context) = processes(app).any { !Warm.waits(it.processName) }

  private fun processes(app: Context) = app.getSystemService(ActivityManager::class.java).runningAppProcesses.orEmpty()
    .filter { it.uid == app.applicationInfo.uid && ":" in it.processName }

  private fun until(ms: Long, test: () -> Boolean): Boolean {
    val end = System.currentTimeMillis() + ms
    while (!test()) {
      if (System.currentTimeMillis() > end) return false
      Thread.sleep(30)
    }
    return true
  }

  /**
   * Called by every project screen: it obeys `close` and `reload`, and keeps Mate reachable.
   * [lastWords] runs before the end of the process when Android did not get to `onDestroy`.
   */
  fun obey(screen: Activity, project: String, lastWords: () -> Unit = {}, reload: () -> Unit = {}) {
    val receiver = object : BroadcastReceiver() {
      override fun onReceive(context: Context, intent: Intent) = when (intent.action) {
        CLOSE -> screen.finish()
        Limits.ACTION -> Limits.show(screen, intent)
        // from the project's screen: Android puts the other app next to the one that asks
        BESIDE -> {
          @Suppress("DEPRECATION")
          val app = intent.getParcelableExtra<ComponentName>(BESIDE)
          val open = Intent(Intent.ACTION_MAIN).setComponent(app).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_LAUNCH_ADJACENT)
          runCatching { screen.startActivity(open) }.onFailure { Log.w(TAG, "side by side: $it") }
          Unit
        }
        else -> reload()
      }
    }
    val filter = IntentFilter(CLOSE).apply {
      addAction(RELOAD)
      addAction(Limits.ACTION)
      addAction(BESIDE)
    }
    ContextCompat.registerReceiver(screen, receiver, filter, ContextCompat.RECEIVER_NOT_EXPORTED)
    screen.registerActivityLifecycleCallbacks(object : Application.ActivityLifecycleCallbacks {
      override fun onActivityPaused(activity: Activity) {
        // a Kotlin or Java project goes on with its other screens
        if (!activity.isFinishing || HostedApk.othersThan(activity)) return
        backToMate(activity)
        // Android stops a finished screen only when its closing animation is over, which took more
        // than 6 s on an emulator (measured): every change of the project waited for that
        main.postDelayed({ if (HostedApk.othersThan(activity)) return@postDelayed; if (!activity.isDestroyed) lastWords(); ended(activity) }, STOPS_MS)
      }

      override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) = Unit
      override fun onActivityStarted(activity: Activity) = Unit
      override fun onActivityResumed(activity: Activity) = ProjectHandle.fit(activity, project)
      override fun onActivityStopped(activity: Activity) = Unit
      override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) = Unit
      override fun onActivityDestroyed(activity: Activity) = Unit
    })
    Report.start(screen, project)
  }

  /** Mate's screen is not under the project any more when Mate itself has crashed: open it, not the home screen. */
  fun backToMate(from: Activity) {
    if (from.isTaskRoot) from.startActivity(Intent().setClassName(from.packageName, MainActivity::class.java.name))
  }

  /**
   * A WebView data folder for this project's process: without it projects see each other's web storage.
   * Must run before anything in the process uses a WebView.
   */
  fun ownWebData(id: String) {
    runCatching { WebView.setDataDirectorySuffix(id) }.onFailure { Log.w(TAG, "web data folder: $it") }
  }

  /** A project's process ends with its screen: nothing of it stays behind. */
  fun ended(screen: Activity) {
    if (!screen.isFinishing) return
    if (!Report.failed) Report.closing()
    // a web view that was just closed writes the page's storage now
    main.postDelayed({ Process.killProcess(Process.myPid()) }, if (screen is WebActivity) STORES_MS else 0)
  }
}

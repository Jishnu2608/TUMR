package com.tumr.mate.link

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.content.pm.ServiceInfo
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.tumr.mate.R
import com.tumr.mate.data.Projects
import com.tumr.mate.data.mateDir
import kotlin.concurrent.thread

/**
 * Lives in Mate's own process. The open project is bound to it, which brings that process back when
 * Android has ended it; the project tells it what happens ([Report]). While a project is open it is
 * a foreground service: otherwise Android freezes Mate about 15 s after another app came to the
 * front (measured), and TUMR gets no answer. MATE-168: without a project too, for [WAITS_MS] while
 * it is connected to a PC: Android 15 and newer cut the network of an app behind others, and TUMR
 * took a phone that lay on the table for gone.
 */
class MateService : Service() {
  private val messenger by lazy {
    Messenger(
      Handler(Looper.getMainLooper()) { m ->
        Running.told(applicationContext, m)
        true
      },
    )
  }

  /** Android starts only this service again, not Mate's screen: TUMR must still get an answer. */
  override fun onCreate() {
    super.onCreate()
    now = this
    MateLink.listen(applicationContext)
  }

  /** Swiped away from the recent apps: the person closes Mate, and an open project goes on. */
  override fun onTaskRemoved(rootIntent: Intent?) {
    if (Running.project != null || installing) return
    linked = null
    Wifi.problem = null
    Wifi.stop()
    stopForeground(STOP_FOREGROUND_REMOVE)
    stopSelf()
  }

  override fun onDestroy() {
    if (now === this) now = null
    late.removeCallbacksAndMessages(null)
    super.onDestroy()
  }

  override fun onBind(intent: Intent): IBinder = messenger.binder

  /** From [stayAwake]. */
  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    starting = false
    if (intent?.action == DISCONNECT) {
      linked = null
      Wifi.stop()
      if (Running.project == null) {
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
        return START_NOT_STICKY
      }
    }
    intent?.getStringExtra(NAME)?.let { opened = it }
    show()
    return START_NOT_STICKY
  }

  private val late = Handler(Looper.getMainLooper())

  /** What Mate is awake for now; for nothing: it rests. */
  private fun show() {
    late.removeCallbacksAndMessages(null)
    val manager = getSystemService(NotificationManager::class.java)
    manager.createNotificationChannel(NotificationChannel(CHANNEL, getString(R.string.open_project), NotificationManager.IMPORTANCE_LOW))
    val back = PendingIntent.getActivity(this, 0, packageManager.getLaunchIntentForPackage(packageName), PendingIntent.FLAG_IMMUTABLE)
    if (installing) {
      val busy = Notification.Builder(this, CHANNEL).setSmallIcon(R.drawable.ic_notification).setContentTitle(getString(R.string.installing))
        .setContentText(getString(R.string.stays_connected)).setContentIntent(back).setOngoing(true).build()
      return startForeground(NOTE, busy, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
    }
    val pc = linked
    if (Running.project == null && pc != null) {
      val end = PendingIntent.getService(this, 1, Intent(this, MateService::class.java).setAction(DISCONNECT), PendingIntent.FLAG_IMMUTABLE)
      val waits = Notification.Builder(this, CHANNEL).setSmallIcon(R.drawable.ic_notification).setContentTitle(getString(R.string.wifi_connected, pc))
        .setContentText(getString(R.string.waits_for_projects)).setContentIntent(back).setOngoing(true)
        .addAction(Notification.Action.Builder(null, getString(R.string.wifi_disconnect), end).build()).build()
      startForeground(NOTE, waits, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
      late.postDelayed({ link(this, null) }, WAITS_MS)
      return
    }
    val note = Notification.Builder(this, CHANNEL)
      .setSmallIcon(R.drawable.ic_notification)
      .setContentTitle(getString(R.string.is_open, opened))
      .setContentText(getString(R.string.stays_connected))
      .setContentIntent(back)
      .setOngoing(true)
      .addAction(action(R.string.reload, OpenProject.RELOAD))
      .addAction(action(R.string.close, OpenProject.CLOSE))
      .build()
    startForeground(NOTE, note, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
    if (Running.project == null) stopSelf() // nothing (any more)
  }

  /** The project's screen listens to both, as it does for TUMR (MATE-065). */
  private fun action(title: Int, what: String): Notification.Action {
    val intent = PendingIntent.getBroadcast(this, title, Intent(what).setPackage(packageName), PendingIntent.FLAG_IMMUTABLE)
    return Notification.Action.Builder(null, getString(title), intent).build()
  }

  companion object {
    private const val CHANNEL = "open-project"
    private const val NAME = "name"
    private const val CALLS = "pc-calls"
    private const val CALL = 2
    private const val CALL_MS = 60_000L
    private const val NOTE = 1
    private const val DISCONNECT = "com.tumr.mate.DISCONNECT"
    private const val WAITS_MS = 30 * 60_000L

    @Volatile private var now: MateService? = null
    @Volatile private var opened = ""

    /** The PC that Mate stays connected to behind other apps, or null. */
    @Volatile private var linked: String? = null

    /** MATE-168: from Mate's own screen, before it goes behind another app; null: not any more. */
    fun link(app: Context, pc: String?) {
      if (linked == pc && (pc == null || now != null)) return
      linked = pc
      if (installing || Running.project != null) return
      if (pc != null) wake(app, Intent(app, MateService::class.java)) else rest(app)
    }

    /**
     * Android was asked for the service and has not started it yet. Ending it now would end Mate
     * ("did not then call startForeground"): it looks itself, as it starts, whether it is needed.
     */
    @Volatile private var starting = false

    /** MATE-168: the PC opens a project and Mate is behind another app: only the person can bring it back. */
    fun call(app: Context, pc: String) {
      val manager = app.getSystemService(NotificationManager::class.java)
      manager.createNotificationChannel(NotificationChannel(CALLS, app.getString(R.string.calls), NotificationManager.IMPORTANCE_HIGH))
      val back = PendingIntent.getActivity(app, 0, app.packageManager.getLaunchIntentForPackage(app.packageName), PendingIntent.FLAG_IMMUTABLE)
      val note = Notification.Builder(app, CALLS).setSmallIcon(R.drawable.ic_notification).setContentTitle(app.getString(R.string.pc_opens, pc))
        .setContentText(app.getString(R.string.tap_to_show)).setContentIntent(back).setAutoCancel(true).setOnlyAlertOnce(true).setTimeoutAfter(CALL_MS).build()
      manager.notify(CALL, note) // without the permission Android shows nothing
    }

    /** Mate is in front. */
    fun answered(app: Context) = app.getSystemService(NotificationManager::class.java).cancel(CALL)

    private fun wake(app: Context, intent: Intent) {
      starting = true
      try {
        app.startForegroundService(intent)
      } catch (e: IllegalStateException) {
        starting = false
        // Android 12 and newer allow it only while the project is in front; Mate was restarted behind
        // another app. It is bound all the same, and awake as soon as the project is in front.
        Log.w("Mate", "no foreground service now: ${e.message}")
      }
    }

    fun stayAwake(app: Context, id: String) {
      val name = Projects(app).find(id)?.name ?: id
      wake(app, Intent(app, MateService::class.java).putExtra(NAME, name))
    }

    @Volatile private var installing = false

    /** A project's own app is on its way to this phone (MATE-131). */
    fun install(app: Context, now: Boolean) {
      installing = now
      if (now) stayAwake(app, "") else if (Running.project == null) rest(app)
    }

    fun rest(app: Context) {
      // still connected to a PC, and awake already: it only says something else now
      val still = now
      if (starting) return
      if (linked != null && still != null) {
        still.late.post { still.show() }
      } else {
        app.stopService(Intent(app, MateService::class.java))
      }
    }
  }
}

/** The open project as Mate's own process knows it. */
object Running {
  val events = Events()

  /** [alive] is kept on purpose: once it is collected, Android no longer says when its process ends. */
  private class Here(val id: String, val pid: Int, val alive: IBinder) {
    @Volatile var closing = false
    var awake: ServiceConnection? = null
  }

  @Volatile private var here: Here? = null

  /** The ID of the open project, or null. */
  val project get() = here?.id
  val pid get() = here?.pid

  /** The project that crashed last, until another one is opened or the user has read it. */
  var crash by mutableStateOf<Crash?>(null)

  /** The name of the project that is being opened, for Mate's own screen. */
  var opening by mutableStateOf<String?>(null)

  /** The project that TUMR was asked to start on the PC ([AskPc]). */
  var asked by mutableStateOf<Asked?>(null)

  /** Why the last one did not open, in words, or null. */
  var failure by mutableStateOf<String?>(null)

  /** The name of the project that TUMR builds as its own app now (MATE-040). */
  var building by mutableStateOf<String?>(null)

  /** A limit that ended the project, for Mate's own screen (TMW-09). */
  var limit by mutableStateOf<Limit?>(null)

  /** Goes up when TUMR has changed the list, so that an open list shows it at once (MATE-063). */
  var changes by mutableIntStateOf(0)

  /** From now on its end is wanted. */
  fun closing() {
    here?.closing = true
  }

  internal fun told(app: Context, m: Message) {
    val text = m.data.getString(Report.TEXT).orEmpty()
    when (m.what) {
      Report.HERE -> {
        val now = Here(m.data.getString(Report.ID).orEmpty(), m.data.getInt(Report.PID), m.data.getBinder(Report.LIFE) ?: return)
        if (here?.pid == now.pid) return
        here = now
        events.add(EventKind.OPENED, now.id)
        MateService.stayAwake(app, now.id)
        now.awake = ProjectAwake.hold(app, m.data.getString(Report.AWAKE)!!)
        // false: it has ended already
        runCatching { now.alive.linkToDeath({ gone(app, now) }, 0) }.onFailure { gone(app, now) }
      }
      Report.DRAWN -> here?.let { events.add(EventKind.DRAWN, it.id) }
      Report.ERROR -> here?.let { events.add(EventKind.ERROR, it.id, text) }
      Report.CLOSING -> closing()
      Report.CHOSE -> here?.let { h ->
        val limit = m.data.getString(Report.LIMIT).orEmpty()
        Choice.entries.find { it.name == text }?.let { Limits.chosen(app, h.id, limit, it) }
      }
    }
  }

  private fun gone(app: Context, was: Here) = thread(name = "mate-ended") {
    was.awake?.let { runCatching { app.unbindService(it) } }
    Thread.sleep(LAST_WORDS_MS) // its last message may still be on the way
    val (kind, text) = if (was.closing) EventKind.CLOSED to "" else end(app, was.pid)
    if (here === was) {
      here = null
      MateService.rest(app)
    }
    ended(app, kind, was.id, text)
  }

  fun ended(app: Context, kind: EventKind, id: String, text: String) {
    if (kind == EventKind.CRASHED) crash = Crash.of(id, Projects(app).find(id)?.name ?: id, text)
    events.add(kind, id, text)
  }

  /** Why the process ended: its own note about an exception, else what Android recorded. */
  fun end(app: Context, pid: Int): Pair<EventKind, String> {
    CrashNote.take(app.mateDir)?.let { return EventKind.CRASHED to it }
    val manager = app.getSystemService(ActivityManager::class.java)
    var info: ApplicationExitInfo? = null
    for (i in 1..10) { // Android writes it down a moment later
      info = manager.getHistoricalProcessExitReasons(app.packageName, pid, 1).firstOrNull()
      if (info != null) break
      Thread.sleep(100)
    }
    val said = info?.description?.let { " ($it)" }.orEmpty()
    return when (info?.reason) {
      ApplicationExitInfo.REASON_CRASH, ApplicationExitInfo.REASON_INITIALIZATION_FAILURE -> EventKind.CRASHED to "it crashed$said"
      // at the second one in a minute Android closes Mate's screen too and lets Mate open nothing
      // (measured): the card waits there, and TUMR can bring Mate to the front
      ApplicationExitInfo.REASON_CRASH_NATIVE -> EventKind.CRASHED to "it crashed in native code$said"
      ApplicationExitInfo.REASON_ANR -> EventKind.CRASHED to "it did not respond any more$said"
      ApplicationExitInfo.REASON_USER_REQUESTED, ApplicationExitInfo.REASON_USER_STOPPED, ApplicationExitInfo.REASON_EXIT_SELF ->
        EventKind.CLOSED to ""
      else -> EventKind.CLOSED to "Android ended it$said"
    }
  }

  private const val LAST_WORDS_MS = 200L
}

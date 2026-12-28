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
 * front (measured), and TUMR gets no answer.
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
    MateLink.listen(applicationContext)
  }

  override fun onBind(intent: Intent): IBinder = messenger.binder

  /** From [stayAwake]. */
  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val manager = getSystemService(NotificationManager::class.java)
    manager.createNotificationChannel(NotificationChannel(CHANNEL, getString(R.string.open_project), NotificationManager.IMPORTANCE_LOW))
    val back = PendingIntent.getActivity(this, 0, packageManager.getLaunchIntentForPackage(packageName), PendingIntent.FLAG_IMMUTABLE)
    if (installing) {
      val busy = Notification.Builder(this, CHANNEL).setSmallIcon(R.drawable.ic_notification).setContentTitle(getString(R.string.installing))
        .setContentText(getString(R.string.stays_connected)).setContentIntent(back).setOngoing(true).build()
      startForeground(NOTE, busy, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
      return START_NOT_STICKY
    }
    val note = Notification.Builder(this, CHANNEL)
      .setSmallIcon(R.drawable.ic_notification)
      .setContentTitle(getString(R.string.is_open, intent?.getStringExtra(NAME).orEmpty()))
      .setContentText(getString(R.string.stays_connected))
      .setContentIntent(back)
      .setOngoing(true)
      .addAction(action(R.string.reload, OpenProject.RELOAD))
      .addAction(action(R.string.close, OpenProject.CLOSE))
      .build()
    startForeground(NOTE, note, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
    if (Running.project == null) rest(this) // closed again before this ran
    return START_NOT_STICKY
  }

  /** The project's screen listens to both, as it does for TUMR (MATE-065). */
  private fun action(title: Int, what: String): Notification.Action {
    val intent = PendingIntent.getBroadcast(this, title, Intent(what).setPackage(packageName), PendingIntent.FLAG_IMMUTABLE)
    return Notification.Action.Builder(null, getString(title), intent).build()
  }

  companion object {
    private const val CHANNEL = "open-project"
    private const val NAME = "name"
    private const val NOTE = 1

    fun stayAwake(app: Context, id: String) {
      val name = Projects(app).find(id)?.name ?: id
      try {
        app.startForegroundService(Intent(app, MateService::class.java).putExtra(NAME, name))
      } catch (e: IllegalStateException) {
        // Android 12 and newer allow it only while the project is in front; Mate was restarted behind
        // another app. It is bound all the same, and awake as soon as the project is in front.
        Log.w("Mate", "no foreground service now: ${e.message}")
      }
    }

    @Volatile private var installing = false

    /** A project's own app is on its way to this phone (MATE-131). */
    fun install(app: Context, now: Boolean) {
      installing = now
      if (now) stayAwake(app, "") else if (Running.project == null) rest(app)
    }

    fun rest(app: Context) {
      app.stopService(Intent(app, MateService::class.java))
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

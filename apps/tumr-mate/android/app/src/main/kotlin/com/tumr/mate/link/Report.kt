package com.tumr.mate.link

import android.app.Activity
import android.app.Application
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Binder
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.os.Process
import android.os.RemoteException
import android.view.View
import android.view.ViewTreeObserver
import com.tumr.mate.engine.HostedApk
import java.io.File
import java.lang.ref.WeakReference
import kotlin.concurrent.thread

/** In the project's process: tells Mate's own process what happens here. */
object Report {
  const val ID = "id"
  const val PID = "pid"
  const val LIFE = "life"
  const val TEXT = "text"
  const val APK = "apk"
  const val LIMIT = "limit"
  const val HERE = 1
  const val DRAWN = 2
  const val ERROR = 3
  const val CLOSING = 4
  const val CHOSE = 5

  /** Exists as long as this process: Mate hears from Android when it is gone. */
  private val life = Binder()
  private val main = Handler(Looper.getMainLooper())
  private val waiting = mutableListOf<Pair<Int, String>>()
  private var id: String? = null
  private var mate: Messenger? = null
  private var drawn = false

  @Volatile internal var screen: WeakReference<Activity>? = null
    private set

  @Volatile var failed = false
    private set

  private val connection = object : ServiceConnection {
    // again after Android has ended and restarted Mate's own process
    override fun onServiceConnected(name: ComponentName, service: IBinder) = synchronized(Report) {
      mate = Messenger(service)
      send(HERE)
      if (drawn) send(DRAWN)
      waiting.forEach { (what, text) -> send(what, text) }
      waiting.clear()
    }

    override fun onServiceDisconnected(name: ComponentName) {
      synchronized(Report) { mate = null }
      main.postDelayed(::bindAgain, AGAIN_MS)
    }
  }

  /**
   * Android starts Mate's own process again for this connection, but gives up after it crashed twice
   * in a minute (measured). Asking anew from a screen in front works then too.
   */
  private fun bindAgain() {
    val from = synchronized(this) { screen?.get()?.takeIf { mate == null && !it.isFinishing } } ?: return
    runCatching { from.applicationContext.unbindService(connection) }
    bind(from)
    main.postDelayed(::bindAgain, AGAIN_MS)
  }

  private fun bind(screen: Activity) {
    val service = Intent().setClassName(screen.packageName, MateService::class.java.name)
    screen.applicationContext.bindService(service, connection, Context.BIND_AUTO_CREATE)
  }

  /** The project [project] has a screen. Binding keeps Mate reachable while it is open. */
  fun start(screen: Activity, project: String) = synchronized(this) {
    this.screen = WeakReference(screen)
    if (id != null) return@synchronized
    id = project
    // Android freezes Mate's own process about 10 s after a project's process takes the screen
    // (measured), and TUMR gets no answer any more. A bound service makes both count as in use.
    bind(screen)
    ProjectAwake.create(screen.applicationContext, isApk())
  }

  private fun isApk() = Application.getProcessName().endsWith(":apk")

  fun drawn() = synchronized(this) {
    if (drawn) return@synchronized
    drawn = true
    if (mate != null) send(DRAWN)
  }

  /** [drawn], at the first picture of [view] for which [ready] holds. */
  fun drawnWith(view: View, ready: () -> Boolean = { true }) {
    view.viewTreeObserver.addOnDrawListener(object : ViewTreeObserver.OnDrawListener {
      private var done = false

      override fun onDraw() {
        if (done || !ready()) return
        done = true
        drawn()
        view.post { view.viewTreeObserver.removeOnDrawListener(this) } // not allowed while it draws
      }
    })
  }

  fun error(text: String) = synchronized(this) {
    if (mate != null) send(ERROR, text) else waiting += ERROR to text
  }

  /** The project cannot go on after [text]: its end is a crash, although Android sees none. */
  fun failure(mate: File, text: String) {
    failed = true
    CrashNote.leave(mate, text)
  }

  fun closing() = synchronized(this) { send(CLOSING) }

  /** The person chose at the card of [limit]. */
  fun chose(limit: String, choice: Choice) = synchronized(this) { send(CHOSE, choice.name, limit) }

  private fun send(what: Int, text: String = "", limit: String = "") {
    val message = Message.obtain(null, what)
    message.data = Bundle().apply {
      putString(ID, id)
      putInt(PID, Process.myPid())
      putBinder(LIFE, life)
      putString(TEXT, text.take(LONGEST))
      putString(LIMIT, limit)
      putBoolean(APK, isApk())
    }
    try {
      mate?.send(message)
    } catch (_: RemoteException) { // Mate ended; Android connects again
    }
  }

  private const val LONGEST = 8000
  private const val AGAIN_MS = 4000L
}

/** The exception that ended a project's process, left in a file: the process has no time for more. */
object CrashNote {
  private const val NAME = "crash.txt"
  private const val LONGEST = 6000

  /**
   * Android's own handler is not asked: at the second crash in a minute it shows "TUMR Mate keeps
   * stopping" over everything and closes Mate's screen too. The exception is in the device's log
   * all the same, written before any handler runs.
   */
  fun install(mate: File) = Thread.setDefaultUncaughtExceptionHandler { _, e ->
    try {
      leave(mate, e.stackTraceToString())
      Report.screen?.get()?.let {
        OpenProject.backToMate(it)
        it.finish() // else Android starts it again
        HostedApk.finishAll()
      }
    } finally {
      Process.killProcess(Process.myPid())
    }
  }

  fun leave(mate: File, text: String) {
    runCatching { File(mate, NAME).writeText(text.take(LONGEST)) }
  }

  fun clear(mate: File) {
    File(mate, NAME).delete()
  }

  /** The note, once. */
  fun take(mate: File): String? {
    val note = File(mate, NAME)
    if (!note.isFile) return null
    return note.readText().trim().also { note.delete() }.ifEmpty { null }
  }
}

/**
 * Finds errors in the lines Flutter prints: a block between two `══` lines, or `Unhandled Exception`
 * with its stack. [line] and [pause] return a complete error, or null.
 */
class FlutterErrors {
  private val block = mutableListOf<String>()
  private var framed = false

  fun line(text: String): String? {
    val opens = "EXCEPTION CAUGHT BY" in text
    val unhandled = "Unhandled Exception:" in text
    if (opens || unhandled || "Another exception was thrown:" in text) {
      val before = take()
      block += text
      framed = opens
      return before
    }
    if (block.isEmpty()) return null
    if (framed) {
      if (block.size < 200) block += text
      return if (text.isNotBlank() && text.trim().all { it == '═' }) take() else null
    }
    if (text.trimStart().startsWith("#") || text.trim() == "<asynchronous suspension>") {
      block += text
      return null
    }
    return take()
  }

  /** Nothing was printed for a moment: an error without an end line is complete. */
  fun pause(): String? = if (framed) null else take()

  private fun take(): String? = block.joinToString("\n").ifEmpty { null }.also {
    block.clear()
    framed = false
  }

  companion object {
    /** Reads this process's own log, the only place where a hosted Flutter project's errors are. */
    fun watch() = thread(name = "mate-flutter-errors", isDaemon = true) {
      runCatching {
        val log = ProcessBuilder("logcat", "--pid=${Process.myPid()}", "-v", "raw", "flutter:V", "*:S").start()
        val errors = FlutterErrors()
        log.inputStream.bufferedReader().use { r ->
          while (true) {
            if (!r.ready()) {
              Thread.sleep(300)
              if (!r.ready()) errors.pause()?.let(Report::error)
              continue
            }
            errors.line(r.readLine() ?: break)?.let(Report::error)
          }
        }
      }
    }
  }
}

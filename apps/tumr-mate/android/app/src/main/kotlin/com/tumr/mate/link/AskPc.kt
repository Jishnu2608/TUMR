package com.tumr.mate.link

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import com.tumr.mate.R
import com.tumr.mate.data.Engine
import com.tumr.mate.data.Project
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.atomic.AtomicInteger

/**
 * MATE-140: a web, React Native or Expo project comes from its dev server on the PC, and TUMR ends
 * that when the project is closed. A tap in Mate's list then asks TUMR to start the project: an
 * event with its ID. TUMR answers at once that it does, and opens the project as after
 * `tumr mate start`; only folders the person has trusted there. Without a TUMR that listens, Mate
 * says that the project needs the PC.
 */
object AskPc {
  private const val ANSWERS_MS = 4000L
  private const val STARTS_MS = 5 * 60_000L // a first start can install packages
  private const val SERVES_MS = 1500
  private val main by lazy { Handler(Looper.getMainLooper()) }
  private val listening = AtomicInteger()

  /** TUMR reads the events here and starts what is asked for, as long as [read] runs. */
  internal fun whileListening(read: () -> Unit) {
    listening.incrementAndGet()
    try {
      read()
    } finally {
      listening.decrementAndGet()
    }
  }

  /** Whether the project comes from the PC. */
  fun concerns(project: Project) = !project.needsFile && project.url.isNotEmpty()

  /** Whether its dev server answers. Not on the main thread. */
  fun serves(project: Project) = runCatching {
    val react = project.engine == Engine.REACT_NATIVE
    val c = URL(if (react) "http://${project.url}/status" else project.url).openConnection() as HttpURLConnection
    c.connectTimeout = SERVES_MS
    c.readTimeout = SERVES_MS
    try {
      // any answer of a web server will do; a forwarded port without a server only hangs up
      if (react) "packager-status:running" in c.inputStream.bufferedReader().readText() else c.responseCode > 0
    } finally {
      c.disconnect()
    }
  }.getOrDefault(false)

  /**
   * Asks TUMR to start [project], also when its dev server still answers: only a run of TUMR's
   * brings live changes and problems. False: nobody listens. Not on the main thread.
   */
  fun start(app: Context, project: Project): Boolean {
    if (listening.get() == 0) return false
    // MATE-159: it starts already; asking again would begin from the front
    if (Running.asked?.id == project.id) return true
    Running.failure = null
    val asked = Asked(project.id, project.name)
    Running.asked = asked
    Running.events.add(EventKind.START, project.id)
    val end = SystemClock.elapsedRealtime() + ANSWERS_MS
    while (Running.asked === asked && !asked.answered && SystemClock.elapsedRealtime() < end) Thread.sleep(50)
    if (Running.asked !== asked) return true // it opens already, or TUMR said no
    if (!asked.answered) { // a connection that has just ended
      Running.asked = null
      return false
    }
    main.postDelayed({ if (Running.asked === asked) gaveUp(app, asked, null) }, STARTS_MS)
    return true
  }

  /** Nobody can start it: what the person can do. */
  fun missing(app: Context, project: Project) = gaveUp(app, Asked(project.id, project.name), null)

  /** TUMR's answer: it starts the project, or [error] says why not. */
  internal fun answer(app: Context, id: String, error: String) {
    val asked = Running.asked?.takeIf { it.id == id } ?: return
    if (error.isEmpty()) asked.answered = true else gaveUp(app, asked, error)
  }

  private fun gaveUp(app: Context, asked: Asked, why: String?) {
    Log.i("Mate", "${asked.id} was not started by a PC: ${why ?: "no answer"}")
    Running.asked = null
    Running.failure = if (why == null) app.getString(R.string.needs_pc, asked.name) else app.getString(R.string.pc_refused, asked.name, why)
  }
}

/** A project that TUMR is asked to start. */
class Asked(val id: String, val name: String) {
  @Volatile internal var answered = false
}

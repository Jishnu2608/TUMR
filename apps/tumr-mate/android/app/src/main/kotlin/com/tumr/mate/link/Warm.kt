package com.tumr.mate.link

import android.app.ActivityManager
import android.app.Service
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Binder
import android.os.IBinder
import android.util.Log
import com.tumr.mate.MateApplication
import kotlin.concurrent.thread

/**
 * MATE-027: the process of the next project, started while the person still looks at Mate's list. It
 * loads the engines' code, which is the same for every project, and touches no project's data: the
 * data folders change places only when a project is opened.
 */
class Warm : Service() {
  override fun onBind(intent: Intent): IBinder {
    thread(name = "mate-warm", priority = Thread.MIN_PRIORITY + 1) {
      runCatching { (application as MateApplication).warm() }.onFailure { Log.w("Mate", "warming up: $it") }
    }
    return Binder()
  }

  /** In Mate's own process; every call from [OpenProject], one at a time. */
  companion object {
    @Volatile private var held: ServiceConnection? = null

    /** The process that waits: no project runs in it. */
    fun waits(process: String) = held != null && process.endsWith(":project")

    fun start(app: Context) {
      if (held != null || app.getSystemService(ActivityManager::class.java).isLowRamDevice) return
      val connection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName, service: IBinder) = Unit
        override fun onServiceDisconnected(name: ComponentName) = Unit
      }
      held = connection
      app.bindService(Intent(app, Warm::class.java), connection, Context.BIND_AUTO_CREATE)
    }

    /** From now on it counts as the process of a project. Call the result once the project is there. */
    fun take(app: Context): () -> Unit {
      val was = held ?: return {}
      held = null
      return { runCatching { app.unbindService(was) } }
    }
  }
}

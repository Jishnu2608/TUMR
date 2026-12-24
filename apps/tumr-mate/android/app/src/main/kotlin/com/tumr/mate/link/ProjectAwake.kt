package com.tumr.mate.link

import android.app.Service
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Binder
import android.os.IBinder

/**
 * Lives in the open project's process and does nothing. Mate's own process, which is in the
 * foreground meanwhile ([MateService]), is bound to it, so Android does not freeze the project
 * behind another app or with the screen off: freezing closes its connections, and live changes stop
 * for good without a word (MATE-097, seen on a phone).
 */
open class ProjectAwake : Service() {
  override fun onBind(intent: Intent): IBinder = Binder()

  companion object {
    private fun service(context: Context, apk: Boolean) =
      Intent().setClassName(context.packageName, (if (apk) ApkAwake::class.java else ProjectAwake::class.java).name)

    /** In the project's process: the service exists as long as the process does. */
    fun create(context: Context, apk: Boolean) {
      context.bindService(service(context, apk), connection(), Context.BIND_AUTO_CREATE)
    }

    /** In Mate's own process. Without `AUTO_CREATE`: it must never start a project's process again. */
    fun hold(context: Context, apk: Boolean): ServiceConnection =
      connection().also { context.bindService(service(context, apk), it, 0) }

    private fun connection() = object : ServiceConnection {
      override fun onServiceConnected(name: ComponentName, service: IBinder) = Unit
      override fun onServiceDisconnected(name: ComponentName) = Unit
    }
  }
}

/** The same for a Kotlin or Java project, whose process is another one. */
class ApkAwake : ProjectAwake()

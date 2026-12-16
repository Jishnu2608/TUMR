package com.tumr.mate.poc

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.util.Log
import androidx.core.content.ContextCompat
import org.json.JSONObject
import java.io.DataInputStream
import java.io.File
import java.security.MessageDigest
import java.security.SecureRandom
import java.security.cert.X509Certificate
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.X509TrustManager
import kotlin.concurrent.thread

/**
 * POC-20: Mate and TUMR over Wi-Fi, after pairing through a QR code.
 *
 * Over USB, Android names the caller and only adb gets in. On Wi-Fi anybody on the network could
 * try, so: the QR code carries the PC's address, a one-time pairing key and the fingerprint of the
 * PC's certificate. Mate connects (the phone opens no port), accepts only that certificate (TLS,
 * pinned), proves the key, and from then on answers the same requests as over USB.
 */
object WifiLink {
  private const val TAG = "MateWifi"
  private var pending: Uri? = null
  private const val LOCAL_NETWORK = "android.permission.ACCESS_LOCAL_NETWORK"

  fun pair(activity: Activity, uri: Uri) {
    // Android 17: a new runtime permission for devices on the local network (AP-7)
    if (Build.VERSION.SDK_INT >= 37 && activity.checkSelfPermission(LOCAL_NETWORK) != PackageManager.PERMISSION_GRANTED) {
      pending = uri
      Log.i(TAG, "asking for the local network")
      activity.requestPermissions(arrayOf(LOCAL_NETWORK), 37)
      return
    }
    connect(uri)
  }

  fun permissionAnswered(granted: Boolean) {
    val uri = pending ?: return
    pending = null
    Log.i(TAG, "local network ${if (granted) "allowed" else "refused"}")
    if (granted) connect(uri)
  }

  private fun connect(uri: Uri) = thread(name = "mate-wifi") {
    val host = uri.getQueryParameter("h")!!
    val port = uri.getQueryParameter("p")!!.toInt()
    val key = uri.getQueryParameter("k")!!
    val pin = uri.getQueryParameter("f")!!.lowercase()
    try {
      val trust = object : X509TrustManager {
        override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) = throw UnsupportedOperationException()
        override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
          val seen = MessageDigest.getInstance("SHA-256").digest(chain[0].encoded).joinToString("") { "%02x".format(it) }
          if (seen != pin) throw java.security.cert.CertificateException("not the PC of the QR code")
        }
        override fun getAcceptedIssuers() = emptyArray<X509Certificate>()
      }
      val tls = SSLContext.getInstance("TLS").apply { init(null, arrayOf(trust), SecureRandom()) }
      (tls.socketFactory.createSocket(host, port) as SSLSocket).use { socket ->
        socket.startHandshake()
        val out = socket.outputStream
        out.write((JSONObject().put("key", key).put("device", Build.MODEL).toString() + "\n").toByteArray())
        val input = DataInputStream(socket.inputStream)
        Log.i(TAG, "paired with ${host.replace(Regex("\\d+$"), "x")}")
        while (true) {
          val line = MateLink.line(input)
          if (line.isEmpty()) break
          val answer = try {
            MateLink.request(JSONObject(line), input)
          } catch (e: Exception) {
            Log.e(TAG, "request failed", e)
            JSONObject().put("error", "failed: $e")
          }
          out.write((answer.toString() + "\n").toByteArray())
        }
        Log.i(TAG, "PC closed the link")
      }
    } catch (e: Exception) {
      Log.e(TAG, "link failed: $e")
    }
  }
}

/** POC-20: a Full build sent over Wi-Fi. Android shows its own install question; the user decides. */
object FullInstall {
  private const val TAG = "MateInstall"
  private const val DONE = "com.tumr.mate.poc.INSTALLED"

  /** What happened to the last install, for TUMR: there is no log over Wi-Fi. */
  @Volatile var last = "none"

  fun start(activity: Activity, apk: File) {
    val app = activity.applicationContext
    last = "started"
    ContextCompat.registerReceiver(app, object : BroadcastReceiver() {
      override fun onReceive(context: Context, intent: Intent) {
        val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, -99)
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
          @Suppress("DEPRECATION")
          val ask = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)!!
          // Android lets only the app in front open this question (POC-20: from the background it was
          // dropped without a word), so Mate's own screen asks, which is in front by now
          activity.runOnUiThread { activity.startActivity(ask) }
          last = "Android asks the user"
          Log.i(TAG, last)
        } else {
          last = "result $status ${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}"
          Log.i(TAG, last)
          context.unregisterReceiver(this)
        }
      }
    }, IntentFilter(DONE), ContextCompat.RECEIVER_NOT_EXPORTED)
    val installer = app.packageManager.packageInstaller
    val id = installer.createSession(PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL))
    installer.openSession(id).use { session ->
      session.openWrite("full.apk", 0, apk.length()).use { out -> apk.inputStream().use { it.copyTo(out) }; session.fsync(out) }
      val sender = PendingIntent.getBroadcast(app, id, Intent(DONE).setPackage(app.packageName), PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
      session.commit(sender.intentSender)
    }
    Log.i(TAG, "session committed")
  }
}

package com.tumr.mate.link

import android.annotation.SuppressLint
import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import com.tumr.mate.MainActivity
import com.tumr.mate.R
import com.tumr.mate.data.Disk
import com.tumr.mate.data.Memory
import com.tumr.mate.data.mateDir
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketTimeoutException
import java.security.MessageDigest
import java.security.SecureRandom
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.X509TrustManager
import kotlin.concurrent.thread

/** What the QR code of a PC says: where it is, whose certificate it has, and a key that works once. */
data class Offer(val name: String, val hosts: List<String>, val port: Int, val key: String, val pin: String) {
  /** The same four digits stand beside the code on the PC (`tumr_mate::wifi::digits`). */
  val digits: String
    get() {
      val hash = MessageDigest.getInstance("SHA-256").digest("$key $pin".toByteArray())
      return "%04d".format((((hash[0].toInt() and 255) shl 16) or ((hash[1].toInt() and 255) shl 8) or (hash[2].toInt() and 255)) % 10000)
    }

  companion object {
    private val HOST = Regex("[0-9a-zA-Z.:-]{1,60}")
    private val HEX = Regex("[0-9a-f]+")

    /** From `tumrmate://pair?h=…&p=…&k=…&f=…&n=…`; null when it is not one of TUMR's. */
    fun from(uri: Uri): Offer? = if (uri.scheme != "tumrmate" || uri.host != "pair") null else of(uri::getQueryParameter)

    internal fun of(part: (String) -> String?): Offer? {
      val hosts = part("h").orEmpty().split(",").filter(HOST::matches).take(8)
      val port = part("p")?.toIntOrNull()?.takeIf { it in 1..65535 }
      val key = part("k").orEmpty()
      val pin = part("f").orEmpty().lowercase()
      if (hosts.isEmpty() || port == null || key.length !in 16..64 || !HEX.matches(key) || pin.length != 64 || !HEX.matches(pin)) return null
      return Offer(part("n").orEmpty().filter { !it.isISOControl() }.take(40).ifEmpty { "PC" }, hosts, port, key, pin)
    }
  }
}

/** A PC this phone is paired with. [secret] is what the PC knows it by. [gone]: the PC has ended it. */
data class Pc(
  val name: String, val hosts: List<String>, val port: Int, val pin: String, val phone: String, val secret: String, val gone: Boolean = false,
) {
  fun toJson(): JSONObject = JSONObject().put("name", name).put("hosts", JSONArray(hosts)).put("port", port).put("pin", pin)
    .put("phone", phone).put("secret", secret).put("gone", gone)

  companion object {
    fun from(o: JSONObject) = Pc(
      o.getString("name"), o.getJSONArray("hosts").let { a -> List(a.length(), a::getString) }, o.getInt("port"),
      o.getString("pin"), o.getString("phone"), o.getString("secret"), o.optBoolean("gone"),
    )
  }
}

/**
 * MATE-158: what a PC says into its network while a phone it knows is missing: `TUMR1 <port> <once>
 * <proof>`. Only a phone that knows its certificate can tell that it is this PC. The address is the
 * sender's. (The other side: `crates/tumr-mate/src/wifi/call.rs`.)
 */
internal fun saysHere(message: String, pin: String): Int? {
  val part = message.trim().split(' ')
  if (part.size != 4 || part[0] != "TUMR1") return null
  val port = part[1].toIntOrNull()?.takeIf { it in 1..65535 } ?: return null
  val hash = MessageDigest.getInstance("SHA-256").digest("tumr-here $pin ${part[1]} ${part[2]}".toByteArray())
  return port.takeIf { hash.take(16).joinToString("") { "%02x".format(it) } == part[3] }
}

enum class WifiState { OFF, CONNECTING, CONNECTED, UNREACHABLE, FORGOTTEN }

/**
 * TMW-10, MATE-101: the link to TUMR without a cable (the other side: `crates/tumr-mate/src/wifi.rs`).
 *
 * This phone only ever calls; it opens nothing for others, except that it hears where its PC is
 * while that is missing ([saysHere]). One connection stays (`control`). When
 * TUMR needs something it says so there, and the phone answers with one more connection per task (a
 * tunnel). Every connection is TLS to the one certificate whose hash stood in the QR code.
 */
object Wifi {
  private const val TAG = "MateWifi"
  private const val DIAL_MS = 4_000
  private const val SILENT_MS = 30_000 // the PC says something every 10 s
  private const val AGAIN_MS = 3_000L
  private const val HERE_PORT = 27_183
  private const val HEAR_MS = 2_000
  private const val MOST_HOSTS = 8
  private const val ALLOW_MS = 120_000L // a person looks for a switch
  const val PERMISSION = "android.permission.ACCESS_LOCAL_NETWORK"

  var state by mutableStateOf(WifiState.OFF)
    private set
  var pc by mutableStateOf<Pc?>(null)
    private set

  /** What the person sees now that has to do with the PC: an offer to confirm. */
  var offer by mutableStateOf<Offer?>(null)

  /** Why pairing did not work, in words, or null. */
  var problem by mutableStateOf<String?>(null)

  private var wanted = false

  /** Where the PC says it is now. */
  @Volatile private var heard: String? = null
  private val news = Semaphore(0)
  @Volatile private var control: Socket? = null
  private val listeners = ConcurrentHashMap<Int, ServerSocket>()

  private fun file(app: Context) = File(app.mateDir, "pc.json")

  /** From Android 17 the person allows it; before, there is no such question. */
  fun needsPermission(app: Context) = Build.VERSION.SDK_INT >= 37 && ContextCompat.checkSelfPermission(app, PERMISSION) != android.content.pm.PackageManager.PERMISSION_GRANTED

  /** Whenever Mate's screen appears: back to the PC it is paired with. */
  @Synchronized
  fun start(app: Context) {
    if (wanted) return again()
    val known = pc ?: runCatching { Pc.from(JSONObject(file(app).readText())) }.getOrNull() ?: return
    pc = known
    if (known.gone) { // MATE-134: calling is of no use, and nobody may be there to say why
      state = WifiState.FORGOTTEN
      return
    }
    if (needsPermission(app)) return
    wanted = true
    thread(name = "mate-wifi") { keep(app, known) }
    thread(name = "mate-hears", isDaemon = true) { hear(app, known) }
  }

  /**
   * MATE-168: Mate's screen is back. Android may have cut its network behind other apps: it calls at
   * once instead of after its pause, and a connection that only looks alive shows it now.
   */
  private fun again() {
    if (state == WifiState.CONNECTED) {
      thread(isDaemon = true) { runCatching { control?.getOutputStream()?.write('\n'.code) } }
      return
    }
    if (state == WifiState.UNREACHABLE) state = WifiState.CONNECTING
    news.release()
  }

  /** Until the next [start]. */
  @Synchronized
  fun stop() {
    wanted = false
    state = WifiState.OFF
    hangUp()
  }

  fun forget(app: Context) {
    val old = pc
    // the PC should know too; when it is not there, it finds out at the next call
    if (old != null) thread { runCatching { dial(old).use { ask(it, hello(old).put("forget", true)) } } }
    stop()
    pc = null
    file(app).delete()
  }

  /** MATE-134: the PC has ended the pairing. Kept, so that Mate still says so after its next start. */
  @Synchronized
  private fun forgotten(app: Context, p: Pc) {
    if (pc != p) return
    wanted = false
    val ended = p.copy(gone = true)
    pc = ended
    state = WifiState.FORGOTTEN
    runCatching { Disk().write(file(app), ended.toJson().toString()) }
  }

  private fun hangUp() {
    control?.let { runCatching { it.close() } }
    control = null
    listeners.values.forEach { runCatching { it.close() } }
    listeners.clear()
  }

  /** Not on the main thread. Returns whether it worked; [problem] says why not. */
  fun pair(app: Context, o: Offer): Boolean {
    problem = null
    stop()
    // also when it did not work: then back to the PC from before
    return try {
      pairNow(app, o)
    } finally {
      start(app)
    }
  }

  private fun pairNow(app: Context, o: Offer): Boolean {
    try {
      dial(Pc(o.name, o.hosts, o.port, o.pin, "", "")).use { s ->
        val answer = ask(s, JSONObject().put("pair", o.key).put("name", phoneName(app)).put("package", app.packageName).put("device", mark(app)))
        if (answer.has("error")) {
          problem = app.getString(if (answer.getString("error") == "expired") R.string.wifi_expired else R.string.wifi_refused)
          return false
        }
        // the address that worked comes first the next time
        val hosts = listOf(s.inetAddress.hostAddress.orEmpty()) + o.hosts
        val new = Pc(answer.optString("name", o.name), hosts.filter { it.isNotEmpty() }.distinct(), o.port, o.pin, answer.getString("phone"), answer.getString("secret"))
        Disk().write(file(app), new.toJson().toString())
        pc = new
      }
    } catch (e: Exception) {
      Log.w(TAG, "pairing failed: $e")
      problem = app.getString(R.string.wifi_unreachable, o.name)
      return false
    }
    return true
  }

  private fun phoneName(app: Context) =
    Settings.Global.getString(app.contentResolver, Settings.Global.DEVICE_NAME)?.takeIf { it.isNotBlank() } ?: "${Build.MANUFACTURER} ${Build.MODEL}"

  /** What TUMR reads from Android over a cable, and an app cannot ask Android's tools for. */
  private fun facts(app: Context): JSONObject {
    val info = app.packageManager.getPackageInfo(app.packageName, android.content.pm.PackageManager.GET_PERMISSIONS)
    return JSONObject().put("activity", MainActivity::class.java.name).put("apk", app.applicationInfo.sourceDir)
      .put("version", info.versionName).put("version_code", info.longVersionCode).put("model", Build.MODEL).put("form", form(app)).put("device", mark(app))
      .put("permissions", JSONArray(info.requestedPermissions.orEmpty().toList()))
  }

  /** Tells this device from another one with the same name. Android gives every app another one, so it
   *  says nothing about the device to anybody else. */
  @SuppressLint("HardwareIds") // only for the PC it is paired with
  internal fun mark(app: Context) = MessageDigest.getInstance("SHA-256")
    .digest("tumr ${Settings.Secure.getString(app.contentResolver, Settings.Secure.ANDROID_ID)}".toByteArray())
    .take(12).joinToString("") { "%02x".format(it) }

  /** MATE-166: the shape TUMR draws it in. A foldable also has the wide screen of a tablet. */
  private fun form(app: Context) = when {
    Build.VERSION.SDK_INT >= 30 && app.packageManager.hasSystemFeature(android.content.pm.PackageManager.FEATURE_SENSOR_HINGE_ANGLE) -> "foldable"
    app.resources.configuration.smallestScreenWidthDp >= 600 -> "tablet"
    else -> "phone"
  }

  private fun hello(p: Pc) = JSONObject().put("phone", p.phone).put("secret", p.secret)

  private fun ask(s: Socket, o: JSONObject): JSONObject {
    s.getOutputStream().write((o.toString() + "\n").toByteArray())
    return JSONObject(MateLink.line(s.getInputStream()))
  }

  /** Connects to the PC, whichever of its addresses answers, and to no other PC. */
  @SuppressLint("CustomX509TrustManager") // stricter than Android's own: one certificate and no other
  private fun dial(p: Pc): SSLSocket {
    val trust = object : X509TrustManager {
      override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) = throw CertificateException()
      override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
        val seen = MessageDigest.getInstance("SHA-256").digest(chain[0].encoded).joinToString("") { "%02x".format(it) }
        if (seen != p.pin) throw CertificateException("not the PC of the QR code")
      }
      override fun getAcceptedIssuers() = emptyArray<X509Certificate>()
    }
    val tls = SSLContext.getInstance("TLS").apply { init(null, arrayOf(trust), SecureRandom()) }
    val found = LinkedBlockingQueue<Result<Socket>>()
    val hosts = (listOfNotNull(heard) + p.hosts).distinct()
    hosts.forEach { host ->
      thread(isDaemon = true) {
        val s = Socket()
        found += runCatching { s.also { it.connect(InetSocketAddress(host, p.port), DIAL_MS) } }.onFailure { s.close() }
      }
    }
    var last: Throwable = IOException("no address")
    for (i in hosts.indices) {
      val raw = (found.poll(DIAL_MS + 1000L, TimeUnit.MILLISECONDS) ?: break).getOrElse { last = it; null } ?: continue
      try {
        raw.tcpNoDelay = true
        raw.soTimeout = SILENT_MS
        val s = tls.socketFactory.createSocket(raw, raw.inetAddress.hostAddress, p.port, true) as SSLSocket
        s.startHandshake()
        // the others are not needed any more
        thread(isDaemon = true) { for (j in i + 1 until hosts.size) found.poll(DIAL_MS + 1000L, TimeUnit.MILLISECONDS)?.getOrNull()?.close() }
        return s
      } catch (e: IOException) {
        raw.close()
        last = e
      }
    }
    throw IOException(last)
  }

  /** The same pairing, whatever addresses it has learned meanwhile. */
  private fun current(p: Pc) = synchronized(this) { wanted && pc?.let { it.phone == p.phone && it.pin == p.pin } == true }

  /** While there is no connection: listens for the PC in whatever network it is now. */
  private fun hear(app: Context, p: Pc) {
    // Android's Wi-Fi drops messages to everybody unless an app says that it wants them
    val lock = runCatching { app.getSystemService(WifiManager::class.java).createMulticastLock("mate") }.getOrNull()
    while (current(p)) {
      if (state == WifiState.CONNECTED) {
        Thread.sleep(AGAIN_MS)
        continue
      }
      try {
        DatagramSocket(null).use { s ->
          s.reuseAddress = true
          s.bind(InetSocketAddress(HERE_PORT))
          s.soTimeout = HEAR_MS
          runCatching { lock?.acquire() }
          val got = DatagramPacket(ByteArray(256), 256)
          while (current(p) && state != WifiState.CONNECTED) {
            got.length = 256
            try {
              s.receive(got)
            } catch (_: SocketTimeoutException) {
              continue
            }
            val from = got.address.hostAddress ?: continue
            if (saysHere(String(got.data, 0, got.length), p.pin) != p.port || heard == from) continue
            Log.i(TAG, "the PC is in another place now")
            heard = from
            news.release()
          }
        }
      } catch (e: Exception) {
        Log.i(TAG, "cannot listen for the PC: $e")
        Thread.sleep(AGAIN_MS * 5)
      } finally {
        runCatching { if (lock?.isHeld == true) lock.release() }
      }
    }
  }

  /** The address that works comes first the next time, also after Mate's next start. */
  @Synchronized
  private fun learned(app: Context, p: Pc, host: String?) {
    if (host == null || p.hosts.firstOrNull() == host || pc?.phone != p.phone) return
    val new = p.copy(hosts = (listOf(host) + p.hosts).distinct().take(MOST_HOSTS))
    pc = new
    runCatching { Disk().write(file(app), new.toJson().toString()) }
  }

  /** Stays connected: calls again when the Wi-Fi was away for a moment, or when the PC says where it is. */
  private fun keep(app: Context, known: Pc) {
    var failed = 0
    var p = known
    fun mine() = current(p)
    while (mine()) {
      if (failed == 0) state = WifiState.CONNECTING
      try {
        dial(p).use { s ->
          val answer = ask(s, hello(p).put("control", true).put("facts", facts(app)))
          if (answer.has("error")) {
            forgotten(app, p)
            return
          }
          if (!mine()) return
          learned(app, p, s.inetAddress.hostAddress)
          p = pc ?: return
          control = s
          failed = 0
          state = WifiState.CONNECTED
          Log.i(TAG, "connected")
          listen(app, p, s)
        }
      } catch (e: Exception) {
        Log.i(TAG, "no connection: $e")
      }
      listeners.values.forEach { runCatching { it.close() } }
      listeners.clear()
      if (!mine()) return
      failed += 1
      if (state == WifiState.CONNECTED) state = WifiState.CONNECTING
      if (failed > 2) state = WifiState.UNREACHABLE
      if (news.tryAcquire(if (failed > 20) AGAIN_MS * 5 else AGAIN_MS, TimeUnit.MILLISECONDS)) news.drainPermits()
    }
  }

  private fun listen(app: Context, p: Pc, s: Socket) {
    val input = s.getInputStream()
    while (true) {
      val line = MateLink.line(input)
      if (line.isEmpty()) { // "still here", and so is this phone; it is empty too when the PC has hung up
        s.getOutputStream().write('\n'.code)
        continue
      }
      val o = JSONObject(line)
      if (o.has("forgotten")) return forgotten(app, p)
      val id = o.getLong("tunnel")
      val service = o.getString("service")
      thread(name = "mate-tunnel", isDaemon = true) {
        runCatching {
          dial(p).use { t ->
            t.getOutputStream().write((hello(p).put("tunnel", id).toString() + "\n").toByteArray())
            serve(app, p, service, t)
          }
        }.onFailure { Log.w(TAG, "$service: $it") }
      }
    }
  }

  private fun serve(app: Context, p: Pc, service: String, t: Socket) {
    val out = t.getOutputStream()
    val rest = service.substringAfter(':')
    when (service.substringBefore(':')) {
      "link" -> MateLink.serve(app, t.getInputStream(), out)
      "shell" -> shell(rest, t)
      "connect" -> connect(rest.toInt(), t)
      "front" -> out.write(front(app).toByteArray())
      "reverse" -> out.write(reverse(p, rest.toInt()).toByteArray())
      "unreverse" -> {
        listeners.remove(rest.toInt())?.close()
        out.write("OKAY".toByteArray())
      }
      "packages" -> out.write(known(app).joinToString("") { "${it.packageName} ${it.applicationInfo?.uid ?: 0}\n" }.toByteArray())
      "resolve" -> if (known(app).any { it.packageName == rest }) screens(app, rest).firstOrNull()?.let { out.write("${it.flattenToString()}\n".toByteArray()) }
      "start" -> {
        val component = ComponentName.unflattenFromString(rest)
        // the list above and nothing else: a project's own app, by its first screen
        val known = component != null && known(app).any { it.packageName == component.packageName } && component in screens(app, component.packageName)
        if (known) app.startActivity(Intent(Intent.ACTION_MAIN).setComponent(component).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        out.write((if (known) "OKAY" else "FAIL").toByteArray())
      }
      "install" -> {
        // Android's pages come in front of Mate now, and Android soon cuts the network of an app
        // behind others unless it says what it is busy with
        MateService.install(app, true)
        try {
          out.write((install(app, t.getInputStream(), rest.toLong()) + "\n").toByteArray())
        } finally {
          MateService.install(app, false)
        }
      }
      else -> out.write("unknown service\n".toByteArray())
    }
  }

  /** Mate itself, what came through it, and the projects' own apps. No other app of the phone is the PC's business. */
  private fun known(app: Context): List<PackageInfo> {
    val own = Memory(app.mateDir).ownApps().map { it.packageName }
    return app.packageManager.getInstalledPackages(0).filter {
      it.packageName == app.packageName || it.packageName in own ||
        runCatching { app.packageManager.getInstallSourceInfo(it.packageName).installingPackageName }.getOrNull() == app.packageName
    }
  }

  /** The first screen of an app; the ones TUMR builds beside Mate have no icon (TMW-04). */
  private fun screens(app: Context, name: String): List<ComponentName> = listOf(Intent.CATEGORY_LAUNCHER, "com.tumr.mate.category.FULL").flatMap { c ->
    app.packageManager.queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(c).setPackage(name), 0)
      .map { ComponentName(it.activityInfo.packageName, it.activityInfo.name) }
  }

  /** With Mate's own rights, which are far fewer than those over a cable: its own log and processes. */
  private fun shell(command: String, t: Socket) {
    val process = ProcessBuilder("sh", "-c", command).redirectErrorStream(true).start()
    process.outputStream.close()
    // TUMR hangs up when it has read enough: `logcat` would go on for ever
    thread(isDaemon = true) {
      runCatching { // also when the connection is gone before this runs (it ended Mate once)
        t.soTimeout = 0
        while (t.getInputStream().read() >= 0) Unit
      }
      process.destroy()
    }
    copy(process.inputStream, t)
  }

  /** MATE-153: a port of this phone itself, as `adb forward` reaches it: Flutter's hot reload talks to the project there. */
  private fun connect(port: Int, t: Socket) {
    Socket().use { near ->
      near.connect(InetSocketAddress(InetAddress.getByName("127.0.0.1"), port), DIAL_MS)
      near.tcpNoDelay = true
      t.soTimeout = 0
      thread(isDaemon = true) {
        runCatching { copy(t.getInputStream(), near) }
        runCatching { near.close() }
      }
      runCatching { copy(near.getInputStream(), t) }
    }
  }

  private fun copy(from: InputStream, to: Socket) {
    val buffer = ByteArray(1 shl 15)
    val out = to.getOutputStream()
    while (true) {
      val n = from.read(buffer)
      if (n < 0) return
      out.write(buffer, 0, n)
    }
  }

  /** Android lets an app open a screen only while one of its own is in front. */
  private fun front(app: Context): String {
    val intent = Intent(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
    app.startActivity(intent)
    val begun = System.currentTimeMillis()
    var called = false
    while (System.currentTimeMillis() < begun + 5000) {
      if (MateLink.inFront()) return "OKAY"
      if (!called && System.currentTimeMillis() > begun + 1000) {
        MateService.call(app, pc?.name.orEmpty())
        called = true
      }
      Thread.sleep(50)
    }
    return "FAIL"
  }

  /**
   * A project's address stays `localhost:<port>`, as over a cable: this phone listens there for its
   * own apps only, and each connection goes on through the PC, which knows the ports it opened.
   */
  private fun reverse(p: Pc, port: Int): String {
    if (listeners.containsKey(port)) return "OKAY"
    val server = try {
      ServerSocket(port, 50, InetAddress.getByName("127.0.0.1"))
    } catch (e: IOException) {
      return "FAIL${e.message}"
    }
    listeners[port] = server
    thread(name = "mate-reverse-$port", isDaemon = true) {
      while (true) {
        val near = runCatching { server.accept() }.getOrNull() ?: break
        thread(isDaemon = true) {
          runCatching {
            near.use {
              near.tcpNoDelay = true
              dial(p).use { far ->
                far.soTimeout = 0
                far.getOutputStream().write((hello(p).put("reverse", port).toString() + "\n").toByteArray())
                val back = thread(isDaemon = true) {
                  runCatching { copy(far.inputStream, near) }
                  runCatching { near.close() }
                }
                runCatching { copy(near.getInputStream(), far) }
                // what the PC still sends belongs to a request that is complete
                if (!near.isClosed) far.shutdownOutput()
                back.join()
              }
            }
          }
        }
      }
    }
    return "OKAY"
  }

  /**
   * MATE-131: Android's question "install this app?" that nobody has answered. It is a window that
   * only a visible screen may open: from the background (its own settings page is in front) Android
   * drops it without a word. So Mate's list opens it, now or as soon as the person is back.
   */
  @Volatile private var question: Intent? = null
  @Volatile private var asker: Activity? = null

  /** Mate's list is in front, or (`null`) not any more. */
  fun inFront(list: Activity?) {
    asker = list
    if (list != null) MateService.answered(list)
    val ask = question ?: return
    // answered or given up meanwhile: Android would show an error for it
    val open = list?.packageManager?.packageInstaller?.getSessionInfo(ask.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1)) ?: return
    if (open.isActive || open.isCommitted) list.startActivity(ask)
  }

  /** A project as its own app. Android asks the person, who can say no. */
  private fun install(app: Context, input: InputStream, size: Long): String {
    if (app.packageManager.canRequestPackageInstalls()) return commit(app, input, size)
    // the first time Android asks whether Mate may install apps at all. The file is taken first:
    // hanging up now would take the answer away too. MATE-131: then Mate waits for the person
    val kept = File(app.cacheDir, "waiting.apk")
    try {
      val came = kept.outputStream().use { out ->
        val buffer = ByteArray(1 shl 16)
        var left = size
        while (left > 0) {
          val n = input.read(buffer, 0, minOf(left, buffer.size.toLong()).toInt())
          if (n < 0) break
          out.write(buffer, 0, n)
          left -= n
        }
        left == 0L
      }
      if (!came) return "Failure [the file did not arrive]"
      app.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.fromParts("package", app.packageName, null)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
      val end = SystemClock.elapsedRealtime() + ALLOW_MS
      while (!app.packageManager.canRequestPackageInstalls()) {
        if (SystemClock.elapsedRealtime() > end) return "Failure [INSTALL_FAILED_USER_RESTRICTED: allow TUMR Mate to install apps on the phone, then try again]"
        Thread.sleep(300)
      }
      return kept.inputStream().use { commit(app, it, size) }
    } finally {
      kept.delete()
    }
  }

  private fun commit(app: Context, input: InputStream, size: Long): String {
    val action = "${app.packageName}.INSTALLED"
    val done = LinkedBlockingQueue<String>()
    val receiver = object : BroadcastReceiver() {
      override fun onReceive(context: Context, intent: Intent) {
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, -99)) {
          PackageInstaller.STATUS_SUCCESS -> done += "Success"
          PackageInstaller.STATUS_PENDING_USER_ACTION -> {
            @Suppress("DEPRECATION")
            val ask = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
            question = ask
            asker?.startActivity(ask)
          }
          else -> done += "Failure [${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE) ?: "INSTALL_FAILED"}]"
        }
      }
    }
    ContextCompat.registerReceiver(app, receiver, IntentFilter(action), ContextCompat.RECEIVER_NOT_EXPORTED)
    try {
      val installer = app.packageManager.packageInstaller
      val id = installer.createSession(PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply { setSize(size) })
      installer.openSession(id).use { session ->
        session.openWrite("app.apk", 0, size).use { out ->
          val buffer = ByteArray(1 shl 16)
          var left = size
          while (left > 0) {
            val n = input.read(buffer, 0, minOf(left, buffer.size.toLong()).toInt())
            if (n < 0) return "Failure [the file did not arrive]".also { session.abandon() }
            out.write(buffer, 0, n)
            left -= n
          }
          session.fsync(out)
        }
        val sender = PendingIntent.getBroadcast(app, id, Intent(action).setPackage(app.packageName), PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        session.commit(sender.intentSender)
      }
      return done.poll(5, TimeUnit.MINUTES) ?: "Failure [nobody answered on the phone]"
    } finally {
      question = null
      app.unregisterReceiver(receiver)
    }
  }
}

package com.tumr.mate.poc

import android.app.Activity
import android.app.AlertDialog
import android.app.ActivityManager
import android.app.Service
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.ServiceConnection
import android.net.LocalServerSocket
import android.net.LocalSocket
import android.net.LocalSocketAddress
import android.os.Binder
import android.os.Build
import android.os.IBinder
import android.util.Log
import android.webkit.WebView
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONObject
import java.io.DataInputStream
import java.io.File
import java.io.InputStream
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.zip.ZipInputStream
import kotlin.concurrent.thread

/** Lives in Mate's own process and does nothing: being bound to it keeps that process awake. */
class MateService : Service() {
  override fun onBind(intent: Intent): IBinder = Binder()
}

/**
 * POC-13: how TUMR hands a project to Mate.
 *
 * A socket inside the phone that the PC reaches with `adb forward`. Three locks: Android names the
 * caller, and only adb itself is let in (no app on the phone can be it); each transfer needs a token
 * that works once; the file must have the announced hash, checked before anything is loaded.
 * One request per connection: a line of JSON, then the file.
 */
object MateLink {
  private const val TAG = "MateLink"
  // one per Mate app, so that a standard and a custom Mate can be on one phone (POC-17)
  private val NAME get() = activity!!.packageName + ".link"
  private const val CLOSE = "com.tumr.mate.poc.CLOSE"
  private const val RELOAD = "com.tumr.mate.poc.RELOAD"
  private const val LIMIT = "com.tumr.mate.poc.LIMIT"
  private val ADB = setOf(0, 2000) // root (some emulators) and shell
  private var token: String? = null
  private var activity: Activity? = null
  private var started = false

  fun start(activity: Activity) {
    this.activity = activity
    if (started) return
    started = true
    thread(name = "mate-link") {
      val server = LocalServerSocket(NAME)
      Log.i(TAG, "listening")
      while (true) server.accept().use { socket ->
        val answer = try {
          handle(socket)
        } catch (e: Exception) {
          Log.e(TAG, "request failed", e)
          error("failed: $e")
        }
        Log.i(TAG, "answer ${answer.optString("error", "ok")}")
        runCatching { socket.outputStream.write((answer.toString() + "\n").toByteArray()) }
      }
    }
    if (activity.intent.getBooleanExtra("knock", false)) knock()
  }

  /** Test: what another app gets. This connection carries an app's identity, not adb's. */
  private fun knock() = thread {
    Thread.sleep(1000)
    val answer = runCatching {
      LocalSocket().use {
        it.connect(LocalSocketAddress(NAME))
        it.outputStream.write("{\"cmd\":\"hello\"}\n".toByteArray())
        it.inputStream.bufferedReader().readLine()
      }
    }
    Log.i(TAG, "an app asked: $answer")
  }

  private val connection = object : ServiceConnection {
    override fun onServiceConnected(name: ComponentName, service: IBinder) = Unit
    override fun onServiceDisconnected(name: ComponentName) = Unit
  }

  private fun error(text: String) = JSONObject().put("error", text)

  private fun handle(socket: LocalSocket): JSONObject {
    if (socket.peerCredentials.uid !in ADB) return error("refused: not TUMR")
    val input = DataInputStream(socket.inputStream)
    return request(JSONObject(line(input)), input)
  }

  /** One request, from adb (above) or from a paired PC over Wi-Fi (POC-20, [WifiLink]). */
  internal fun request(request: JSONObject, input: InputStream): JSONObject {
    val app = activity!!.applicationContext
    when (request.getString("cmd")) {
      "hello" -> {
        token = ByteArray(16).also { SecureRandom().nextBytes(it) }.joinToString("") { "%02x".format(it) }
        return JSONObject().put("token", token).put("android", Build.VERSION.SDK_INT)
          .put("flutter", app.assets.open("flutter_assets/sdk_hash").use { it.readBytes().decodeToString() })
          .put("modules", runCatching { JSONObject(app.assets.open("native-modules.json").use { it.readBytes().decodeToString() }) }.getOrNull())
      }
      "status" -> return JSONObject().put("install", FullInstall.last)
      "reload" -> app.sendBroadcast(Intent(RELOAD).setPackage(app.packageName))
      "close" -> closeProject(app)
      "limit" -> {
        // the open project shows the card itself; if its process is gone, Mate does
        val text = request.getString("text")
        if (projectRuns(app)) app.sendBroadcast(Intent(LIMIT).setPackage(app.packageName).putExtra("text", text))
        else activity!!.let { it.runOnUiThread { offerFull(it, text) } }
      }
      "open", "full" -> {
        val expected = token
        token = null
        if (expected == null || request.optString("token") != expected) return error("refused: wrong token")
        if (request.getString("cmd") == "full") FullBuilds.save(app, request.getJSONObject("project")) else open(app, request, input)?.let { return it }
      }
      "install" -> {
        // POC-20: a Full build without a cable; Android asks the user, Mate cannot install alone
        val expected = token
        token = null
        if (expected == null || request.optString("token") != expected) return error("refused: wrong token")
        val apk = receive(app, request, input, "full.apk") ?: return error("refused: the file is not the one TUMR announced")
        closeProject(app) // Mate has to be in front, or Android does not show its question
        activity!!.startActivity(Intent(activity, activity!!.javaClass).addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT))
        Thread.sleep(800)
        FullInstall.start(activity!!, apk)
      }
      else -> return error("unknown command")
    }
    return JSONObject().put("ok", true)
  }

  /** Receives a file of the announced size and hash, read-only; null if the hash differs. */
  private fun receive(app: Context, request: JSONObject, input: InputStream, name: String): File? {
    val part = File(app.mateDir, "received/$name")
    part.parentFile!!.mkdirs()
    part.delete()
    val digest = MessageDigest.getInstance("SHA-256")
    part.outputStream().use {
      val buffer = ByteArray(1 shl 16)
      var left = request.getLong("size")
      while (left > 0) {
        val n = input.read(buffer, 0, minOf(left, buffer.size.toLong()).toInt())
        if (n < 0) break
        digest.update(buffer, 0, n)
        it.write(buffer, 0, n)
        left -= n
      }
    }
    return if (digest.digest().joinToString("") { "%02x".format(it) } == request.getString("sha256")) part else null.also { part.delete() }
  }

  internal fun line(input: InputStream): String {
    val bytes = ArrayList<Byte>()
    while (bytes.size < 10_000) {
      val b = input.read()
      if (b < 0 || b == '\n'.code) break
      bytes.add(b.toByte())
    }
    return bytes.toByteArray().decodeToString()
  }

  private fun open(app: Context, request: JSONObject, input: InputStream): JSONObject? {
    val o = request.getJSONObject("project")
    val id = o.getString("id")
    require(id.matches(Regex("[a-z0-9-]{1,60}"))) { "bad id" }
    val folder = File(app.mateDir, "received/$id")
    val size = request.optLong("size")
    val part = File(app.mateDir, "received/$id.part")
    if (size > 0) {
      part.parentFile!!.mkdirs()
      part.delete()
      part.createNewFile()
      val digest = MessageDigest.getInstance("SHA-256")
      val out = part.outputStream()
      part.setReadOnly() // Android 14 and newer load only read-only code; set before writing
      out.use {
        val buffer = ByteArray(1 shl 16)
        var left = size
        while (left > 0) {
          val n = input.read(buffer, 0, minOf(left, buffer.size.toLong()).toInt())
          if (n < 0) break
          digest.update(buffer, 0, n)
          it.write(buffer, 0, n)
          left -= n
        }
      }
      if (digest.digest().joinToString("") { "%02x".format(it) } != request.getString("sha256")) {
        part.delete()
        return error("refused: the file is not the one TUMR announced")
      }
    }
    closeProject(app)
    if (size > 0) {
      folder.deleteRecursively()
      folder.mkdirs()
      if (o.getString("framework") == "dart") unzip(part, File(folder, "assets/flutter_assets")) else part.renameTo(File(folder, "app.apk"))
      part.delete()
    }
    folder.mkdirs()
    File(folder, "project.json").writeText(JSONArray().put(o).toString())
    val project = ProjectRegistry(app).load().first { it.id == id }
    val activity = activity!!
    if (projectRuns(app)) return error("the open project did not end; its data is not touched")
    DataFolders(app).apply { killAfter = request.optInt("test_kill_after", -1) }.change(id)
    when (project.framework) {
      "web" -> WebProcess.open(activity, project, ownData = true)
      "rn" -> RnActivity.open(activity, project, RnMode.LIVE)
      "dart" -> {
        if (!(app as MateApplication).flutter.fits(project)) return error("refused: built with another Flutter version")
        FlutterProjectActivity.open(activity, project, RnMode.PROCESS)
      }
      "apk" -> HostedApk.start(activity, project, File(folder, "app.apk"))
      else -> return error("unknown framework")
    }
    // Android drops the request without an error when Mate is not in front: do not claim success
    if (!until(8000) { projectRuns(app) }) return error("Android did not open the project: is Mate in front?")
    return null
  }

  private fun unzip(zip: File, to: File) = ZipInputStream(zip.inputStream().buffered()).use { input ->
    val root = to.canonicalPath + File.separator
    while (true) {
      val entry = input.nextEntry ?: break
      val file = File(to, entry.name)
      require(file.canonicalPath.startsWith(root)) { "path outside the project" }
      if (entry.isDirectory) continue
      file.parentFile!!.mkdirs()
      file.outputStream().use { input.copyTo(it) }
      file.setReadOnly()
    }
  }

  /**
   * Asks the open project to finish, and waits until its process is gone. Asks again and again, because
   * a project that is still starting does not listen yet; ends its process if it never answers.
   */
  private fun closeProject(app: Context) {
    var asked = 0L
    val closed = until(6000) {
      if (System.currentTimeMillis() - asked > 400) {
        asked = System.currentTimeMillis()
        app.sendBroadcast(Intent(CLOSE).setPackage(app.packageName))
      }
      !projectRuns(app)
    }
    if (closed) return
    Log.w(TAG, "the project did not close by itself: ending its process")
    projectProcesses(app).forEach { android.os.Process.killProcess(it.pid) }
    until(2000) { !projectRuns(app) }
  }

  private fun projectRuns(app: Context) = projectProcesses(app).isNotEmpty()

  private fun projectProcesses(app: Context) = app.getSystemService(ActivityManager::class.java).runningAppProcesses.orEmpty()
    .filter { it.uid == app.applicationInfo.uid && ":" in it.processName }

  private fun until(ms: Int, test: () -> Boolean): Boolean {
    val end = System.currentTimeMillis() + ms
    while (!test()) {
      if (System.currentTimeMillis() > end) return false
      Thread.sleep(30)
    }
    return true
  }

  /** POC-16: the card. TUMR noticed the limit in the log and wrote the text; here the user chooses. */
  private fun offerFull(screen: Activity, text: String) {
    AlertDialog.Builder(screen).setTitle("Not available in Preview").setMessage(text)
      .setPositiveButton("Open Full") { _, _ -> Log.i(TAG, "choice full") }
      .setNegativeButton("Stay in Preview") { _, _ -> Log.i(TAG, "choice stay") }
      .show()
  }

  /**
   * A WebView data folder for this project's process. Without it two processes with a web page crash,
   * and projects see each other's web storage. Must run before anything in the process uses a WebView.
   */
  fun ownWebData(id: String) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) runCatching { WebView.setDataDirectorySuffix(id) }.onFailure { Log.w(TAG, "web data folder: $it") }
  }

  /** Every project screen obeys TUMR's close and reload. */
  fun obey(screen: Activity, reload: () -> Unit = {}) {
    val receiver = object : BroadcastReceiver() {
      override fun onReceive(context: Context, intent: Intent) = when (intent.action) {
        CLOSE -> screen.finish()
        LIMIT -> offerFull(screen, intent.getStringExtra("text")!!)
        else -> reload()
      }
    }
    val filter = IntentFilter(CLOSE).apply { addAction(RELOAD); addAction(LIMIT) }
    ContextCompat.registerReceiver(screen, receiver, filter, ContextCompat.RECEIVER_NOT_EXPORTED)
    // Android freezes Mate's own process about 10 s after a project's process takes the screen
    // (measured), and TUMR gets no answer any more. A bound service makes both count as in use.
    val service = Intent().setClassName(screen.packageName, MateService::class.java.name)
    screen.applicationContext.bindService(service, connection, Context.BIND_AUTO_CREATE)
  }
}

package com.tumr.mate.link

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.LocalServerSocket
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.lifecycle.Lifecycle
import com.tumr.mate.R
import com.tumr.mate.MainActivity
import com.tumr.mate.MateApplication
import com.tumr.mate.data.Engine
import com.tumr.mate.data.Memory
import com.tumr.mate.data.OwnApp
import com.tumr.mate.data.Project
import com.tumr.mate.data.Projects
import com.tumr.mate.data.mateDir
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.lang.ref.WeakReference
import java.security.MessageDigest
import java.util.zip.ZipException
import java.util.zip.ZipInputStream
import kotlin.concurrent.thread

/**
 * How TUMR hands a project to Mate (the other side: `crates/tumr-mate/src/link.rs`).
 *
 * A socket inside the phone, `<package>.link`, that the PC reaches through adb. Three locks: Android
 * names the caller, and only adb itself is let in (no app on the phone can be it); each transfer
 * needs a token that works once; the file must have the announced hash, checked before anything is
 * loaded. One request per connection: a line of JSON, then the file, then a line of JSON back.
 * `limit`, `full` and `forget` are for the card at a limit, the list of own apps and "Forget project".
 * `events` stays open instead and sends a line per event ([Events]); an empty line means "still here".
 */
object MateLink {
  private const val TAG = "MateLink"
  private const val PROTOCOL = 1
  private const val LONGEST_LINE = 1_000_000 // an Expo app config can be long
  private const val REQUEST_MS = 30_000
  private const val STILL_HERE_MS = 15_000L
  private const val SCREEN_MS = 5_000L
  private const val NO_SCREEN = "Mate's screen is not open"
  private const val WRONG_TOKEN = "refused: wrong token"
  private val ADB = setOf(0, 2000) // root (some emulators) and shell

  @Volatile private var token: String? = null
  @Volatile private var screen = WeakReference<Activity>(null)
  private var listening = false
  private val turn = Any()

  /** Called whenever Mate's own screen appears: projects are opened from it. */
  fun start(activity: Activity) {
    screen = WeakReference(activity)
    listen(activity.applicationContext)
  }

  /** Answers TUMR from now on. Also without a screen: Android can restart Mate for its service alone. */
  @Synchronized
  fun listen(app: Context) {
    if (listening) return
    listening = true
    Projects(app).folders.recover()
    thread(name = "mate-link") {
      val server = LocalServerSocket(app.packageName + ".link")
      Log.i(TAG, "listening")
      while (true) {
        val socket = server.accept()
        // `events` stays open, and one slow request must not hold up the next
        thread(name = "mate-link-request", isDaemon = true) {
          socket.use {
            it.soTimeout = REQUEST_MS
            if (it.peerCredentials.uid in ADB) serve(app, it.inputStream, it.outputStream) else answer(it.outputStream, error("refused: not TUMR"))
          }
        }
      }
    }
  }

  /** One request of TUMR: over the socket above, or through [Wifi] from the PC this phone is paired with. */
  internal fun serve(app: Context, input: InputStream, output: OutputStream) {
    val answer = try {
      handle(app, input, output)
    } catch (e: IllegalArgumentException) { // such as a project id that would leave Mate's folder
      error("refused: ${e.message}")
    } catch (e: Exception) { // a broken request must not end the link
      Log.e(TAG, "request failed", e)
      error("failed: ${e.message ?: e.javaClass.simpleName}")
    }
    if (answer != null) answer(output, answer)
  }

  private fun answer(output: OutputStream, answer: JSONObject) {
    Log.i(TAG, "answer ${answer.optString("error", "ok")}")
    runCatching { output.write((answer.toString() + "\n").toByteArray()) }
  }

  private fun error(text: String) = JSONObject().put("error", text)

  /** Whether the request has the token of the last `hello`, which works once. */
  private fun spend(request: JSONObject): Boolean {
    val expected = synchronized(this) { token.also { token = null } }
    return expected != null && request.optString("token") == expected
  }

  private fun changed() = Handler(Looper.getMainLooper()).post { Running.changes += 1 }

  private fun handle(app: Context, input: InputStream, output: OutputStream): JSONObject? {
    val request = JSONObject(line(input))
    when (request.getString("cmd")) {
      "hello" -> return hello(app, request.optInt("protocol", PROTOCOL))
      // MATE-168: over the cable: which of the paired devices this is
      "who" -> return JSONObject().put("ok", true).put("device", Wifi.mark(app))
      "events" -> {
        // MATE-140: this TUMR also starts a project that a person taps
        if (request.optBoolean("starts")) AskPc.whileListening { events(request, output) } else events(request, output)
        return null
      }
      "starting" -> AskPc.answer(app, request.getString("project"), request.optString("error"))
      // MATE-170: names and icons as TUMR has them now, for the projects that are here
      "looks" -> {
        val all = request.getJSONArray("projects")
        val projects = Projects(app)
        synchronized(turn) {
          for (i in 0 until all.length()) all.getJSONObject(i).let { projects.look(it.getString("id"), it.getString("name"), it.optString("icon")) }
        }
        changed()
      }
      // MATE-172: TUMR asks to remove Mate; Android asks the person here, and only they decide
      "leave" -> {
        val screen = screen(app) ?: return error(NO_SCREEN)
        screen.startActivity(Intent(Intent.ACTION_DELETE, android.net.Uri.fromParts("package", app.packageName, null)))
      }
      "reload" -> OpenProject.reload(app)
      "close" -> OpenProject.close(app)
      "limit" -> {
        val card = Limits.met(app, request.getString("project"), request.getString("limit"), request.getString("text"))
        return JSONObject().put("ok", true).put("card", card)
      }
      "full" -> {
        if (!spend(request)) return error(WRONG_TOKEN)
        val apps = request.getJSONArray("apps")
        Memory(app.mateDir).setOwnApps((0 until apps.length()).map { OwnApp.from(apps.getJSONObject(it)) })
        if (!request.isNull("started")) OpenProject.usedAsOwnApp(app, request.getString("started"))
        Running.building = null
        if (!request.isNull("failed")) Running.failure = app.getString(R.string.own_failed, request.getString("failed"))
        changed()
      }
      "forget" -> {
        if (!spend(request)) return error(WRONG_TOKEN)
        val id = request.getString("project")
        val project = Projects(app).find(id) ?: return JSONObject().put("ok", true).put("known", false)
        synchronized(turn) { OpenProject.forget(app, project) }
        changed()
      }
      "open" -> {
        if (!spend(request)) return error(WRONG_TOKEN)
        synchronized(turn) { open(app, request, input) }?.let { return error(it) }
      }
      else -> return error("unknown command")
    }
    return JSONObject().put("ok", true)
  }

  private fun hello(app: Context, theirs: Int): JSONObject {
    fun asset(name: String) = app.assets.open(name).use { it.readBytes().decodeToString() }
    val answer = JSONObject().put("protocol", PROTOCOL)
      .put("mate", app.packageManager.getPackageInfo(app.packageName, 0).versionName)
    // TUMR says which of the two is too old; without a token it cannot go on
    if (theirs != PROTOCOL) return answer
    val next = randomHex(16)
    token = next
    return answer.put("token", next).put("android", Build.VERSION.SDK_INT)
      .put("flutter", asset("flutter_assets/sdk_hash")).put("modules", JSONObject(asset("native-modules.json")))
      .put("files", JSONObject(Projects(app).hashes()))
  }

  /** Sends what happens to the open project until TUMR hangs up. */
  private fun events(request: JSONObject, out: OutputStream) {
    val events = Running.events
    var seen = when {
      !request.has("since") -> events.last
      request.optString("run") == events.run -> request.getLong("since")
      else -> 0 // Mate was started again: its numbers too
    }
    fun send(o: JSONObject) = out.write((o.toString() + "\n").toByteArray())
    try {
      send(JSONObject().put("ok", true).put("run", events.run).put("seq", seen).put("open", Running.project ?: JSONObject.NULL))
      while (true) {
        val new = events.after(seen, STILL_HERE_MS)
        if (new.isEmpty()) out.write('\n'.code)
        for (e in new) {
          send(JSONObject().put("seq", e.seq).put("at", e.at).put("event", e.kind.wire).put("project", e.project).put("text", e.text))
          seen = e.seq
        }
      }
    } catch (_: IOException) { // TUMR hung up
    }
  }

  /** Returns why the project did not open, or null. */
  private fun open(app: Context, request: JSONObject, input: InputStream): String? {
    val project = Project.from(request.getJSONObject("project"))
    val projects = Projects(app)
    if (request.optLong("size") > 0 || !project.needsFile) {
      // the new version is complete and checked before it takes the old one's place
      val folder = projects.folders.prepare(project.id)
      val problem = try {
        if (project.needsFile) arrive(app, project, folder, request, input) else null
      } catch (e: Exception) {
        projects.folders.discard(project.id)
        throw e
      }
      if (problem != null) {
        projects.folders.discard(project.id)
        return problem
      }
      projects.describe(folder, project)
      projects.picture(folder, request.getJSONObject("project").optString("icon"))
      if (project.needsFile) projects.remember(folder, request.getString("sha256"))
      projects.configure(folder, request.getJSONObject("project").optString("config"))
      // while the open project is still in front: without it Android lets Mate open nothing
      if (screen(app) == null) {
        projects.folders.discard(project.id)
        return NO_SCREEN
      }
      OpenProject.close(app) // the old files may be in use
      projects.folders.commit(project.id)
    } else {
      // TUMR sent the file before
      if (projects.find(project.id) == null) return "refused: this project needs its file"
      projects.describe(projects.folder(project.id), project)
      projects.picture(projects.folder(project.id), request.getJSONObject("project").optString("icon"))
    }
    val activity = screen(app) ?: return NO_SCREEN
    return OpenProject.open(activity, project)
  }

  /** Receives and checks the project's file in [folder]; returns what is wrong with it, or null. */
  private fun arrive(app: Context, project: Project, folder: File, request: JSONObject, input: InputStream): String? {
    val part = receive(File(folder, "app.apk"), request, input) ?: return "refused: the file is not the one TUMR announced"
    if (project.engine == Engine.APK) {
      return if (app.packageManager.getPackageArchiveInfo(part.path, 0) == null) "the file is no Android app" else null
    }
    val assets = File(folder, if (project.demo) Project.DEMO else "assets/flutter_assets")
    val refused = try {
      unzip(part, assets)
    } catch (e: ZipException) { // Android 14 and newer find such a path themselves
      if ("path" in e.message.orEmpty()) e.message else throw e
    }
    part.delete()
    return when {
      refused != null -> "refused: a path outside the project ($refused)"
      project.demo -> if (File(assets, project.entry).isFile) null else "the file is no demo: it has no ${project.entry}"
      !File(assets, "kernel_blob.bin").isFile -> "the file is no Flutter project: it has no kernel_blob.bin"
      // before it takes the place of a version that opens
      !engines(app).fits(File(assets, "kernel_blob.bin")) -> engines(app).refusal()
      else -> null
    }
  }

  private fun engines(app: Context) = (app as MateApplication).flutterEngines

  /** Whether Mate's own screen is the one the person sees. */
  internal fun inFront() = (screen.get() as? MainActivity)?.lifecycle?.currentState?.isAtLeast(Lifecycle.State.STARTED) == true

  /** Mate's own screen. When Android has ended it, it takes the place of the open project, which closes. */
  private fun screen(app: Context): Activity? {
    val end = System.currentTimeMillis() + SCREEN_MS
    var asked = false
    while (true) {
      screen.get()?.takeIf { !it.isDestroyed && !it.isFinishing }?.let { return it }
      if (!asked) {
        asked = true
        app.startActivity(Intent(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP))
      }
      if (System.currentTimeMillis() > end) return null
      Thread.sleep(50)
    }
  }

  /** Receives the file of the announced size, read-only; null if its hash differs. */
  private fun receive(part: File, request: JSONObject, input: InputStream): File? {
    part.createNewFile()
    val digest = MessageDigest.getInstance("SHA-256")
    val out = part.outputStream()
    part.setReadOnly() // Android 14 and newer load only read-only code; set before writing
    out.use {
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
    val hash = digest.digest().joinToString("") { "%02x".format(it) }
    return if (hash == request.getString("sha256")) part else null.also { part.delete() }
  }

  internal fun line(input: InputStream): String {
    val bytes = java.io.ByteArrayOutputStream()
    while (true) {
      val b = input.read()
      if (b < 0 || b == '\n'.code) break
      require(bytes.size() < LONGEST_LINE) { "the request is too long" }
      bytes.write(b)
    }
    return bytes.toByteArray().decodeToString()
  }

  /** Unpacks a project's files; returns the first entry that points outside [to], and stops there. */
  internal fun unzip(zip: File, to: File): String? = ZipInputStream(zip.inputStream().buffered()).use { input ->
    val root = to.canonicalPath + File.separator
    while (true) {
      val entry = input.nextEntry ?: break
      val file = File(to, entry.name)
      if (!file.canonicalPath.startsWith(root)) return entry.name
      if (entry.isDirectory) continue
      file.parentFile!!.mkdirs()
      file.outputStream().use { input.copyTo(it) }
      file.setReadOnly()
    }
    null
  }
}

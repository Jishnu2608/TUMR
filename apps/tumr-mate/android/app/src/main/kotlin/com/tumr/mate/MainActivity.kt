package com.tumr.mate

import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.lifecycle.Lifecycle
import com.tumr.mate.data.Entry
import com.tumr.mate.data.Memory
import com.tumr.mate.data.OwnApp
import com.tumr.mate.data.Project
import com.tumr.mate.data.Projects
import com.tumr.mate.data.Way
import com.tumr.mate.data.mateDir
import com.tumr.mate.link.AskPc
import com.tumr.mate.link.Choice
import com.tumr.mate.link.Limit
import com.tumr.mate.link.Limits
import com.tumr.mate.link.MateLink
import com.tumr.mate.link.MateService
import com.tumr.mate.link.Offer
import com.tumr.mate.link.OpenProject
import com.tumr.mate.link.Running
import com.tumr.mate.link.Wifi
import com.tumr.mate.link.WifiState
import com.tumr.mate.ui.AboutScreen
import com.tumr.mate.ui.HomeActions
import com.tumr.mate.ui.HomeScreen
import com.tumr.mate.ui.MateTheme
import kotlin.concurrent.thread

class MainActivity : ComponentActivity() {
  private var list by mutableStateOf<List<Entry>>(emptyList())
  private var broken by mutableStateOf<List<String>>(emptyList())
  private var busy by mutableStateOf(false)
  private val memory by lazy { Memory(mateDir) }

  /** The own apps a person wants removed; Android asks about each. */
  private val removing = ArrayDeque<OwnApp>()
  private val androidAsked = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { answer ->
    val app = removing.removeFirstOrNull()
    if (app != null && answer.resultCode == RESULT_OK) memory.removed(app.id)
    refresh()
    removeNext()
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    // Mate's icon or its notification while a project is open: Android lays a second list over the
    // project when TUMR had started Mate. The project is what the person wants back (MATE-116).
    if (!isTaskRoot && intent.action == Intent.ACTION_MAIN && intent.hasCategory(Intent.CATEGORY_LAUNCHER)) return finish()
    offered()
    enableEdgeToEdge()
    setContent {
      MateTheme {
        var about by rememberSaveable { mutableStateOf(false) }
        if (about) {
          AboutScreen { about = false }
        } else {
          HomeScreen(list, broken, busy, actions, onAbout = { about = true })
        }
        // a crash is more important than the notices
        LaunchedEffect(Running.crash, Running.limit, Wifi.offer) {
          if (Running.crash != null || Running.limit != null || Wifi.offer != null) about = false
        }
        LaunchedEffect(Running.changes) { refresh() }
      }
    }
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    offered()
  }

  /** The link behind TUMR's second QR code. The person sees which PC it is, and decides. */
  private fun offered() {
    val uri = intent?.takeIf { it.action == Intent.ACTION_VIEW }?.data ?: return
    intentFromHistory = intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
    intent = Intent() // once, not again when the screen is turned
    if (seen(uri)) return // nor when Android opens Mate again from the recent apps, with the link of then
    val offer = Offer.from(uri)
    if (offer == null) Wifi.problem = getString(R.string.wifi_refused) else Wifi.offer = offer
  }

  private val localNetwork = registerForActivityResult(ActivityResultContracts.RequestPermission()) { yes ->
    val offer = pairing
    pairing = null
    when {
      !yes -> Wifi.problem = getString(R.string.wifi_permission)
      offer != null -> pair(offer)
      else -> Wifi.start(applicationContext)
    }
  }
  private var intentFromHistory = false

  /** A code works once, so its link counts once. */
  private fun seen(uri: Uri): Boolean {
    val kept = getSharedPreferences("links", MODE_PRIVATE)
    val now = uri.toString().hashCode()
    if (intentFromHistory && kept.getInt("last", 0) == now) return true
    kept.edit().putInt("last", now).apply()
    return false
  }

  private val mayNotify = registerForActivityResult(ActivityResultContracts.RequestPermission()) {}
  private var pairing: Offer? = null

  private fun pair(offer: Offer) {
    if (Wifi.needsPermission(this)) {
      pairing = offer
      return localNetwork.launch(Wifi.PERMISSION)
    }
    work {
      // asked once, when it makes sense: TUMR calls when Mate is behind another app
      if (Wifi.pair(applicationContext, offer) && Build.VERSION.SDK_INT >= 33) runOnUiThread { mayNotify.launch(android.Manifest.permission.POST_NOTIFICATIONS) }
    }
  }

  override fun onStart() {
    super.onStart()
    MateLink.start(this)
    Wifi.start(applicationContext)
  }

  override fun onStop() {
    super.onStop()
    if (Running.opening == null) thread { OpenProject.cool(applicationContext) }
  }

  // not in onStart: a project that crashes at once comes and goes before Android stops this screen
  override fun onPause() {
    super.onPause()
    Wifi.inFront(null)
    // still in front for Android, which allows this only then
    Wifi.pc?.takeIf { Wifi.state == WifiState.CONNECTED || Wifi.state == WifiState.CONNECTING }?.let { MateService.link(applicationContext, it.name) }
  }

  override fun onResume() {
    super.onResume()
    Wifi.inFront(this)
    MateService.link(applicationContext, null)
    refresh()
    // the last project's process may be ending, and the first picture of this screen comes first
    thread(name = "mate-warm") {
      do {
        Thread.sleep(WARM_MS)
      } while (lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) && Running.opening == null && !OpenProject.warm(applicationContext))
    }
  }

  private val actions = object : HomeActions {
    override fun open(entry: Entry, way: Way) = if (way == Way.OWN) openOwn(entry) else entry.project?.let(::open) ?: Unit

    override fun forget(project: Project) = this@MainActivity.forget(project)

    override fun remove(apps: List<OwnApp>) {
      removing.clear()
      removing += apps
      removeNext()
    }

    override fun chosen(limit: Limit, choice: Choice) {
      Running.limit = null
      Limits.chosen(applicationContext, limit.id, limit.limit, choice)
    }

    override fun sideBySide(entry: Entry) = this@MainActivity.sideBySide(entry)

    override fun pair(offer: Offer) {
      Wifi.offer = null
      this@MainActivity.pair(offer)
    }

    override fun connect(on: Boolean) = when {
      !on -> Wifi.stop()
      Wifi.needsPermission(this@MainActivity) -> localNetwork.launch(Wifi.PERMISSION)
      else -> {
        Wifi.stop()
        Wifi.start(applicationContext)
      }
    }

    override fun forgetPc() = Wifi.forget(applicationContext)

    override fun read() {
      Running.crash = null
    }
  }

  private fun refresh() {
    val all = Projects(this).all()
    broken = all.broken
    list = Entry.all(all.projects, memory.ownApps(), memory::way)
  }

  private fun openOwn(entry: Entry) {
    val app = entry.own ?: return
    try {
      startActivity(Intent(Intent.ACTION_MAIN).setComponent(ComponentName(app.packageName, app.activity)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
      OpenProject.usedAsOwnApp(this, app.id)
      Running.failure = null
    } catch (_: ActivityNotFoundException) { // removed in Android's settings
      memory.removed(app.id)
      Running.failure = getString(R.string.own_gone, app.name)
    }
    refresh()
  }

  /** MATE-050: the project in Mate, and its own app in the other half of the screen. */
  private fun sideBySide(entry: Entry) {
    val (app, project) = (entry.own ?: return) to (entry.project ?: return)
    work {
      if (OpenProject.open(this, project) != null) return@work
      val beside = Intent(OpenProject.BESIDE).setPackage(packageName)
        .putExtra(OpenProject.BESIDE, ComponentName(app.packageName, app.activity))
      sendBroadcast(beside)
    }
  }

  private fun removeNext() {
    val app = removing.firstOrNull() ?: return
    @Suppress("DEPRECATION") // the one that says whether the person agreed
    val ask = Intent(Intent.ACTION_UNINSTALL_PACKAGE, Uri.fromParts("package", app.packageName, null))
    androidAsked.launch(ask.putExtra(Intent.EXTRA_RETURN_RESULT, true))
  }

  private fun open(project: Project) = work {
    when {
      !AskPc.concerns(project) -> OpenProject.open(this, project)
      AskPc.start(applicationContext, project) -> Unit
      AskPc.serves(project) -> OpenProject.open(this, project)
      else -> AskPc.missing(applicationContext, project)
    }
  }

  private fun forget(project: Project) = work { OpenProject.forget(applicationContext, project) }

  private companion object {
    const val WARM_MS = 400L
  }

  /** One thing at a time, and never on the main thread. */
  private fun work(what: () -> Unit) {
    busy = true
    thread(name = "mate-work") {
      try {
        what()
      } catch (e: Exception) { // a damaged project must not take Mate down
        Log.e("Mate", "it failed", e)
        Running.failure = e.message ?: e.javaClass.simpleName
      }
      runOnUiThread {
        busy = false
        refresh()
      }
    }
  }
}

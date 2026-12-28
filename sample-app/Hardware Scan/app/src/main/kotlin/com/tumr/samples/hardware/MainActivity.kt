package com.tumr.samples.hardware

import android.app.ActivityManager
import android.content.pm.PackageManager
import android.graphics.Color
import android.hardware.Sensor
import android.hardware.SensorManager
import android.hardware.camera2.CameraManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** What to type in the typing test: a capital, a space, digits and signs. */
const val PHRASE = "Hello 42, ok?"

/** A test that never answers must not hold up the others. */
private const val LONGEST_MS = 40_000L

/**
 * Hardware Scan (USB-502): a terminal with one key per capability. Each test uses the real Android
 * API on the real phone, asks for its permission when it needs it (denying is a valid path) and
 * ends with one structured log line (tag `TumrHw`, see [reportLine]).
 */
class MainActivity : ComponentActivity() {
    val tests = allTests()
    val console = Console()
    val lamps = mutableStateMapOf<String, Lamp>()
    var typed by mutableStateOf("")
        private set

    /** The test that runs now, or waits for a permission. One at a time. */
    var current by mutableStateOf<HwTest?>(null)
        private set
    var scanTotal by mutableIntStateOf(0)
        private set
    var scanDone by mutableIntStateOf(0)
        private set
    val scanning get() = scanTotal > 0

    private val queue = ArrayDeque<HwTest>()
    private val scanResults = mutableListOf<String>()
    private val names = tests.associate { commandName(it.key) to it.id }
    private val main = Handler(Looper.getMainLooper())
    private var round = 0

    private val ask = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { res ->
        val t = current ?: return@registerForActivityResult
        if (res.isEmpty()) return@registerForActivityResult finish(t, "cancelled", "the permission question was closed")
        val granted = res.filterValues { it }.keys
        val ok = if (t.anyPermission) granted.isNotEmpty() else granted.size == res.size
        if (ok) {
            start(t)
        } else {
            val denied = res.filterValues { !it }.keys
            // no rationale after a refusal = Android will not show the prompt again
            val permanent = denied.any { !shouldShowRequestPermissionRationale(it) }
            val names = denied.joinToString { it.substringAfterLast('.') }
            finish(
                t,
                "denied",
                "permission refused: $names" +
                    if (permanent) " (Android will not ask again: allow it in the app's settings)" else "",
            )
        }
    }

    private fun finish(t: HwTest, result: String, detail: String) {
        if (current !== t) return // it answered after its time was up
        round++
        current = null
        reportLine(t.id, result, detail)
        lamps[t.id] = lampFor(result)
        console.print("$result: $detail", inkFor(result))
        if (scanning) {
            scanDone++
            scanResults += result
            main.postDelayed(::next, 250)
        }
    }

    private fun start(t: HwTest) {
        val mine = ++round
        // the fingerprint question ends by itself, whenever the person is ready
        if (t.id != "biometric") {
            main.postDelayed({ if (round == mine) finish(t, "failed", "no answer within 40 s") }, LONGEST_MS)
        }
        try {
            t.run(this) { r, d -> finish(t, r, d) }
        } catch (e: SecurityException) {
            finish(t, "denied", "Android refused: ${e.message}")
        } catch (e: Exception) {
            finish(t, "failed", "${e.javaClass.simpleName}: ${e.message}")
        }
    }

    private fun begin(t: HwTest) {
        current = t
        lamps[t.id] = Lamp.Running
        console.print("> ${commandName(t.key)}", Ink.Command)
        console.print(t.label, Ink.Dim)
        val missing = t.permissions.filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
        val enough = if (t.anyPermission) missing.size < t.permissions.size else missing.isEmpty()
        if (t.permissions.isEmpty() || enough) start(t) else ask.launch(missing.toTypedArray())
    }

    fun runTest(t: HwTest) {
        val busy = current
        when {
            busy != null -> console.print("wait: ${busy.key} is still running", Ink.Attention)
            scanning -> console.print("wait: the scan is still running", Ink.Attention)
            else -> begin(t)
        }
    }

    /** Every test that needs nobody's hands, one after the other. */
    fun scan() {
        if (scanning || current != null) return
        queue += tests.filter { !it.waits }
        queue.forEach { lamps[it.id] = Lamp.Off }
        scanResults.clear()
        scanDone = 0
        scanTotal = queue.size
        console.print("> scan all", Ink.Command)
        next()
    }

    fun stopScan() {
        if (!scanning) return
        queue.clear()
        console.print("stopping after this test", Ink.Attention)
        if (current == null) next()
    }

    private fun next() {
        if (!scanning || current != null) return
        queue.removeFirstOrNull()?.let { return begin(it) }
        val end = if (scanDone < scanTotal) "stopped after $scanDone of $scanTotal" else "finished"
        console.print("scan $end: ${summary(scanResults)}", Ink.Command)
        console.print("on their own keys: ${tests.filter { it.waits }.joinToString { it.key }}", Ink.Dim)
        scanTotal = 0
    }

    /** The typing test: only whether the phrase arrived is logged, never what was typed. */
    fun type(text: String) {
        val before = typed
        typed = text
        if (text == PHRASE && before != PHRASE) {
            reportLine("typing", "ok", "the phrase arrived")
            console.print("ok: typed correctly", Ink.Ok)
        }
    }

    fun enter() {
        val text = typed
        typed = ""
        if (text == PHRASE) return
        when (val c = parse(text, names)) {
            null -> {}
            Command.Scan -> scan()
            Command.Stop -> stopScan()
            Command.Clear -> console.clear()
            Command.Help -> {
                console.print("> help", Ink.Command)
                console.print("scan, stop, clear, help")
                console.print("or one test: ${names.keys.joinToString()}")
                console.print("typing test: $PHRASE", Ink.Dim)
            }
            is Command.Test -> runTest(tests.first { it.id == c.id })
            is Command.Unknown -> console.print("unknown: ${c.word}. Type help", Ink.Attention)
        }
    }

    /** What the device says about itself; on the screen only, never in the log. */
    private fun greet() {
        val mem = ActivityManager.MemoryInfo().also { getSystemService(ActivityManager::class.java).getMemoryInfo(it) }
        val sensors = getSystemService(SensorManager::class.java).getSensorList(Sensor.TYPE_ALL).size
        val cameras = runCatching { getSystemService(CameraManager::class.java).cameraIdList.size }.getOrDefault(0)
        fun row(name: String, value: String) = console.print(name.padEnd(9) + value)
        row("device", Build.MODEL)
        row("system", "Android ${Build.VERSION.RELEASE}, API ${Build.VERSION.SDK_INT}")
        row("cpu", "${Runtime.getRuntime().availableProcessors()} cores, ${Build.SUPPORTED_ABIS.firstOrNull()}")
        row("memory", "%.1f GB".format(mem.totalMem / 1e9))
        row("found", "$cameras cameras, $sensors sensors")
        console.print("Nothing is saved or sent. Photos, recordings, places and IDs stay out of the log.", Ink.Dim)
        console.print("ready: press a key, or type help", Ink.Ok)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        resultsDir = filesDir
        logLevelProbe()
        intent.getIntExtra("flood_seconds", 0).takeIf { it in 1..900 }?.let { logFlood(it) }
        val light = SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT)
        enableEdgeToEdge(light, light)
        greet()
        setContent { Panel(this) }
    }

    override fun onDestroy() {
        main.removeCallbacksAndMessages(null)
        super.onDestroy()
    }
}

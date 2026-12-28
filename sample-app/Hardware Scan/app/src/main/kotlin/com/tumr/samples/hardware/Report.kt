package com.tumr.samples.hardware

import android.util.Log
import java.io.File

/** The log tag of the results. */
const val TAG = "TumrHw"

/**
 * Results file in the app's private storage, also written because some phones keep only
 * seconds of log (the OnePlus 15's 256 KiB buffer lasts about 10 s). TUMR reads it with
 * `run-as com.tumr.samples.hardware cat files/tumr-hw-results.jsonl` (debug builds only).
 */
const val RESULTS_FILE = "tumr-hw-results.jsonl"

/** Set by the activity so results also go to [RESULTS_FILE]. */
var resultsDir: File? = null

/**
 * One structured result line per test, e.g.
 * `TumrHw: {"test":"camera_rear_photo","result":"ok","detail":"photo 81234 bytes, not saved"}`.
 *
 * Results: `ok`, `denied` (permission refused), `unavailable` (no such hardware), `off` (switched
 * off by the user), `cancelled`, `failed` (the hardware answered with an error), `started`.
 * Nothing personal is logged: no images, recordings, coordinates, device addresses, tag IDs or
 * biometric data.
 */
fun reportLine(test: String, result: String, detail: String): String {
    fun esc(s: String) = s.replace("\\", "\\\\").replace("\"", "\\\"")
    val line = "{\"test\":\"${esc(test)}\",\"result\":\"${esc(result)}\",\"detail\":\"${esc(detail)}\"}"
    if (result == "ok" || result == "started") Log.i(TAG, line) else Log.w(TAG, line)
    resultsDir?.let { dir ->
        runCatching { File(dir, RESULTS_FILE).appendText("{\"at_ms\":${System.currentTimeMillis()},${line.drop(1)}\n") }
    }
    return line
}

/**
 * USB-502-Q1: one line per log level at start-up, so TUMR can tell which levels of an app's own
 * log lines reach the log (USB-502-Q1: all of them did). Nothing personal in them.
 */
fun logLevelProbe() {
    Log.v(TAG, "level-probe V")
    Log.d(TAG, "level-probe D")
    Log.i(TAG, "level-probe I")
    Log.w(TAG, "level-probe W")
    Log.e(TAG, "level-probe E")
    System.out.println("TumrHw level-probe stdout")
    Log.i(TAG, "{\"test\":\"level_probe\",\"result\":\"ok\",\"detail\":\"json shape\"}")
    Log.i(TAG, "level-probe json-free with ok: result")
    Log.i(TAG, "level-probe long " + "x".repeat(300))
}

/**
 * USB-507: a log flood for TUMR's memory test. Started only by
 * `am start -n com.tumr.samples.hardware/.MainActivity --ei flood_seconds 600`; writes about
 * [rate] lines a second for [seconds] and reports how many it wrote. Never started by a button.
 */
fun logFlood(seconds: Int, rate: Int = 10_000) {
    Thread {
        reportLine("log_flood", "started", "$rate lines/s for $seconds s")
        val start = System.nanoTime()
        var n = 0L
        val batch = 100
        while (true) {
            val elapsed = (System.nanoTime() - start) / 1_000_000_000.0
            if (elapsed >= seconds) break
            val due = (elapsed * rate).toLong()
            if (n >= due) {
                Thread.sleep(2)
                continue
            }
            repeat(batch) {
                Log.i(TAG, "flood line $n of the USB-507 memory test, padding to a typical log line length")
                n++
            }
        }
        val secs = (System.nanoTime() - start) / 1_000_000_000.0
        reportLine("log_flood", "ok", "wrote $n lines in ${"%.0f".format(secs)} s (${"%.0f".format(n / secs)} lines/s)")
    }.start()
}

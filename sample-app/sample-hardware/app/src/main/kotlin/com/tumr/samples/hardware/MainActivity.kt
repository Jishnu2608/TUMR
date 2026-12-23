package com.tumr.samples.hardware

import android.content.pm.PackageManager
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/** What to type in the typing test: a capital, a space, digits and signs. */
private const val PHRASE = "Hello 42, ok?"

/**
 * TUMR's hardware test app (USB-502): one button per capability. Each test uses the real Android
 * API on the real phone, asks for its permission when it needs it (denying is a valid path) and
 * ends with one structured log line (tag `TumrHw`, see [reportLine]).
 */
class MainActivity : ComponentActivity() {
    private val tests = allTests()
    private val results = mutableStateMapOf<String, String>()
    private var pending: HwTest? = null
    private var typed by mutableStateOf("")

    private val ask = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { res ->
        val t = pending ?: return@registerForActivityResult
        pending = null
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
        reportLine(t.id, result, detail)
        results[t.id] = "$result: $detail"
    }

    private fun start(t: HwTest) {
        results[t.id] = "running…"
        try {
            t.run(this) { r, d -> finish(t, r, d) }
        } catch (e: SecurityException) {
            finish(t, "denied", "Android refused: ${e.message}")
        } catch (e: Exception) {
            finish(t, "failed", "${e.javaClass.simpleName}: ${e.message}")
        }
    }

    /** The typing test: only whether the phrase arrived is logged, never what was typed. */
    private fun type(text: String) {
        val before = typed
        typed = text
        if (text == PHRASE && before != PHRASE) reportLine("typing", "ok", "the phrase arrived")
    }

    private fun runTest(t: HwTest) {
        val missing = t.permissions.filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
        val enough = if (t.anyPermission) missing.size < t.permissions.size else missing.isEmpty()
        if (t.permissions.isEmpty() || enough) {
            start(t)
        } else {
            pending = t
            ask.launch(missing.toTypedArray())
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        resultsDir = filesDir
        logLevelProbe()
        intent.getIntExtra("flood_seconds", 0).takeIf { it in 1..900 }?.let { logFlood(it) }
        setContent {
            MaterialTheme {
                Surface(Modifier.fillMaxSize()) {
                    Column(
                        Modifier.safeDrawingPadding().padding(16.dp).verticalScroll(rememberScrollState()),
                    ) {
                        Text("TUMR hardware tests", style = MaterialTheme.typography.headlineSmall)
                        Text(
                            "Each test uses this phone's real hardware. Nothing is saved or sent: " +
                                "photos, recordings, places and IDs stay out of the log.",
                            style = MaterialTheme.typography.bodySmall,
                        )
                        Spacer(Modifier.height(12.dp))
                        OutlinedTextField(
                            value = typed,
                            onValueChange = ::type,
                            label = { Text("Type: $PHRASE") },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                        if (typed.isNotEmpty()) {
                            Text(
                                if (typed == PHRASE) "ok: typed correctly" else "${typed.length} characters so far",
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                        Spacer(Modifier.height(12.dp))
                        for (t in tests) {
                            Button(onClick = { runTest(t) }, modifier = Modifier.fillMaxWidth()) { Text(t.label) }
                            results[t.id]?.let {
                                Text(it, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(bottom = 8.dp))
                            }
                        }
                    }
                }
            }
        }
    }
}

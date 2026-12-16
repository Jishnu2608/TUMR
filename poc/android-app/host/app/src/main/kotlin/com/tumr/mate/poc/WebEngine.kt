package com.tumr.mate.poc

import android.annotation.SuppressLint
import android.util.Log
import android.webkit.ConsoleMessage
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.AndroidView

private const val TAG = "MateWeb"

/** POC-02: one web project in a WebView. A crash of the page's renderer must not take Mate down. */
@Composable
fun WebProject(project: Project, reload: Int = 0, onClose: () -> Unit) {
  var status by remember(project.id) { mutableStateOf("Loading") }
  var view by remember(project.id) { mutableStateOf<WebView?>(null) }
  LaunchedEffect(reload) { if (reload > 0) view?.reload() }
  Column(Modifier.fillMaxSize().safeDrawingPadding()) {
    Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
      TextButton(onClick = onClose) { Text("Close project") }
      TextButton(onClick = { view?.reload() }) { Text("Reload") }
      TextButton(onClick = { view?.loadUrl("chrome://crash") }) { Text("Kill page") }
    }
    Text("Web: $status")
    if (status != "Crashed") {
      AndroidView(
        factory = { context -> createWebView(context, project) { status = it }.also { view = it } },
        onRelease = { it.destroy() },
        modifier = Modifier.weight(1f).fillMaxWidth(),
      )
    }
  }
}

@SuppressLint("SetJavaScriptEnabled")
private fun createWebView(context: android.content.Context, project: Project, onStatus: (String) -> Unit) =
  WebView(context).apply {
    settings.javaScriptEnabled = true
    settings.domStorageEnabled = true
    webChromeClient = object : WebChromeClient() {
      override fun onConsoleMessage(m: ConsoleMessage): Boolean {
        val line = "${project.id}: ${m.message()} (${m.sourceId()}:${m.lineNumber()})"
        if (m.messageLevel() == ConsoleMessage.MessageLevel.ERROR) Log.e(TAG, line) else Log.i(TAG, line)
        // TB-09: also Android's own console line (tag `chromium`), which TUMR reads for every app
        return false
      }
    }
    webViewClient = object : WebViewClient() {
      override fun onPageFinished(v: WebView, url: String) = onStatus("Loaded")

      override fun onReceivedError(v: WebView, request: WebResourceRequest, error: WebResourceError) {
        Log.e(TAG, "${project.id}: ${error.description} (${request.url})")
      }

      override fun onRenderProcessGone(v: WebView, detail: RenderProcessGoneDetail): Boolean {
        Log.e(TAG, "${project.id}: page process gone, crashed=${detail.didCrash()}")
        onStatus("Crashed")
        return true
      }
    }
    loadUrl(project.url)
  }

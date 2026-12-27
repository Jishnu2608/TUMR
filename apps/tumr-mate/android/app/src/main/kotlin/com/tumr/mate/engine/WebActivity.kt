package com.tumr.mate.engine

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.os.Bundle
import android.os.SystemClock
import android.util.Log
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceError
import android.webkit.MimeTypeMap
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.ComponentActivity
import androidx.activity.addCallback
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import com.tumr.mate.R
import com.tumr.mate.data.Project
import com.tumr.mate.data.Projects
import com.tumr.mate.data.mateDir
import com.tumr.mate.link.OpenProject
import com.tumr.mate.link.Report
import java.io.File

/** The file of a demo in [root] for [path]. A page without a file is one the project's router makes: it gets [entry]. */
internal fun demoPlace(root: File, path: String, entry: String): File? {
  val home = root.canonicalFile
  val asked = File(home, path.trimStart('/')).canonicalFile
  return when {
    asked != home && !asked.path.startsWith(home.path + File.separator) -> null
    asked.isFile -> asked
    File(asked, "index.html").isFile -> File(asked, "index.html")
    '.' in asked.name -> null
    else -> File(home, entry)
  }?.takeIf(File::isFile)
}

private fun demoFile(folder: File, path: String, entry: String): WebResourceResponse {
  val file = demoPlace(File(folder, Project.DEMO), path, entry)
    ?: return WebResourceResponse("text/plain", "utf-8", 404, "Not Found", emptyMap(), "Not found".byteInputStream())
  val type = when (file.extension) {
    "js", "mjs" -> "text/javascript"
    "wasm" -> "application/wasm"
    "json", "map" -> "application/json"
    "webmanifest" -> "application/manifest+json"
    else -> MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()) ?: "application/octet-stream"
  }
  return WebResourceResponse(type, if (type.startsWith("text") || type.endsWith("json")) "utf-8" else null, file.inputStream())
}

/** A web project from its dev server. A crash of the page's renderer closes the project, not Mate. */
class WebActivity : ComponentActivity() {
  private lateinit var page: WebView
  private var failed = false
  private var closed = false
  private var loading: Loading? = null

  @SuppressLint("SetJavaScriptEnabled") // a web project is JavaScript
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val project = Projects(this).find(OpenProject.idIn(intent)) ?: return finish()
    OpenProject.ownWebData(project.id)
    val asks = WebAsks(this, project)
    val begun = SystemClock.elapsedRealtime()
    page = WebView(this).apply {
      settings.javaScriptEnabled = true
      settings.domStorageEnabled = true
      webChromeClient = asks
      webViewClient = object : WebViewClient() {
        // a demo's own files, at an address of its own; everything else from the internet as usual
        override fun shouldInterceptRequest(v: WebView, request: WebResourceRequest) =
          if (project.demo && request.url.host == DEMO) demoFile(Projects(this@WebActivity).folder(project.id), request.url.path.orEmpty(), project.entry) else null

        override fun onReceivedError(v: WebView, request: WebResourceRequest, error: WebResourceError) {
          Log.e(TAG, "${project.id}: ${error.description} (${request.url})")
          if (!request.isForMainFrame) return
          failed = true
          if (!project.demo && "${request.url}".startsWith(project.url.trimEnd('/'))) {
            val cover = loading ?: Loading(this@WebActivity, project.name).also { loading = it }
            cover.failed(getString(R.string.web_silent, project.name)) { v.loadUrl(project.url) }
          } else {
            loading?.done()
            loading = null
          }
          Report.error("the page did not load: ${error.description} (${request.url})")
        }

        override fun onPageStarted(v: WebView, url: String, favicon: Bitmap?) {
          failed = false
        }

        override fun onPageCommitVisible(v: WebView, url: String) {
          if (failed) return
          loading?.let {
            it.done()
            Log.i(TAG, "${project.id}: the first page after ${SystemClock.elapsedRealtime() - begun} ms")
          }
          loading = null
          Report.drawn()
        }

        override fun onRenderProcessGone(v: WebView, detail: RenderProcessGoneDetail): Boolean {
          Log.e(TAG, "${project.id}: page process gone, crashed=${detail.didCrash()}")
          Report.failure(mateDir, "the page's process ended" + if (detail.didCrash()) " with a crash" else ": Android needed the memory")
          finish()
          return true
        }
      }
    }
    setContentView(page)
    loading = Loading(this, project.name) // a dev server makes its first page only now (MATE-072)
    ViewCompat.setOnApplyWindowInsetsListener(page) { v, insets ->
      val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime())
      v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
      WindowInsetsCompat.CONSUMED
    }
    onBackPressedDispatcher.addCallback(this) { if (page.canGoBack()) page.goBack() else finish() }
    OpenProject.obey(this, project.id, lastWords = ::closePage) { page.reload() }
    page.loadUrl(if (project.demo) "https://$DEMO/" else project.url)
  }

  /** Without a page the web view stores what the page has saved, instead of up to 5 s later. */
  private fun closePage() {
    if (closed || !::page.isInitialized) return
    closed = true
    CookieManager.getInstance().flush()
    (page.parent as? ViewGroup)?.removeView(page)
    page.destroy()
  }

  override fun onDestroy() {
    closePage()
    super.onDestroy()
    OpenProject.ended(this)
  }

  private companion object {
    const val TAG = "MateWeb"
    const val DEMO = "demo.localhost"
  }
}

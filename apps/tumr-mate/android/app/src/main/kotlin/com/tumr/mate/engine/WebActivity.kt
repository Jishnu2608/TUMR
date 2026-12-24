package com.tumr.mate.engine

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.os.Bundle
import android.util.Log
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.ComponentActivity
import androidx.activity.addCallback
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import com.tumr.mate.data.Projects
import com.tumr.mate.data.mateDir
import com.tumr.mate.link.OpenProject
import com.tumr.mate.link.Report

/** A web project from its dev server. A crash of the page's renderer closes the project, not Mate. */
class WebActivity : ComponentActivity() {
  private lateinit var page: WebView
  private var failed = false

  @SuppressLint("SetJavaScriptEnabled") // a web project is JavaScript
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val project = Projects(this).find(OpenProject.idIn(intent)) ?: return finish()
    OpenProject.ownWebData(project.id)
    page = WebView(this).apply {
      settings.javaScriptEnabled = true
      settings.domStorageEnabled = true
      webChromeClient = WebChromeClient() // Android writes the console to the log, where TUMR reads it
      webViewClient = object : WebViewClient() {
        override fun onReceivedError(v: WebView, request: WebResourceRequest, error: WebResourceError) {
          Log.e(TAG, "${project.id}: ${error.description} (${request.url})")
          if (!request.isForMainFrame) return
          failed = true
          Report.error("the page did not load: ${error.description} (${request.url})")
        }

        override fun onPageStarted(v: WebView, url: String, favicon: Bitmap?) {
          failed = false
        }

        override fun onPageCommitVisible(v: WebView, url: String) {
          if (!failed) Report.drawn()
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
    ViewCompat.setOnApplyWindowInsetsListener(page) { v, insets ->
      val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime())
      v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
      WindowInsetsCompat.CONSUMED
    }
    onBackPressedDispatcher.addCallback(this) { if (page.canGoBack()) page.goBack() else finish() }
    OpenProject.obey(this, project.id) { page.reload() }
    page.loadUrl(project.url)
  }

  override fun onDestroy() {
    super.onDestroy()
    OpenProject.ended(this)
  }

  private companion object {
    const val TAG = "MateWeb"
  }
}

package com.tumr.mate.engine

import android.app.Activity
import android.content.res.Configuration
import android.graphics.Color
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import androidx.core.view.WindowCompat
import com.tumr.mate.R

/** What a project's screen shows until its code has arrived, instead of nothing (MATE-104). */
class Loading(private val screen: Activity, name: String) {
  private val later = Handler(Looper.getMainLooper())
  private val dark = screen.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
  private val ink = if (dark) Color.rgb(242, 240, 234) else Color.rgb(32, 37, 43)
  private val text = TextView(screen).apply {
    text = screen.getString(R.string.loading, name)
    textSize = 16f
    gravity = Gravity.CENTER
    setTextColor(ink)
  }
  private val view = LinearLayout(screen).apply {
    val d = resources.displayMetrics.density
    orientation = LinearLayout.VERTICAL
    gravity = Gravity.CENTER
    setPadding((32 * d).toInt(), 0, (32 * d).toInt(), 0)
    setBackgroundColor(if (dark) Color.rgb(32, 37, 43) else Color.rgb(242, 240, 234))
    addView(ProgressBar(screen), LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { bottomMargin = (20 * d).toInt() })
    addView(text)
  }

  init {
    screen.addContentView(view, ViewGroup.LayoutParams(MATCH_PARENT, MATCH_PARENT))
    // readable on this background; the project sets its own later
    WindowCompat.getInsetsController(screen.window, view).isAppearanceLightStatusBars = !dark
    later.postDelayed({
      text.append("\n\n")
      text.append(screen.getText(R.string.loading_long))
    }, LONG_MS)
  }

  /** MATE-128: nothing answers there. Says so in Mate's own words, over the browser's error page. */
  fun failed(message: String, again: () -> Unit) {
    later.removeCallbacksAndMessages(null)
    view.removeAllViews()
    text.text = message
    view.addView(text)
    view.addView(Button(screen).apply {
      setText(R.string.try_again)
      setOnClickListener { again() }
    }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = (20 * screen.resources.displayMetrics.density).toInt() })
  }

  /** The project draws now. */
  fun done() {
    later.removeCallbacksAndMessages(null)
    view.post { (view.parent as? ViewGroup)?.removeView(view) }
  }

  private companion object {
    const val LONG_MS = 15_000L
  }
}

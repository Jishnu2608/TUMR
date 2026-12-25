package com.tumr.mate.link

import android.annotation.SuppressLint
import android.app.Activity
import android.app.Dialog
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.tumr.mate.R
import com.tumr.mate.data.Memory
import com.tumr.mate.data.Projects
import com.tumr.mate.data.mateDir

/** Something the project [id] tried that does not work inside Mate; [limit] is its name in TUMR's rules. */
data class Limit(val id: String, val name: String, val limit: String, val text: String)

/** What a person can do at a limit; [wire] goes to TUMR in a `choice` event. */
enum class Choice(val wire: String) { OWN_APP("full"), STAY("stay") }

/**
 * TUMR has seen in Android's log that the open project met a limit (TMW-09). The project's own
 * screen shows a card; when the project has ended because of it, Mate's screen does. Once "Stay" was
 * chosen, the same limit of the same project is not shown again.
 */
object Limits {
  const val ACTION = "com.tumr.mate.LIMIT"
  private const val PROJECT = "id"
  private const val LIMIT = "limit"
  private val TEXTS = listOf("title", "text", "more", "own", "stay")

  /** Shows the card, and says where: `shown` over the project, `ended`: on Mate's screen, or why not. */
  fun met(app: Context, id: String, limit: String, text: String): String {
    if (Memory(app.mateDir).stayed(id, limit)) return "stayed"
    if (Running.opening != null) return "opening" // TUMR asks again
    val name = Projects(app).find(id)?.name ?: id
    if (Running.project == id) {
      // the texts go along: in the process of a hosted Kotlin or Java app the resources are the app's
      val texts = listOf(R.string.limit_title, null, R.string.limit_more, R.string.limit_own, R.string.limit_stay)
      val intent = Intent(ACTION).setPackage(app.packageName).putExtra(PROJECT, id).putExtra(LIMIT, limit)
      TEXTS.zip(texts).forEach { (key, res) -> intent.putExtra(key, res?.let(app::getString) ?: text) }
      app.sendBroadcast(intent)
    } else if (Running.project != null) {
      return "other"
    } else {
      Running.limit = Limit(id, name, limit, text)
      return "ended"
    }
    return "shown"
  }

  /** In Mate's own process: remembers the choice and tells TUMR. */
  fun chosen(app: Context, id: String, limit: String, choice: Choice) {
    if (choice == Choice.STAY) {
      Memory(app.mateDir).stay(id, limit)
    } else {
      Running.failure = null
      Running.building = Projects(app).find(id)?.name ?: id
    }
    Running.events.add(EventKind.CHOICE, id, "${choice.wire} $limit")
  }

  /**
   * In the project's process: a card at the bottom of its [screen]. It is a window of its own, as
   * React Native covers the whole screen with its error page. The project beside it stays usable.
   */
  @SuppressLint("SetTextI18n")
  fun show(screen: Activity, intent: Intent) {
    val limit = intent.getStringExtra(LIMIT) ?: return
    val (title, text, more, own, stay) = TEXTS.map { intent.getStringExtra(it).orEmpty() }
    if (screen.isFinishing || !shown.add(limit)) return
    val dialog = Dialog(screen, android.R.style.Theme_DeviceDefault_Dialog_NoActionBar)
    val d = screen.resources.displayMetrics.density
    fun dp(n: Int) = (n * d).toInt()
    val dark = screen.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
    val ink = if (dark) Color.rgb(242, 240, 234) else Color.rgb(32, 37, 43)
    val quiet = if (dark) Color.rgb(182, 187, 192) else Color.rgb(98, 105, 112)
    val signal = if (dark) Color.rgb(157, 174, 247) else Color.rgb(66, 99, 235)
    fun words(s: String, size: Float, colour: Int) = TextView(screen).apply {
      setText(s)
      textSize = size
      setTextColor(colour)
      setPadding(0, 0, 0, dp(8))
    }
    val card = LinearLayout(screen)
    fun choice(s: String, what: Choice) = Button(screen, null, android.R.attr.borderlessButtonStyle).apply {
      setText(s)
      isAllCaps = false
      textSize = 16f
      minHeight = dp(48)
      setTextColor(signal)
      setPadding(dp(12), 0, dp(12), 0)
      setOnClickListener {
        dialog.dismiss()
        Report.chose(limit, what)
      }
    }
    card.apply {
      orientation = LinearLayout.VERTICAL
      setPadding(dp(20), dp(18), dp(20), dp(8))
      elevation = dp(12).toFloat()
      background = GradientDrawable().apply {
        setColor(if (dark) Color.rgb(44, 51, 59) else Color.WHITE)
        cornerRadius = dp(14).toFloat()
        setStroke(dp(1), if (dark) Color.rgb(65, 71, 78) else Color.rgb(216, 213, 204))
      }
      accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
      addView(words(title, 18f, ink).apply { isAccessibilityHeading = true })
      addView(words(text, 16f, ink))
      addView(words(more, 14f, quiet))
      val buttons = LinearLayout(screen).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.START
        addView(choice(own, Choice.OWN_APP))
        addView(choice(stay, Choice.STAY))
      }
      addView(buttons)
    }
    // long texts and large type: the card scrolls and never fills the screen
    val highest = screen.resources.displayMetrics.heightPixels * 3 / 4
    val scroll = object : ScrollView(screen) {
      override fun onMeasure(w: Int, h: Int) = super.onMeasure(w, MeasureSpec.makeMeasureSpec(highest, MeasureSpec.AT_MOST))
    }
    scroll.isVerticalScrollBarEnabled = false
    scroll.clipToPadding = false
    scroll.setPadding(dp(12), dp(12), dp(12), dp(12))
    scroll.addView(card)
    dialog.setContentView(scroll)
    // for screen readers only: a window title would hide from TUMR that this is Mate (TB-21)
    scroll.accessibilityPaneTitle = title
    dialog.setCanceledOnTouchOutside(false)
    dialog.setOnDismissListener { shown.remove(limit) }
    dialog.window?.apply {
      setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
      setGravity(Gravity.BOTTOM)
      setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
      clearFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND)
      addFlags(WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL)
    }
    dialog.show()
  }

  /** The limits whose card is on the screen now. */
  private val shown = mutableSetOf<String>()
}

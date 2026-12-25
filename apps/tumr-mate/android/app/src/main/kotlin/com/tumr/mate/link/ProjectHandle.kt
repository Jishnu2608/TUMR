package com.tumr.mate.link

import android.annotation.SuppressLint
import android.app.Activity
import android.app.NotificationManager
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import android.os.Build
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.PopupMenu
import com.tumr.mate.R
import com.tumr.mate.data.mateDir
import java.io.File
import kotlin.math.abs

/**
 * Reload and close, without covering the project (MATE-065). Mate's notification has both; only
 * while Android does not show Mate's notifications, this small grip sits at the edge of the
 * project's screen. It can be moved anywhere along both edges and stays there.
 */
@SuppressLint("ViewConstructor")
class ProjectHandle private constructor(private val screen: Activity) : View(screen) {
  private val density = resources.displayMetrics.density
  private val slop = ViewConfiguration.get(screen).scaledTouchSlop
  private val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.argb(150, 32, 37, 43) }
  private val dot = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.argb(230, 242, 240, 234) }
  private var touched = 0f to 0f
  private var from = 0f to 0f
  private var moved = false

  init {
    contentDescription = screen.getString(R.string.handle)
    setOnClickListener { menu() }
  }

  override fun onDraw(canvas: Canvas) {
    // at the edge: the outer half of the pill is outside
    val w = 12 * density
    val left = if (atLeft()) -w else width - w
    canvas.drawRoundRect(left, 0f, left + 2 * w, height.toFloat(), w, w, fill)
    val x = if (atLeft()) w * 0.45f else width - w * 0.45f
    for (i in -1..1) canvas.drawCircle(x, height / 2f + i * 8 * density, 1.7f * density, dot)
  }

  /** Android's own back gesture starts at the same edge. */
  override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
    super.onLayout(changed, left, top, right, bottom)
    systemGestureExclusionRects = listOf(Rect(0, 0, width, height))
  }

  private fun parentView() = parent as View

  private fun atLeft() = parent != null && x + width / 2f < parentView().width / 2f

  @SuppressLint("ClickableViewAccessibility") // a tap goes through performClick
  override fun onTouchEvent(e: MotionEvent): Boolean {
    when (e.actionMasked) {
      MotionEvent.ACTION_DOWN -> {
        touched = e.rawX to e.rawY
        from = x to y
        moved = false
      }
      MotionEvent.ACTION_MOVE -> {
        val (dx, dy) = e.rawX - touched.first to e.rawY - touched.second
        if (moved || abs(dx) > slop || abs(dy) > slop) {
          moved = true
          x = from.first + dx
          y = (from.second + dy).coerceIn(0f, (parentView().height - height).toFloat())
          invalidate()
        }
      }
      MotionEvent.ACTION_UP -> if (moved) rest() else performClick()
    }
    return true
  }

  /** At the nearer edge, and there the next time too. */
  private fun rest() {
    val left = atLeft()
    x = if (left) 0f else (parentView().width - width).toFloat()
    invalidate()
    val room = (parentView().height - height).coerceAtLeast(1)
    runCatching { place(screen).writeText("${if (left) "left" else "right"} ${y / room}") }
  }

  private fun put() {
    val (edge, at) = runCatching { place(screen).readText().split(" ") }.getOrDefault(listOf("right", "0.5"))
    x = if (edge == "left") 0f else (parentView().width - width).toFloat()
    y = (at.toFloatOrNull() ?: 0.5f).coerceIn(0f, 1f) * (parentView().height - height)
  }

  private fun menu() = PopupMenu(screen, this).apply {
    menu.add(screen.getString(R.string.reload)).setOnMenuItemClickListener { OpenProject.reload(screen); true }
    menu.add(screen.getString(R.string.close)).setOnMenuItemClickListener { screen.finish(); true }
    if (Build.VERSION.SDK_INT >= 33 && screen.shouldAsk()) {
      menu.add(screen.getString(R.string.use_notification)).setOnMenuItemClickListener {
        runCatching { File(screen.mateDir, ASKED).createNewFile() }
        screen.requestPermissions(arrayOf(NOTIFY), 0)
        true
      }
    }
  }.show()

  companion object {
    private const val NOTIFY = "android.permission.POST_NOTIFICATIONS"
    private const val WIDTH = 28
    private const val HEIGHT = 56

    private fun place(screen: Activity) = File(screen.mateDir, "handle")

    /** Android asks at most twice; after that only its settings help. */
    private fun Activity.shouldAsk() = shouldShowRequestPermissionRationale(NOTIFY) || !File(mateDir, ASKED).exists()

    private const val ASKED = "asked-notifications"

    /** Shows or hides it, whenever the project's [screen] comes to the front. */
    fun fit(screen: Activity, id: String) {
      val shown = screen.getSystemService(NotificationManager::class.java).areNotificationsEnabled()
      val root = screen.findViewById<ViewGroup>(android.R.id.content) ?: return
      val here = (0 until root.childCount).map(root::getChildAt).filterIsInstance<ProjectHandle>().firstOrNull()
      if (shown) {
        if (here != null) {
          root.removeView(here)
          MateService.stayAwake(screen.applicationContext, id) // now it is seen
        }
        return
      }
      if (here != null) return here.bringToFront()
      val handle = ProjectHandle(screen)
      val d = handle.density
      root.addView(handle, FrameLayout.LayoutParams((WIDTH * d).toInt(), (HEIGHT * d).toInt(), Gravity.TOP or Gravity.START))
      handle.addOnLayoutChangeListener { v, l, t, r, b, ol, ot, or, ob ->
        if (r - l != or - ol || b - t != ob - ot) (v as ProjectHandle).put()
      }
      // turned or resized: along the new edge
      root.addOnLayoutChangeListener { _, l, t, r, b, ol, ot, or, ob ->
        if (handle.parent != null && (r - l != or - ol || b - t != ob - ot)) handle.post { if (handle.parent != null) handle.put() }
      }
    }
  }
}

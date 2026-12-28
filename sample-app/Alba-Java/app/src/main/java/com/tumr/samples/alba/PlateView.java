package com.tumr.samples.alba;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.view.HapticFeedbackConstants;
import android.view.MotionEvent;
import android.view.View;
import android.widget.Button;

/** A brass plate with engraved words; it can be pressed like a key. */
final class PlateView extends View {
  private final float dp = getResources().getDisplayMetrics().density;
  private final boolean key;
  private String big = "";
  private String small = "";

  PlateView(Context context, boolean key) {
    super(context);
    this.key = key;
    setClickable(key);
    setFocusable(key);
  }

  void show(String big, String small, String said) {
    this.big = big;
    this.small = small;
    setContentDescription(said);
    invalidate();
  }

  @Override
  protected void drawableStateChanged() {
    super.drawableStateChanged();
    invalidate();
  }

  @Override
  public boolean onTouchEvent(MotionEvent e) {
    if (key && e.getActionMasked() == MotionEvent.ACTION_DOWN) performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
    return super.onTouchEvent(e);
  }

  @Override
  public CharSequence getAccessibilityClassName() {
    return key ? Button.class.getName() : super.getAccessibilityClassName();
  }

  @Override
  protected void onDraw(Canvas c) {
    float down = isPressed() ? 2.5f * dp : 0;
    RectF r = new RectF(3 * dp, 2 * dp + down, getWidth() - 3 * dp, getHeight() - 6 * dp + down);
    float round = 9 * dp;
    c.drawRoundRect(r.left, r.top + (4 * dp - down), r.right, r.bottom + (4 * dp - down), round, round, Metal.shadow(3 * dp, 150));
    c.drawRoundRect(r, round, round, Metal.plate(r.top, r.bottom));
    c.drawRoundRect(r.left + dp, r.top + dp, r.right - dp, r.bottom - dp, round, round, Metal.line(0x88FFF7DC, 1.2f * dp));
    c.drawRoundRect(r, round, round, Metal.line(0x99603F0E, dp));
    boolean two = !small.isEmpty();
    Paint words = Metal.text((two ? 25 : 27) * dp, Metal.INK, true);
    float middle = r.centerY();
    if (two) {
      Metal.engrave(c, big, r.centerX(), middle + 2 * dp, words, dp);
      Metal.engrave(c, small, r.centerX(), middle + 20 * dp, Metal.text(15 * dp, Metal.INK, false), dp);
      for (float x : new float[] {r.left + 13 * dp, r.right - 13 * dp}) Metal.screw(c, x, middle, 5 * dp, x > r.centerX() ? 70 : 15);
    } else Metal.engrave(c, big, r.centerX(), middle + 9.5f * dp, words, dp);
  }
}

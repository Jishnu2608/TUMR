package com.tumr.samples.alba;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RadialGradient;
import android.graphics.Shader;
import android.os.Bundle;
import android.view.HapticFeedbackConstants;
import android.view.MotionEvent;
import android.view.View;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.SeekBar;

/** A knurled brass knob: once round is one day. */
final class KnobView extends View {
  interface Listener {
    void onHour(float hour);
  }

  private final float dp = getResources().getDisplayMetrics().density;
  private final Listener listener;
  private Bitmap scale;
  private Bitmap knob;
  private float hour = 12;
  private double last;
  private float raw;

  KnobView(Context context, Listener listener) {
    super(context);
    this.listener = listener;
    setFocusable(true);
  }

  void show(float hour) {
    this.hour = hour;
    setContentDescription("Hour, " + Weather.clock(hour));
    invalidate();
  }

  @Override
  protected void onSizeChanged(int w, int h, int oldW, int oldH) {
    if (Math.min(w, h) <= 0) return;
    float cx = w / 2f;
    float cy = h / 2f;
    float outer = Math.min(w, h) / 2f - 2 * dp;
    float r = outer * 0.68f;
    scale = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
    Canvas c = new Canvas(scale);
    Paint numbers = Metal.text(outer * 0.135f, Metal.INK, true);
    for (int i = 0; i < 48; i++) {
      c.save();
      c.rotate(i * 7.5f, cx, cy);
      boolean full = i % 2 == 0;
      c.drawLine(cx, cy - outer * 0.76f, cx, cy - outer * (full ? 0.83f : 0.80f), Metal.line(Metal.INK, (full ? 1.8f : 1) * dp));
      c.restore();
    }
    for (int i = 0; i < 8; i++) {
      double a = Math.PI * i / 4;
      Metal.engrave(c, String.valueOf(i * 3), cx + outer * 0.925f * (float) Math.sin(a), cy - outer * 0.925f * (float) Math.cos(a) + numbers.getTextSize() * 0.35f, numbers, dp);
    }
    c.drawCircle(cx, cy + r * 0.14f, r * 0.99f, Metal.shadow(9 * dp, 150));

    knob = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
    c = new Canvas(knob);
    for (int i = 0; i < 72; i++) {
      c.save();
      c.rotate(i * 5, cx, cy);
      c.drawRoundRect(cx - r * 0.028f, cy - r, cx + r * 0.028f, cy - r * 0.8f, 2 * dp, 2 * dp, Metal.flat(i % 2 == 0 ? 0xFFE6C878 : 0xFF6E4C16));
      c.restore();
    }
    c.drawCircle(cx, cy, r * 0.90f, Metal.flat(0xFF7A571C));
    // the mark is part of the knob and turns with it; the shine of the lathe does not (see onDraw)
    c.save();
    c.drawRoundRect(cx - 2.6f * dp, cy - r * 0.86f, cx + 2.6f * dp, cy - r * 0.42f, 3 * dp, 3 * dp, Metal.flat(Metal.RED));
    c.restore();
  }

  @Override
  protected void onDraw(Canvas c) {
    if (scale == null) return;
    float cx = getWidth() / 2f;
    float cy = getHeight() / 2f;
    float r = (Math.min(getWidth(), getHeight()) / 2f - 2 * dp) * 0.68f;
    c.drawBitmap(scale, 0, 0, null);
    c.save();
    c.rotate(hour * 15, cx, cy);
    c.drawBitmap(knob, 0, 0, null);
    c.restore();
    c.drawCircle(cx, cy, r * 0.84f, Metal.turned(cx, cy));
    c.drawCircle(cx, cy, r * 0.84f, Metal.line(0x88402B08, dp));
    Paint cap = new Paint(Paint.ANTI_ALIAS_FLAG);
    cap.setShader(new RadialGradient(cx - r * 0.2f, cy - r * 0.26f, r * 0.75f, new int[] {0xFFFFF4D0, 0xFFDDB969, 0xFFA87C31}, null, Shader.TileMode.CLAMP));
    c.drawCircle(cx, cy + 1.5f * dp, r * 0.53f, Metal.flat(0x66402B08));
    c.drawCircle(cx, cy, r * 0.52f, cap);
    c.save();
    c.rotate(hour * 15, cx, cy);
    c.drawRoundRect(cx - 2.8f * dp, cy - r * 0.83f, cx + 2.8f * dp, cy - r * 0.56f, 3 * dp, 3 * dp, Metal.flat(Metal.RED));
    c.restore();
    Metal.engrave(c, Weather.clock(hour), cx, cy + r * 0.12f, Metal.text(r * 0.34f, Metal.INK, true), dp);
  }

  @Override
  public boolean onTouchEvent(MotionEvent e) {
    double angle = Math.toDegrees(Math.atan2(e.getX() - getWidth() / 2f, getHeight() / 2f - e.getY()));
    switch (e.getActionMasked()) {
      case MotionEvent.ACTION_DOWN:
        getParent().requestDisallowInterceptTouchEvent(true);
        last = angle;
        raw = hour;
        return true;
      case MotionEvent.ACTION_MOVE:
        double by = angle - last;
        if (by > 180) by -= 360;
        if (by < -180) by += 360;
        last = angle;
        raw = Weather.wrap(raw + (float) by / 15);
        float next = Math.round(raw * 4) / 4f % 24;
        if (next != hour) {
          if ((int) next != (int) hour) performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK);
          listener.onHour(next);
        }
        return true;
      case MotionEvent.ACTION_UP:
        performClick();
        return true;
      default:
        return super.onTouchEvent(e);
    }
  }

  @Override
  public boolean performClick() {
    return super.performClick();
  }

  @Override
  public void onInitializeAccessibilityNodeInfo(AccessibilityNodeInfo info) {
    super.onInitializeAccessibilityNodeInfo(info);
    info.setClassName(SeekBar.class.getName());
    info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD);
    info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD);
  }

  @Override
  public boolean performAccessibilityAction(int action, Bundle arguments) {
    if (action == AccessibilityNodeInfo.ACTION_SCROLL_FORWARD || action == AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD) {
      listener.onHour(Weather.wrap(Math.round(hour) + (action == AccessibilityNodeInfo.ACTION_SCROLL_FORWARD ? 1 : -1)));
      return true;
    }
    return super.performAccessibilityAction(action, arguments);
  }
}

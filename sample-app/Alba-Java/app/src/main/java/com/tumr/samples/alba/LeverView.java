package com.tumr.samples.alba;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.RadialGradient;
import android.graphics.RectF;
import android.graphics.Shader;
import android.view.HapticFeedbackConstants;
import android.view.View;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.Switch;

/** A toggle switch of polished steel: up for °C, down for °F. */
final class LeverView extends View {
  private final float dp = getResources().getDisplayMetrics().density;
  private boolean down;
  private float at;

  LeverView(Context context) {
    super(context);
    setClickable(true);
    setFocusable(true);
  }

  void show(boolean fahrenheit, boolean swing) {
    setContentDescription(fahrenheit ? "Fahrenheit" : "Celsius");
    down = fahrenheit;
    float to = fahrenheit ? 1 : 0;
    if (!swing) {
      at = to;
      invalidate();
      return;
    }
    ValueAnimator a = ValueAnimator.ofFloat(at, to).setDuration(130);
    a.addUpdateListener(v -> {
      at = (float) v.getAnimatedValue();
      invalidate();
    });
    a.start();
  }

  @Override
  public boolean performClick() {
    performHapticFeedback(HapticFeedbackConstants.CONTEXT_CLICK);
    return super.performClick();
  }

  @Override
  public void onInitializeAccessibilityNodeInfo(AccessibilityNodeInfo info) {
    super.onInitializeAccessibilityNodeInfo(info);
    info.setClassName(Switch.class.getName());
    info.setCheckable(true);
    info.setChecked(down);
  }

  @Override
  protected void onDraw(Canvas c) {
    float cx = getWidth() / 2f;
    float cy = getHeight() / 2f;
    Paint words = Metal.text(19 * dp, Metal.INK, true);
    Metal.engrave(c, "°C", cx, 17 * dp, words, dp);
    Metal.engrave(c, "°F", cx, getHeight() - 4 * dp, words, dp);
    float r = 17 * dp;
    c.drawCircle(cx, cy + 2 * dp, r * 1.08f, Metal.shadow(3 * dp, 130));
    c.drawCircle(cx, cy, r, Metal.turned(cx, cy));
    c.drawCircle(cx, cy, r * 0.62f, Metal.flat(0xFF2B2415));
    float reach = (1 - 2 * at) * -22 * dp;
    Paint steel = new Paint(Paint.ANTI_ALIAS_FLAG);
    steel.setShader(new LinearGradient(cx - 7 * dp, 0, cx + 7 * dp, 0, new int[] {0xFF7C868B, 0xFFF8FBFC, 0xFF9AA5AB, 0xFF5B656A}, null, Shader.TileMode.CLAMP));
    lever(c, cx + 2 * dp, cy + 4 * dp, reach, Metal.shadow(3 * dp, 120));
    lever(c, cx, cy, reach, steel);
    float y = cy + reach;
    Paint tip = new Paint(Paint.ANTI_ALIAS_FLAG);
    tip.setShader(new RadialGradient(cx - 3 * dp, y - 4 * dp, 15 * dp, new int[] {0xFFFFFFFF, 0xFFB4BEC3, 0xFF59636A}, null, Shader.TileMode.CLAMP));
    c.drawCircle(cx, y, 10 * dp, tip);
  }

  private void lever(Canvas c, float cx, float cy, float reach, Paint p) {
    android.graphics.Path arm = new android.graphics.Path();
    arm.moveTo(cx - 5 * dp, cy);
    arm.lineTo(cx - 9 * dp, cy + reach);
    arm.lineTo(cx + 9 * dp, cy + reach);
    arm.lineTo(cx + 5 * dp, cy);
    arm.close();
    c.drawPath(arm, p);
    c.drawOval(new RectF(cx - 9 * dp, cy + reach - 9 * dp, cx + 9 * dp, cy + reach + 9 * dp), p);
  }
}

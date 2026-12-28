package com.tumr.samples.alba;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.view.View;
import android.view.animation.OvershootInterpolator;
import java.util.Locale;

/** A round gauge with a needle that swings to its value. */
final class GaugeView extends View {
  private static final float SWEEP = 240;

  private final float dp = getResources().getDisplayMetrics().density;
  private final String name;
  private final String unit;
  private final float most;
  private Bitmap face;
  private float shown;
  private float value;
  private ValueAnimator swing;

  GaugeView(Context context, String name, String unit, float most) {
    super(context);
    this.name = name;
    this.unit = unit;
    this.most = most;
  }

  void show(float next) {
    setContentDescription(String.format(Locale.ENGLISH, "%s %.1f %s", name, next, unit));
    if (Math.abs(next - value) < most * 0.002f) return;
    value = next;
    if (swing != null) swing.cancel();
    swing = ValueAnimator.ofFloat(shown, next).setDuration(420);
    swing.setInterpolator(new OvershootInterpolator(1.6f));
    swing.addUpdateListener(v -> {
      shown = (float) v.getAnimatedValue();
      invalidate();
    });
    swing.start();
  }

  @Override
  protected void onSizeChanged(int w, int h, int oldW, int oldH) {
    if (Math.min(w, h) <= 0) return;
    float cx = w / 2f;
    float cy = h / 2f;
    float outer = Math.min(w, h) / 2f - 4 * dp;
    float r = outer * 0.86f;
    face = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
    Canvas c = new Canvas(face);
    c.drawCircle(cx, cy + 3 * dp, outer, Metal.shadow(4 * dp, 120));
    c.drawCircle(cx, cy, outer, Metal.turned(cx, cy));
    c.drawCircle(cx, cy, r, Metal.flat(0xFFF7F2E2));
    Paint numbers = Metal.text(r * 0.23f, Metal.INK, false);
    for (int i = 0; i <= 20; i++) {
      c.save();
      c.rotate(-SWEEP / 2 + SWEEP * i / 20, cx, cy);
      c.drawLine(cx, cy - r * 0.90f, cx, cy - r * (i % 5 == 0 ? 0.74f : 0.82f), Metal.line(i >= 16 ? Metal.RED : Metal.INK, (i % 5 == 0 ? 1.7f : 0.9f) * dp));
      c.restore();
    }
    for (int i = 0; i <= 4; i += 2) {
      double a = Math.toRadians(-SWEEP / 2 + SWEEP * i / 4);
      c.drawText(String.valueOf(Math.round(most * i / 4)), cx + r * 0.52f * (float) Math.sin(a), cy - r * 0.52f * (float) Math.cos(a) + r * 0.08f, numbers);
    }
    c.drawText(name, cx, cy + r * 0.52f, Metal.text(r * 0.25f, Metal.INK, true));
    c.drawText(unit, cx, cy + r * 0.76f, Metal.text(r * 0.20f, 0xFF4A585F, false));
    Metal.hollow(c, new RectF(cx - r, cy - r, cx + r, cy + r), r, 4 * dp);
  }

  @Override
  protected void onDraw(Canvas c) {
    if (face == null) return;
    float cx = getWidth() / 2f;
    float cy = getHeight() / 2f;
    float r = (Math.min(getWidth(), getHeight()) / 2f - 4 * dp) * 0.86f;
    c.drawBitmap(face, 0, 0, null);
    float angle = -SWEEP / 2 + SWEEP * Math.max(-0.03f, Math.min(1.03f, shown / most));
    needle(c, cx + dp, cy + 2.5f * dp, r, angle, 0x44101010);
    needle(c, cx, cy, r, angle, Metal.RED);
    c.drawCircle(cx, cy, r * 0.10f, Metal.turned(cx, cy));
  }

  private void needle(Canvas c, float x, float y, float r, float angle, int color) {
    c.save();
    c.rotate(angle, x, y);
    Path p = new Path();
    p.moveTo(x, y - r * 0.80f);
    p.lineTo(x + r * 0.045f, y + r * 0.18f);
    p.lineTo(x - r * 0.045f, y + r * 0.18f);
    p.close();
    c.drawPath(p, Metal.flat(color));
    c.restore();
  }
}

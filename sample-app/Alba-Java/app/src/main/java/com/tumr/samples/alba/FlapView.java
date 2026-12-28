package com.tumr.samples.alba;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.RectF;
import android.graphics.Shader;
import android.view.View;
import android.view.animation.AccelerateDecelerateInterpolator;

/** Two flaps and a sign, like the boards of old stations: the temperature. */
final class FlapView extends View {
  private static final int CELLS = 3;

  private final float dp = getResources().getDisplayMetrics().density;
  private final char[] now = {' ', ' ', '0'};
  private final char[] old = {' ', ' ', '0'};
  private final float[] turned = {1, 1, 1};
  private final ValueAnimator[] turns = new ValueAnimator[CELLS];
  private final Paint card = new Paint(Paint.ANTI_ALIAS_FLAG);
  private final Paint digit = Metal.text(10, 0xFFF4F1E6, true);
  private final RectF hole = new RectF();

  FlapView(Context context) {
    super(context);
  }

  void show(int value, String unit) {
    setContentDescription(value + " degrees " + unit);
    String text = String.format(java.util.Locale.ENGLISH, "%3s", String.valueOf(value).replace('-', '\u2212'));
    for (int i = 0; i < CELLS; i++) {
      char next = text.charAt(text.length() - CELLS + i);
      if (next == now[i]) continue;
      old[i] = now[i];
      now[i] = next;
      turn(i);
    }
  }

  private void turn(int i) {
    if (turns[i] != null) turns[i].cancel();
    ValueAnimator a = ValueAnimator.ofFloat(0, 1).setDuration(230);
    a.setInterpolator(new AccelerateDecelerateInterpolator());
    a.addUpdateListener(v -> {
      turned[i] = (float) v.getAnimatedValue();
      invalidate();
    });
    turns[i] = a;
    a.start();
  }

  @Override
  protected void onDraw(Canvas c) {
    float w = getWidth();
    float h = getHeight();
    hole.set(dp, dp, w - dp, h - 3 * dp);
    c.drawRoundRect(dp, 2 * dp, w - dp, h - dp, 14 * dp, 14 * dp, Metal.flat(0xAAFFFFFF));
    c.drawRoundRect(hole, 14 * dp, 14 * dp, Metal.flat(0xFF15181A));
    float gap = 5 * dp;
    float edge = 9 * dp;
    float cell = (w - 2 * edge - (CELLS - 1) * gap) / CELLS;
    float mid = h / 2 - dp;
    digit.setTextSize(Math.min(h * 0.83f, cell * 1.55f));
    card.setShader(new LinearGradient(0, edge, 0, h - edge, new int[] {0xFF3B4246, 0xFF2A3034, 0xFF20262A, 0xFF343B3F}, new float[] {0, 0.49f, 0.51f, 1}, Shader.TileMode.CLAMP));
    for (int i = 0; i < CELLS; i++) {
      float x = edge + i * (cell + gap);
      RectF face = new RectF(x, edge, x + cell, h - edge - 2 * dp);
      float t = turned[i];
      half(c, face, mid, true, now[i], 1);
      half(c, face, mid, false, t < 1 ? old[i] : now[i], 1);
      if (t < 0.5f) half(c, face, mid, true, old[i], 1 - 2 * t);
      else if (t < 1) half(c, face, mid, false, now[i], 2 * t - 1);
      c.drawRect(x, mid - 1.2f * dp, x + cell, mid + 1.2f * dp, Metal.flat(0xFF0B0D0E));
      c.drawRect(x - dp, mid - 6 * dp, x + 3 * dp, mid + 6 * dp, Metal.flat(0xFFB98F3F));
      c.drawRect(x + cell - 3 * dp, mid - 6 * dp, x + cell + dp, mid + 6 * dp, Metal.flat(0xFFB98F3F));
    }
    Metal.hollow(c, hole, 14 * dp, 5 * dp);
  }

  private void half(Canvas c, RectF face, float mid, boolean top, char sign, float open) {
    if (open <= 0) return;
    c.save();
    c.scale(1, open, face.centerX(), mid);
    if (top) c.clipRect(face.left, face.top, face.right, mid);
    else c.clipRect(face.left, mid, face.right, face.bottom);
    c.drawRoundRect(face, 7 * dp, 7 * dp, card);
    float base = mid - (digit.ascent() + digit.descent()) / 2 - digit.getTextSize() * 0.015f;
    // a minus on the split would read as an equals sign
    if (sign == '\u2212') base -= digit.getTextSize() * 0.13f;
    c.drawText(String.valueOf(sign), face.centerX(), base, digit);
    if (open < 1) c.drawRect(face, Metal.flat(Math.round(120 * (1 - open)) << 24));
    c.restore();
  }
}

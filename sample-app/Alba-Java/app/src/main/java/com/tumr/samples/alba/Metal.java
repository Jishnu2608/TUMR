package com.tumr.samples.alba;

import android.graphics.BlurMaskFilter;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.RadialGradient;
import android.graphics.RectF;
import android.graphics.Shader;
import android.graphics.SweepGradient;
import android.graphics.Typeface;

/** Brass, enamel, screws and engraved letters: what all parts of the instrument are made of. */
final class Metal {
  static final int ENAMEL = 0xFFC9D9D2;
  static final int INK = 0xFF1D2B33;
  static final int RED = 0xFFB3261E;
  private static final int[] TURNED = {
    0xFFF7E3A6, 0xFF9C6F27, 0xFFE9CB7C, 0xFF7E5719, 0xFFF3DC98, 0xFFA57A2F, 0xFFFBEDBD, 0xFF85601F, 0xFFE4C473, 0xFFF7E3A6,
  };

  private Metal() {}

  /** Brass from the lathe: the light runs round in rays. */
  static Paint turned(float cx, float cy) {
    Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
    p.setShader(new SweepGradient(cx, cy, TURNED, null));
    return p;
  }

  static Paint plate(float top, float bottom) {
    Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
    p.setShader(new LinearGradient(0, top, 0, bottom, new int[] {0xFFF6E2A8, 0xFFD9B565, 0xFFB98F3F, 0xFFDDBD70}, new float[] {0, 0.35f, 0.75f, 1}, Shader.TileMode.CLAMP));
    return p;
  }

  static Paint flat(int color) {
    Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
    p.setColor(color);
    return p;
  }

  static Paint line(int color, float width) {
    Paint p = flat(color);
    p.setStyle(Paint.Style.STROKE);
    p.setStrokeWidth(width);
    p.setStrokeCap(Paint.Cap.ROUND);
    return p;
  }

  static Paint shadow(float blur, int alpha) {
    Paint p = flat(Color.argb(alpha, 20, 24, 22));
    p.setMaskFilter(new BlurMaskFilter(blur, BlurMaskFilter.Blur.NORMAL));
    return p;
  }

  static Paint text(float size, int color, boolean bold) {
    Paint p = flat(color);
    p.setTextSize(size);
    p.setTypeface(Typeface.create("sans-serif-condensed", bold ? Typeface.BOLD : Typeface.NORMAL));
    p.setTextAlign(Paint.Align.CENTER);
    return p;
  }

  /** Letters cut into the metal: a bright edge below, dark in the cut. */
  static void engrave(Canvas c, String text, float x, float y, Paint p, float dp) {
    int color = p.getColor();
    p.setColor(0x99FFF6D8);
    c.drawText(text, x, y + dp, p);
    p.setColor(color);
    c.drawText(text, x, y, p);
  }

  static void screw(Canvas c, float x, float y, float r, float degrees) {
    c.drawCircle(x, y + r * 0.18f, r * 1.12f, flat(0x55201808));
    Paint head = new Paint(Paint.ANTI_ALIAS_FLAG);
    head.setShader(new RadialGradient(x - r * 0.4f, y - r * 0.5f, r * 1.7f, new int[] {0xFFFFF3CC, 0xFFC79C4B, 0xFF6F4D18}, null, Shader.TileMode.CLAMP));
    c.drawCircle(x, y, r, head);
    c.save();
    c.rotate(degrees, x, y);
    c.drawRect(x - r * 0.78f, y - r * 0.14f, x + r * 0.78f, y + r * 0.14f, flat(0xFF4A3412));
    c.drawRect(x - r * 0.78f, y + r * 0.14f, x + r * 0.78f, y + r * 0.24f, flat(0x88FFF0C4));
    c.restore();
  }

  /** A shadow that falls into a round hole from its upper edge. */
  static void hollow(Canvas c, RectF hole, float round, float depth) {
    c.save();
    android.graphics.Path inside = new android.graphics.Path();
    inside.addRoundRect(hole, round, round, android.graphics.Path.Direction.CW);
    c.clipPath(inside);
    Paint p = line(0xAA10140F, depth * 2);
    p.setMaskFilter(new BlurMaskFilter(depth, BlurMaskFilter.Blur.NORMAL));
    c.drawRoundRect(hole.left - depth * 0.4f, hole.top + depth * 0.2f, hole.right + depth * 0.4f, hole.bottom + depth * 1.6f, round, round, p);
    c.restore();
  }
}

package com.tumr.samples.alba;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RadialGradient;
import android.graphics.RectF;
import android.graphics.Shader;
import android.view.View;
import java.util.Random;

/** A porthole. Behind its glass the sky of the chosen hour. */
final class SkyView extends View {
  private static final int[] NIGHT = {0xFF070C22, 0xFF22315F};
  private static final int[] TWILIGHT = {0xFF3D4580, 0xFFF08D57};
  private static final int[] DAY = {0xFF2F83CC, 0xFFC4E6F5};
  /** Clouds and drops move twenty times a second. */
  private static final long STEP = 50;

  private final float dp = getResources().getDisplayMetrics().density;
  private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
  private final Path window = new Path();
  private final float[][] stars = new float[70][3];
  private final float[][] drops = new float[90][3];
  private Weather weather = Weather.CITIES[0];
  private float hour = 12;
  private Bitmap frame;
  private float cx;
  private float cy;
  private float r;
  private long moved;

  SkyView(Context context) {
    super(context);
    Random chance = new Random(7);
    for (float[] s : stars) fill(s, chance);
    for (float[] d : drops) fill(d, chance);
  }

  private static void fill(float[] to, Random chance) {
    for (int i = 0; i < to.length; i++) to[i] = chance.nextFloat();
  }

  void show(Weather weather, float hour) {
    this.weather = weather;
    this.hour = hour;
    setContentDescription(weather.words(hour) + " in " + weather.city + " at " + Weather.clock(hour));
    invalidate();
  }

  @Override
  protected void onSizeChanged(int w, int h, int oldW, int oldH) {
    float outer = Math.min(w, h) / 2f - 10 * dp;
    if (outer <= 0) return;
    cx = w / 2f;
    cy = h / 2f - 3 * dp;
    r = outer * 0.80f;
    window.reset();
    window.addCircle(cx, cy, r, Path.Direction.CW);
    frame = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
    drawFrame(new Canvas(frame), outer);
  }

  /** The brass ring, its bolts, the shadow it throws into the hole and the glass: painted once. */
  private void drawFrame(Canvas c, float outer) {
    Path ring = new Path();
    ring.addCircle(cx, cy, outer, Path.Direction.CW);
    c.save();
    c.clipPath(window, android.graphics.Region.Op.DIFFERENCE);
    c.drawCircle(cx, cy + 7 * dp, outer, Metal.shadow(9 * dp, 130));
    c.drawCircle(cx, cy, outer, Metal.turned(cx, cy));
    c.drawCircle(cx, cy, outer - dp, Metal.line(0x99FFF7DC, 1.5f * dp));
    c.drawCircle(cx, cy, outer * 0.965f, Metal.line(0x66402B08, 1.2f * dp));
    c.drawCircle(cx, cy, r + 4 * dp, Metal.line(0xCC6A4A17, 7 * dp));
    c.drawCircle(cx, cy, r + 8 * dp, Metal.line(0xAAFFF0C0, 1.2f * dp));
    c.restore();
    for (int i = 0; i < 8; i++) {
      double a = Math.PI * (i + 0.5) / 4;
      float far = (outer + r) / 2 + 3 * dp;
      Metal.screw(c, cx + far * (float) Math.cos(a), cy + far * (float) Math.sin(a), 7.5f * dp, 23 + i * 51);
    }
    Metal.hollow(c, new RectF(cx - r, cy - r, cx + r, cy + r), r, 11 * dp);
    // the lamp of the room in the glass
    c.save();
    c.clipPath(window);
    Path gleam = new Path();
    gleam.addCircle(cx - r * 0.10f, cy - r * 0.16f, r * 0.94f, Path.Direction.CW);
    Path cut = new Path();
    cut.addCircle(cx + r * 0.16f, cy + r * 0.22f, r * 1.06f, Path.Direction.CW);
    gleam.op(cut, Path.Op.DIFFERENCE);
    Paint light = new Paint(Paint.ANTI_ALIAS_FLAG);
    light.setShader(new LinearGradient(cx - r, cy - r, cx + r * 0.3f, cy, 0x8CFFFFFF, 0x05FFFFFF, Shader.TileMode.CLAMP));
    c.drawPath(gleam, light);
    c.restore();
  }

  @Override
  protected void onDraw(Canvas c) {
    if (frame == null) return;
    moved += STEP;
    float sun = weather.sun(hour);
    float grey = weather.clouds * weather.clouds * 0.75f;
    int top = sky(0, sun);
    int low = sky(1, sun);
    int veil = sun > 0 ? 0xFF93A2AE : 0xFF1C222E;
    c.save();
    c.clipPath(window);
    paint.setShader(new LinearGradient(0, cy - r, 0, cy + r * 0.75f, Weather.mix(top, veil, grey), Weather.mix(low, veil, grey * 0.8f), Shader.TileMode.CLAMP));
    c.drawRect(cx - r, cy - r, cx + r, cy + r, paint);
    paint.setShader(null);
    if (sun < 0.05f) drawStars(c, Math.min(1, 0.2f - sun * 2) * (1 - weather.clouds));
    drawLight(c, sun);
    drawClouds(c, sun);
    drawSea(c, sun, low);
    if (weather.falls != Weather.Falls.NOTHING) drawFalling(c);
    c.restore();
    c.drawBitmap(frame, 0, 0, null);
    if (isShown()) postInvalidateDelayed(STEP);
  }

  private static int sky(int i, float sun) {
    if (sun > 0.35f) return DAY[i];
    if (sun > 0) return Weather.mix(TWILIGHT[i], DAY[i], sun / 0.35f);
    return Weather.mix(TWILIGHT[i], NIGHT[i], -sun / 0.3f);
  }

  private void drawStars(Canvas c, float strength) {
    for (float[] s : stars) {
      paint.setColor(0xFFFFFFFF);
      paint.setAlpha(Math.max(0, Math.round(255 * strength * (0.35f + 0.65f * s[2]))));
      c.drawCircle(cx - r + 2 * r * s[0], cy - r + 1.45f * r * s[1], (0.6f + s[2]) * dp, paint);
    }
    paint.setAlpha(255);
  }

  private void drawLight(Canvas c, float sun) {
    float way = weather.way(hour);
    float x = cx - r * 0.86f + way * r * 1.72f;
    float y = cy + r * 0.42f - (float) Math.sin(Math.PI * way) * r * 0.98f;
    boolean day = sun >= 0;
    int glow = day ? Weather.mix(0xFFFF9A4A, 0xFFFFF1B8, sun * 2) : 0xFFC9D6F5;
    float size = r * (day ? 0.13f : 0.105f);
    int strong = Math.round((day ? 210 : 90) * (1 - weather.clouds * 0.7f));
    paint.setShader(new RadialGradient(x, y, r * (day ? 0.85f : 0.45f), (glow & 0xFFFFFF) | strong << 24, glow & 0xFFFFFF, Shader.TileMode.CLAMP));
    c.drawCircle(x, y, r * 0.85f, paint);
    paint.setShader(new RadialGradient(x - size * 0.3f, y - size * 0.3f, size * 1.5f, 0xFFFFFFFF, day ? glow : 0xFFB9C3DB, Shader.TileMode.CLAMP));
    paint.setAlpha(Math.round(255 * (1 - weather.clouds * 0.45f)));
    c.drawCircle(x, y, size, paint);
    paint.setShader(null);
    paint.setAlpha(255);
    if (!day) {
      paint.setColor(0x338896B8);
      c.drawCircle(x - size * 0.25f, y + size * 0.2f, size * 0.26f, paint);
      c.drawCircle(x + size * 0.35f, y - size * 0.25f, size * 0.17f, paint);
    }
  }

  private void drawClouds(Canvas c, float sun) {
    paint.setColor(0xFFFFFFFF); // the light before may have left the brush thin
    int many = Math.round(2 + weather.clouds * 6);
    float speed = weather.wind(hour) * 0.0000022f;
    int bright = sun > 0 ? Weather.mix(0xFFFFD3B4, 0xFFFFFFFF, sun * 3) : 0xFF5A678A;
    int color = Weather.mix(bright, sun > 0 ? 0xFF8B98A3 : 0xFF39425A, weather.clouds * 0.6f);
    for (int i = 0; i < many; i++) {
      float[] s = stars[i];
      float at = (s[0] + moved * speed * (0.6f + s[2])) % 1.0f;
      float x = cx - r * 1.5f + at * r * 3;
      float y = cy - r * 0.62f + s[1] * r * 0.75f;
      float size = r * (0.13f + 0.12f * s[2]);
      paint.setShader(new LinearGradient(0, y - size, 0, y + size * 0.8f, color, Weather.mix(color, 0xFF3E4A5C, 0.35f), Shader.TileMode.CLAMP));
      c.drawCircle(x, y, size, paint);
      c.drawCircle(x - size * 1.05f, y + size * 0.28f, size * 0.72f, paint);
      c.drawCircle(x + size * 1.1f, y + size * 0.22f, size * 0.8f, paint);
      c.drawRoundRect(x - size * 1.75f, y + size * 0.2f, x + size * 1.9f, y + size, size * 0.4f, size * 0.4f, paint);
    }
    paint.setShader(null);
    paint.setAlpha(255);
  }

  private void drawSea(Canvas c, float sun, int low) {
    float level = cy + r * 0.52f;
    float swell = weather.wind(hour) * 0.055f * dp;
    for (int row = 0; row < 3; row++) {
      int deep = sun > 0 ? Weather.mix(0xFF2A3E5E, 0xFF1F6A8C, sun * 2) : 0xFF0A1430;
      paint.setColor(Weather.mix(Weather.mix(low, deep, 0.62f), deep, row / 2f));
      Path wave = new Path();
      float y = level + row * r * 0.13f;
      wave.moveTo(cx - r, cy + r);
      for (float x = cx - r; x <= cx + r + 6 * dp; x += 6 * dp) {
        wave.lineTo(x, y + swell * (1 + row * 0.5f) * (float) Math.sin(x / (17 * dp) + moved * 0.0011f * (row + 1) + row * 2));
      }
      wave.lineTo(cx + r, cy + r);
      wave.close();
      c.drawPath(wave, paint);
    }
  }

  private void drawFalling(Canvas c) {
    boolean snow = weather.falls == Weather.Falls.SNOW;
    int many = Math.min(drops.length, Math.round(weather.rain(hour) * (snow ? 34 : 20)) + 8);
    float slant = weather.wind(hour) * 0.012f;
    paint.setColor(snow ? 0xE6FFFFFF : 0x99DCE9F2);
    paint.setStrokeWidth(1.4f * dp);
    for (int i = 0; i < many; i++) {
      float[] d = drops[i];
      float fall = (d[1] + moved * (snow ? 0.00009f : 0.0011f) * (0.7f + 0.6f * d[2])) % 1;
      float sway = snow ? (float) Math.sin(moved * 0.0012f + i) * 0.03f : 0;
      float x = cx - r * 1.3f + (d[0] + sway + fall * slant * 0.4f) * r * 2.6f;
      float y = cy - r + fall * r * 2;
      if (snow) c.drawCircle(x, y, (1.2f + 1.8f * d[2]) * dp, paint);
      else c.drawLine(x, y, x + slant * 10 * dp, y + (8 + 7 * d[2]) * dp, paint);
    }
  }
}

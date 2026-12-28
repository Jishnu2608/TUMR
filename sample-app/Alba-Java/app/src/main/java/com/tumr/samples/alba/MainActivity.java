package com.tumr.samples.alba;

import android.app.Activity;
import android.content.res.Configuration;
import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.Shader;
import android.graphics.drawable.Drawable;
import android.os.Bundle;
import android.view.View;
import android.view.WindowInsets;
import android.widget.LinearLayout;
import java.util.Calendar;

/** Alba: one big temperature, and a sky that changes with the hour. */
public class MainActivity extends Activity {
  private SkyView sky;
  private FlapView flaps;
  private KnobView knob;
  private GaugeView wind;
  private GaugeView rain;
  private PlateView place;
  private LeverView lever;
  private int city;
  private float hour;
  private boolean fahrenheit;

  @Override
  protected void onCreate(Bundle state) {
    super.onCreate(state);
    Calendar now = Calendar.getInstance();
    hour = Math.round((now.get(Calendar.HOUR_OF_DAY) + now.get(Calendar.MINUTE) / 60f) * 4) / 4f % 24;
    if (state != null) {
      city = state.getInt("city");
      hour = state.getFloat("hour");
      fahrenheit = state.getBoolean("fahrenheit");
    }
    setContentView(instrument());
    refresh();
  }

  @Override
  protected void onSaveInstanceState(Bundle state) {
    super.onSaveInstanceState(state);
    state.putInt("city", city);
    state.putFloat("hour", hour);
    state.putBoolean("fahrenheit", fahrenheit);
  }

  private View instrument() {
    sky = new SkyView(this);
    flaps = new FlapView(this);
    knob = new KnobView(this, h -> {
      hour = h;
      refresh();
    });
    wind = new GaugeView(this, "Wind", "km/h", 60);
    rain = new GaugeView(this, "Rain", "mm/h", 8);
    place = new PlateView(this, false);
    lever = new LeverView(this);
    lever.show(fahrenheit, false);
    lever.setOnClickListener(v -> {
      fahrenheit = !fahrenheit;
      lever.show(fahrenheit, true);
      refresh();
    });

    LinearLayout top = row();
    top.addView(step("‹", "Previous city", -1), size(56, 64));
    top.addView(place, share(64, 1));
    top.addView(step("›", "Next city", 1), size(56, 64));

    LinearLayout reading = row();
    reading.addView(flaps, share(128, 1));
    reading.addView(lever, size(72, 128));

    LinearLayout gauges = new LinearLayout(this);
    gauges.setOrientation(LinearLayout.VERTICAL);
    gauges.addView(wind, new LinearLayout.LayoutParams(-1, 0, 1));
    gauges.addView(rain, new LinearLayout.LayoutParams(-1, 0, 1));
    LinearLayout controls = row();
    controls.addView(knob, share(232, 1));
    controls.addView(gauges, size(122, 232));

    boolean wide = getResources().getConfiguration().orientation == Configuration.ORIENTATION_LANDSCAPE;
    LinearLayout panel = new LinearLayout(this);
    panel.setBackground(new Enamel());
    LinearLayout rest = panel;
    if (wide) {
      panel.addView(sky, new LinearLayout.LayoutParams(0, -1, 1));
      rest = new LinearLayout(this);
      panel.addView(rest, new LinearLayout.LayoutParams(0, -1, 1.15f));
      rest.setOrientation(LinearLayout.VERTICAL);
      LinearLayout both = row();
      both.addView(knob = move(knob), new LinearLayout.LayoutParams(0, -1, 1.3f));
      both.addView(move(wind), new LinearLayout.LayoutParams(0, -1, 0.8f));
      both.addView(move(rain), new LinearLayout.LayoutParams(0, -1, 0.8f));
      rest.addView(top);
      rest.addView(reading, new LinearLayout.LayoutParams(-1, dp(96)));
      flaps.getLayoutParams().height = dp(96);
      lever.getLayoutParams().height = dp(96);
      rest.addView(both, new LinearLayout.LayoutParams(-1, 0, 1));
    } else {
      panel.setOrientation(LinearLayout.VERTICAL);
      panel.addView(top);
      panel.addView(sky, new LinearLayout.LayoutParams(-1, 0, 1));
      panel.addView(reading);
      panel.addView(controls);
    }
    panel.setOnApplyWindowInsetsListener((v, insets) -> {
      v.setPadding(insets.getSystemWindowInsetLeft() + dp(12), insets.getSystemWindowInsetTop() + dp(6), insets.getSystemWindowInsetRight() + dp(12), insets.getSystemWindowInsetBottom() + dp(10));
      return insets;
    });
    return panel;
  }

  /** Takes a view out of the parent it was given for the upright layout. */
  private static <T extends View> T move(T v) {
    ((LinearLayout) v.getParent()).removeView(v);
    return v;
  }

  private PlateView step(String sign, String said, int by) {
    PlateView v = new PlateView(this, true);
    v.show(sign, "", said);
    v.setOnClickListener(x -> {
      city = Math.floorMod(city + by, Weather.CITIES.length);
      refresh();
    });
    return v;
  }

  private void refresh() {
    Weather w = Weather.CITIES[city];
    sky.show(w, hour);
    flaps.show(w.shown(hour, fahrenheit), fahrenheit ? "Fahrenheit" : "Celsius");
    knob.show(hour);
    wind.show(w.wind(hour));
    rain.show(w.rain(hour));
    place.show(w.city, w.words(hour), w.city + ", " + w.words(hour));
  }

  private LinearLayout row() {
    LinearLayout l = new LinearLayout(this);
    l.setGravity(android.view.Gravity.CENTER_VERTICAL);
    return l;
  }

  private LinearLayout.LayoutParams size(int w, int h) {
    return new LinearLayout.LayoutParams(dp(w), dp(h));
  }

  private LinearLayout.LayoutParams share(int h, float weight) {
    return new LinearLayout.LayoutParams(0, dp(h), weight);
  }

  private int dp(float v) {
    return Math.round(v * getResources().getDisplayMetrics().density);
  }

  /** The painted front of the instrument, with a little light from above. */
  private static final class Enamel extends Drawable {
    private final Paint paint = new Paint();

    @Override
    public void draw(Canvas c) {
      float h = getBounds().height();
      paint.setShader(new LinearGradient(0, 0, getBounds().width() * 0.35f, h, new int[] {0xFFE3EDE8, Metal.ENAMEL, 0xFFABBFB6}, new float[] {0, 0.45f, 1}, Shader.TileMode.CLAMP));
      c.drawRect(getBounds(), paint);
    }

    @Override
    public void setAlpha(int alpha) {}

    @Override
    public void setColorFilter(ColorFilter filter) {}

    @Override
    public int getOpacity() {
      return PixelFormat.OPAQUE;
    }
  }
}

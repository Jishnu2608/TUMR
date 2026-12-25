// TB-86: reads the screen as `uiautomator dump` does, also while it moves. Android's own tool gives
// up when an animation never ends; this waits a little for a still screen and then reads anyway.
// Runs as the shell user, like `uiautomator`: CLASSPATH=<this>:/system/framework/uiautomator.jar
// app_process / com.tumr.device.Screen <file>. Built by scripts/build-screen-reader.ps1.
package com.tumr.device;

import android.app.UiAutomation;
import android.graphics.Point;
import android.view.Display;
import android.view.accessibility.AccessibilityNodeInfo;

import java.io.File;
import java.lang.reflect.Method;
import java.util.concurrent.TimeoutException;

public final class Screen {
  /** Still for this long counts as still: a page that has just opened is complete then. */
  private static final long STILL_MS = 1000;
  /** At most this long for a still screen. */
  private static final long WAIT_MS = 3000;

  public static void main(String[] args) {
    int code = 1;
    try {
      code = read(new File(args[0])) ? 0 : 2;
    } catch (Throwable e) {
      e.printStackTrace();
    }
    System.exit(code); // the connection to Android keeps threads of its own
  }

  private static boolean read(File to) throws Exception {
    Class<?> wrapper = Class.forName("com.android.uiautomator.core.UiAutomationShellWrapper");
    Object shell = wrapper.getConstructor().newInstance();
    wrapper.getMethod("connect").invoke(shell);
    try {
      UiAutomation screen = (UiAutomation) wrapper.getMethod("getUiAutomation").invoke(shell);
      try {
        screen.waitForIdle(STILL_MS, WAIT_MS);
      } catch (TimeoutException moving) {
        // it keeps moving: what it shows now is the answer
      }
      AccessibilityNodeInfo root = null;
      for (int i = 0; i < 10 && root == null; i++) { // between two windows there is none
        if (i > 0) Thread.sleep(200);
        root = screen.getRootInActiveWindow();
      }
      if (root == null) return false;
      Class<?> displays = Class.forName("android.hardware.display.DisplayManagerGlobal");
      Object all = displays.getMethod("getInstance").invoke(null);
      Display display = (Display) displays.getMethod("getRealDisplay", int.class).invoke(all, 0);
      Point size = new Point();
      display.getRealSize(size);
      Method write = Class.forName("com.android.uiautomator.core.AccessibilityNodeInfoDumper")
          .getMethod("dumpWindowToFile", AccessibilityNodeInfo.class, File.class, int.class, int.class, int.class);
      write.invoke(null, root, to, display.getRotation(), size.x, size.y);
      return to.length() > 0;
    } finally {
      wrapper.getMethod("disconnect").invoke(shell);
    }
  }
}

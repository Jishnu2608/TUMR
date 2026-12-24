package com.tumr.mate.link

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class CrashTest {
  private fun of(text: String) = Crash.of("p", "P", text)

  @Test fun namesTheExceptionAndTheProjectsOwnLine() {
    val c = of("java.lang.IllegalStateException: no user\n\tat android.view.View.performClick(View.java:7506)\n\tat com.example.shop.Cart\$add\$1.invoke(Cart.kt:12)")
    assertEquals("IllegalStateException: no user" to "Cart.kt:12", c.reason to c.place)
  }

  @Test fun theRealCauseIsTheLastOne() {
    val c = of(
      "java.lang.RuntimeException: Unable to start activity\n\tat android.app.ActivityThread.main(ActivityThread.java:1)\n" +
        "Caused by: java.lang.NullPointerException\n\tat com.example.Main.onCreate(Main.kt:9)\n\t... 3 more",
    )
    assertEquals("NullPointerException" to "Main.kt:9", c.reason to c.place)
  }

  @Test fun whatAndroidSaysStaysAsItIs() {
    val c = of("it crashed in native code (crash)")
    assertEquals("it crashed in native code (crash)" to "", c.reason to c.details)
    assertNull(c.place)
    assertEquals("no reason known", of("").reason)
  }
}

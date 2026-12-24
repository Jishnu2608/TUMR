package com.tumr.mate.link

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import kotlin.concurrent.thread

class EventsTest {
  @get:Rule val folder = TemporaryFolder()

  @Test fun givesWhatWasNotSeenYet() {
    val e = Events(keep = 3)
    listOf(EventKind.OPENED, EventKind.DRAWN, EventKind.ERROR, EventKind.CRASHED).forEach { e.add(it, "p") }
    assertEquals(listOf(4L), e.after(3, 0).map { it.seq })
    // only the newest are kept
    assertEquals(listOf(2L, 3L, 4L), e.after(0, 0).map { it.seq })
    assertTrue(e.after(4, 0).isEmpty())
    assertNotEquals(e.run, Events().run)
  }

  @Test fun waitsForTheNextOne() {
    val e = Events()
    thread { Thread.sleep(50); e.add(EventKind.CLOSED, "p", "why") }
    val got = e.after(0, 5000).single()
    assertEquals(EventKind.CLOSED to "why", got.kind to got.text)
  }

  @Test fun aCrashNoteIsReadOnce() {
    folder.newFile("crash.txt").writeText("java.lang.IllegalStateException: boom\n")
    assertEquals("java.lang.IllegalStateException: boom", CrashNote.take(folder.root))
    assertNull(CrashNote.take(folder.root))
  }

  @Test fun findsFlutterErrors() {
    val f = FlutterErrors()
    assertNull(f.line("hello"))
    assertNull(f.line("══╡ EXCEPTION CAUGHT BY WIDGETS LIBRARY ╞═════"))
    assertNull(f.line("Bad state: boom"))
    assertNull(f.pause())
    assertEquals(3, f.line("════════")!!.lines().size)
    assertNull(f.line("[ERROR:flutter/runtime/dart_vm_initializer.cc(40)] Unhandled Exception: Bad state: late"))
    assertNull(f.line("#0      main.<anonymous closure> (package:app/main.dart:7:5)"))
    assertEquals(2, f.pause()!!.lines().size)
    assertNull(f.pause())
    assertNull(f.line("Another exception was thrown: Bad state"))
    assertEquals("Another exception was thrown: Bad state", f.line("hello"))
  }
}

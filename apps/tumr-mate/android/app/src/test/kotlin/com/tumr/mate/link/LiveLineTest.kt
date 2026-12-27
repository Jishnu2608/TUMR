package com.tumr.mate.link

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread

class LiveLineTest {
  private val lines = CopyOnWriteArrayList<Socket>()
  private val lost = AtomicInteger()
  private var pongs = true
  private var server = serve(0)
  private val line = LiveLine("localhost:${server.localPort}") { lost.incrementAndGet() }

  /** A dev server: accepts the connection, answers a ping while [pongs]. */
  private fun serve(port: Int) = ServerSocket(port).also { s ->
    thread(isDaemon = true) {
      runCatching {
        while (true) {
          val c = s.accept()
          thread(isDaemon = true) {
            runCatching {
              val head = StringBuilder()
              while (!head.endsWith("\r\n\r\n")) head.append(c.getInputStream().read().toChar())
              c.getOutputStream().write("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n".toByteArray())
              lines += c
              while (c.getInputStream().read() >= 0) if (pongs) c.getOutputStream().write(byteArrayOf(0x8a.toByte(), 0))
            }
          }
        }
      }
    }
  }

  private fun until(what: String, test: () -> Boolean) {
    val end = System.currentTimeMillis() + 12_000
    while (!test()) {
      assertTrue("no: $what", System.currentTimeMillis() < end)
      Thread.sleep(20)
    }
  }

  @After fun end() {
    line.close()
    server.close()
  }

  @Test fun aBreakIsToldOnceWhenTheProjectIsInFrontAgain() {
    line.start()
    line.front()
    until("connected") { lines.size == 1 }
    line.behind()
    lines[0].close() // the phone was locked
    until("connected again") { lines.size == 2 }
    Thread.sleep(300)
    assertEquals("not while it is behind", 0, lost.get())
    line.front()
    until("told") { lost.get() == 1 }
    Thread.sleep(4000)
    assertEquals("a good line stays", 1, lost.get())
    assertEquals(2, lines.size)
  }

  @Test fun aDeadLineThatLooksFineIsFound() {
    line.start()
    line.front()
    until("connected") { lines.size == 1 }
    Thread.sleep(500) // the server knows it a moment before the line itself does
    pongs = false
    line.behind()
    line.front()
    until("told") { lost.get() == 1 }
  }

  @Test fun aServerThatStartsAgainIsFound() {
    line.start()
    line.front()
    until("connected") { lines.size == 1 }
    val port = server.localPort
    server.close()
    lines[0].close()
    Thread.sleep(2000)
    assertEquals(0, lost.get())
    server = serve(port)
    until("told") { lost.get() == 1 }
  }
}

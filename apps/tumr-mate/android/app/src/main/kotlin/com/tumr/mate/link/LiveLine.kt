package com.tumr.mate.link

import android.util.Log
import java.io.IOException
import java.io.InputStream
import java.net.InetSocketAddress
import java.net.Socket
import java.util.concurrent.TimeUnit
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.thread
import kotlin.concurrent.withLock

/**
 * Knows whether live changes from React Native's dev server still arrive (MATE-097). React Native
 * does not connect again after its connection broke (phone locked, cable out, dev server started
 * again): saved changes then never show, without any word. This holds a connection of its own to
 * the same server and the same address; what breaks one breaks the other.
 *
 * [onLost] is called once per break, when the project is in front and the server answers again.
 */
class LiveLine(address: String, private val onLost: () -> Unit) {
  private val host = address.substringBefore(":")
  private val port = address.substringAfter(":", "80").toInt()
  private val lock = ReentrantLock()
  private val changed = lock.newCondition()
  private var front = false
  private var closed = false
  private var socket: Socket? = null

  /** When the server has last said something; asked for in [front]. */
  @Volatile private var heard = 0L

  fun start() {
    thread(name = "mate-live-line", isDaemon = true) { watch() }
  }

  /** The project is on the screen again: a connection can look fine and be dead, so ask the server. */
  fun front() {
    lock.withLock {
      front = true
      changed.signalAll()
    }
    val asked = System.nanoTime()
    val line = lock.withLock { socket } ?: return
    thread(name = "mate-live-ask", isDaemon = true) {
      runCatching { line.getOutputStream().write(PING) }.onFailure { runCatching { line.close() } }
      Thread.sleep(ANSWER_MS)
      if (heard < asked) runCatching { line.close() } // ends the read in watch()
    }
  }

  fun behind() = lock.withLock { front = false }

  fun close() = lock.withLock {
    closed = true
    runCatching { socket?.close() }
    changed.signalAll()
  }

  private fun watch() {
    var broke = false
    while (true) {
      val line = open()
      if (line != null) {
        lock.withLock { socket = line }
        if (broke) {
          lock.withLock { while (!front && !closed) changed.await() }
          if (closed) return
          Log.w("Mate", "live changes had stopped: opening the project again")
          onLost()
        }
        listen(line)
        broke = true
      }
      lock.withLock {
        socket = null
        if (!closed) changed.await(AGAIN_MS, TimeUnit.MILLISECONDS)
        if (closed) return
      }
    }
  }

  /** Returns when the connection is over. */
  private fun listen(line: Socket) {
    val bytes = ByteArray(4096)
    try {
      while (line.getInputStream().read(bytes) >= 0) heard = System.nanoTime()
    } catch (_: IOException) {
    }
    runCatching { line.close() }
  }

  private fun open(): Socket? = try {
    val line = Socket()
    line.connect(InetSocketAddress(host, port), ANSWER_MS.toInt())
    line.soTimeout = ANSWER_MS.toInt()
    line.getOutputStream().write(
      ("GET /hot HTTP/1.1\r\nHost: $host:$port\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n" +
        "Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dHVtci1tYXRlLWxpdmUtbA==\r\n\r\n").toByteArray(),
    )
    val answer = runCatching { statusLine(line.getInputStream()) }.getOrDefault("")
    if ("101" in answer) {
      line.soTimeout = 0
      line
    } else { // something else listens there
      line.close()
      null
    }
  } catch (_: IOException) { // the server is off, or the phone is not connected: later again
    null
  }

  /** Reads the whole head of the answer; returns its first line. */
  private fun statusLine(input: InputStream): String {
    val head = StringBuilder()
    while (!head.endsWith("\r\n\r\n")) {
      val b = input.read()
      if (b < 0 || head.length > 8192) throw IOException("no answer")
      head.append(b.toChar())
    }
    return head.lineSequence().first()
  }

  private companion object {
    const val ANSWER_MS = 3000L
    const val AGAIN_MS = 1500L

    /** An empty WebSocket ping with a mask of zeros; the server must answer it. */
    val PING = byteArrayOf(0x89.toByte(), 0x80.toByte(), 0, 0, 0, 0)
  }
}

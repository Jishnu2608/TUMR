package com.tumr.mate.link

import java.security.SecureRandom

/** What happened to the open project; [wire] is its name in the Mate link. */
enum class EventKind(val wire: String) {
  /** Its screen exists. */
  OPENED("opened"),

  /** It has drawn its first picture. */
  DRAWN("drawn"),

  /** It ended without an error: by TUMR, by the user or by Android (then with a text). */
  CLOSED("closed"),

  /** It ended with an error. */
  CRASHED("crashed"),

  /** It goes on after an error that TUMR cannot see otherwise. */
  ERROR("error"),

  /** What a person chose at a limit: `full` or `stay`, then the limit (MATE-040). */
  CHOICE("choice"),

  /** The person wants the project whose dev server is off: TUMR starts it ([AskPc]). */
  START("start"),
}

data class MateEvent(val seq: Long, val at: Long, val kind: EventKind, val project: String, val text: String)

/**
 * The latest events, numbered, so that TUMR can ask for what it has not seen after the connection
 * was lost. [run] differs after each start of Mate: the numbers begin again then.
 */
class Events(private val keep: Int = 200) {
  val run = randomHex(4)
  private val list = ArrayDeque<MateEvent>()
  private val lock = Object()

  @Volatile
  var last = 0L
    private set

  fun add(kind: EventKind, project: String, text: String = "") = synchronized(lock) {
    last += 1
    list.addLast(MateEvent(last, System.currentTimeMillis(), kind, project, text.take(LONGEST)))
    if (list.size > keep) list.removeFirst()
    lock.notifyAll()
  }

  /** The events after number [seq]; waits up to [waitMs] for one. */
  fun after(seq: Long, waitMs: Long): List<MateEvent> = synchronized(lock) {
    val end = System.nanoTime() + waitMs * 1_000_000
    while (last <= seq) {
      val left = (end - System.nanoTime()) / 1_000_000
      if (left <= 0) break
      lock.wait(left)
    }
    list.filter { it.seq > seq }
  }

  private companion object {
    const val LONGEST = 8000
  }
}

internal fun randomHex(bytes: Int) =
  ByteArray(bytes).also { SecureRandom().nextBytes(it) }.joinToString("") { "%02x".format(it) }

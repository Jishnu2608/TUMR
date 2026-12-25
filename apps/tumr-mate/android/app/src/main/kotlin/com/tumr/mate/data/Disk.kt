package com.tumr.mate.data

import java.io.File
import java.nio.file.Files
import java.nio.file.StandardCopyOption.ATOMIC_MOVE

/**
 * Every change to Mate's files goes through here, in steps that each happen completely or not at all:
 * Android can end Mate between any two of them (MATE-098). [before] is for the tests, which stop at
 * each step in turn.
 */
class Disk(private val before: () -> Unit = {}) {
  /** Replaces [file] with [text]. A reader sees the old text or the new one, never a part. */
  fun write(file: File, text: String) {
    val next = File(file.path + NEXT)
    before()
    next.outputStream().use {
      it.write(text.toByteArray())
      it.fd.sync() // on the disk before the name changes, also when the battery comes out
    }
    rename(next, file)
  }

  /** A rename inside one file system: quick, and never half done. A file at [to] is replaced. */
  fun rename(from: File, to: File) {
    before()
    Files.move(from.toPath(), to.toPath(), ATOMIC_MOVE)
  }

  /** Not one step: what is deleted must already be out of use. */
  fun delete(file: File) {
    before()
    file.deleteRecursively()
  }

  companion object {
    private const val NEXT = ".new"

    /** Nothing fits on the device any more. */
    fun isFull(e: Throwable): Boolean =
      generateSequence(e) { it.cause }.any { "ENOSPC" in it.message.orEmpty() || "No space left" in it.message.orEmpty() }
  }
}

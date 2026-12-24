package com.tumr.mate.link

/** A project that ended with an error, for Mate's own screen. [details] is the stack, or empty. */
data class Crash(val id: String, val name: String, val reason: String, val place: String?, val details: String) {
  companion object {
    /** Code that is never the project's own. */
    private val PLATFORM = listOf(
      "android.", "androidx.", "com.android.", "com.google.android.", "com.facebook.", "com.tumr.mate.", "dalvik.",
      "expo.", "io.flutter.", "java.", "javax.", "jdk.", "kotlin.", "kotlinx.", "libcore.", "sun.",
    )
    private val FRAME = Regex("""\s*at ([\w$.]+)\(([^()]+:\d+)\)""")

    /** [text]: an exception with its stack, or what Android said in one line. */
    fun of(id: String, name: String, text: String): Crash {
      val lines = text.lines()
      // "Unable to start activity" only wraps the real one, which comes last
      val first = lines.indexOfLast { it.startsWith("Caused by: ") }.coerceAtLeast(0)
      val exception = lines[first].removePrefix("Caused by: ")
      val type = exception.substringBefore(":")
      val reason = if (type.matches(Regex("""[\w$.]+"""))) type.substringAfterLast('.') + exception.removePrefix(type) else exception
      val own = lines.drop(first).mapNotNull(FRAME::matchEntire).firstOrNull { f -> PLATFORM.none(f.groupValues[1]::startsWith) }
      return Crash(id, name, reason.ifBlank { "no reason known" }, own?.groupValues?.get(2), if (lines.size > 1) text else "")
    }
  }
}

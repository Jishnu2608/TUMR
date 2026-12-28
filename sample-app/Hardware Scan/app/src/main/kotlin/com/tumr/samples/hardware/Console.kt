package com.tumr.samples.hardware

import androidx.compose.runtime.mutableStateListOf

/** How a line on the screen looks. */
enum class Ink { Command, Plain, Dim, Ok, Attention, Failed }

class Line(val text: String, val ink: Ink)

/** The lamp on a key. */
enum class Lamp { Off, Running, Ok, Attention, Failed }

/** What a person typed at the prompt. */
sealed interface Command {
    data object Help : Command
    data object Scan : Command
    data object Stop : Command
    data object Clear : Command
    data class Test(val id: String) : Command
    data class Unknown(val word: String) : Command
}

/** A key's name as it is typed: "Rear camera" is `rear-camera`. */
fun commandName(key: String) = key.lowercase().replace(' ', '-')

/** Reads a command; [names] gives each command name's test id. Null: nothing was typed. */
fun parse(text: String, names: Map<String, String>): Command? {
    val words = text.trim().lowercase().split(Regex("\\s+")).filter { it.isNotEmpty() }
    if (words.isEmpty()) return null
    val name = (if (words[0] == "scan") words.drop(1) else words).joinToString("-")
    return when (name) {
        "", "all" -> Command.Scan
        "help" -> Command.Help
        "stop" -> Command.Stop
        "clear" -> Command.Clear
        else -> names[name]?.let { Command.Test(it) } ?: Command.Unknown(name)
    }
}

/** Refused, switched off or not there is an answer, not a fault. */
fun lampFor(result: String) = when (result) {
    "ok" -> Lamp.Ok
    "failed" -> Lamp.Failed
    else -> Lamp.Attention
}

fun inkFor(result: String) = when (lampFor(result)) {
    Lamp.Ok -> Ink.Ok
    Lamp.Failed -> Ink.Failed
    else -> Ink.Attention
}

fun progressBar(done: Int, total: Int, width: Int = 12): String {
    val full = if (total <= 0) 0 else (done.coerceIn(0, total) * width) / total
    return "[" + "#".repeat(full) + ".".repeat(width - full) + "]"
}

/** For example `9 ok, 1 failed, 2 off`. */
fun summary(results: List<String>): String {
    val order = listOf("ok", "failed", "denied", "off", "unavailable", "cancelled")
    return results.groupingBy { it }.eachCount().toSortedMap(compareBy { order.indexOf(it) })
        .entries.joinToString { "${it.value} ${it.key}" }
}

/** The lines on the terminal's screen; old ones go. */
class Console(private val most: Int = 300) {
    val lines = mutableStateListOf<Line>()

    fun print(text: String, ink: Ink = Ink.Plain) {
        lines += Line(text, ink)
        if (lines.size > most) lines.removeRange(0, lines.size - most)
    }

    fun clear() = lines.clear()
}

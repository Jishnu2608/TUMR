package com.tumr.samples.hardware

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ConsoleTest {
    private val names = mapOf("rear-camera" to "camera_rear_photo", "nfc" to "nfc")

    @Test
    fun commandsAreRead() {
        assertNull(parse("   ", names))
        assertEquals(Command.Scan, parse("scan", names))
        assertEquals(Command.Scan, parse("Scan all", names))
        assertEquals(Command.Help, parse(" HELP ", names))
        assertEquals(Command.Stop, parse("stop", names))
        assertEquals(Command.Clear, parse("clear", names))
        for (typed in listOf("rear-camera", "Rear camera", "scan rear  camera")) {
            assertEquals(Command.Test("camera_rear_photo"), parse(typed, names))
        }
        assertEquals(Command.Unknown("radar"), parse("scan radar", names))
    }

    @Test
    fun everyKeyHasItsOwnCommand() {
        val keys = listOf("Rear camera", "NFC", "Background")
        assertEquals(listOf("rear-camera", "nfc", "background"), keys.map(::commandName))
    }

    @Test
    fun onlyAFaultIsRed() {
        assertEquals(Lamp.Ok, lampFor("ok"))
        assertEquals(Lamp.Failed, lampFor("failed"))
        for (r in listOf("denied", "off", "unavailable", "cancelled")) assertEquals(Lamp.Attention, lampFor(r))
    }

    @Test
    fun progressStaysInItsFrame() {
        assertEquals("[............]", progressBar(0, 12))
        assertEquals("[######......]", progressBar(6, 12))
        assertEquals("[############]", progressBar(20, 12))
        assertEquals("[............]", progressBar(1, 0))
    }

    @Test
    fun theSummaryCountsAndSorts() {
        assertEquals("2 ok, 1 failed, 1 off", summary(listOf("off", "ok", "failed", "ok")))
    }

    @Test
    fun oldLinesGo() {
        val c = Console(most = 3)
        repeat(5) { c.print("$it") }
        assertEquals(listOf("2", "3", "4"), c.lines.map { it.text })
        c.clear()
        assertTrue(c.lines.isEmpty())
    }
}

package com.tumr.mate.data

/** Mate is ended here. */
class Killed : RuntimeException()

/** Runs [work] with a disk that ends Mate at step 1, then again at step 2, ... until it gets through. */
fun atEveryStep(work: (kill: Int, disk: Disk) -> Boolean): Int {
  var kill = 1
  while (true) {
    var step = 0
    val finished = work(kill, Disk { if (++step == kill) throw Killed() })
    if (finished) return kill - 1
    kill++
  }
}

/** Whether [work] got through. */
fun survives(work: () -> Unit): Boolean = try {
  work()
  true
} catch (_: Killed) {
  false
}

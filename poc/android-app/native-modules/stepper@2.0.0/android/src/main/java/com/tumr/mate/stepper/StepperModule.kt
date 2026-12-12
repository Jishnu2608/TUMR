package com.tumr.mate.stepper

import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

class StepperModule : Module() {
  private var total = 0

  override fun definition() = ModuleDefinition {
    Name("Stepper")
    // breaking change against 1.0.0: `step()` became `advance(by)`
    Function("advance") { by: Int ->
      total += by
      total
    }
  }
}

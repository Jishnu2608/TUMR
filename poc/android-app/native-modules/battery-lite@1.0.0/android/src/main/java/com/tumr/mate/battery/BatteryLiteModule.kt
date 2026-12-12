package com.tumr.mate.battery

import android.content.Context
import android.os.BatteryManager
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

class BatteryLiteModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("BatteryLite")
    Function("level") {
      val manager = appContext.reactContext!!.getSystemService(Context.BATTERY_SERVICE) as BatteryManager
      manager.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)
    }
  }
}

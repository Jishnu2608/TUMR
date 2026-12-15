package com.tumr.mate.poc

import com.facebook.react.ReactPackage
import io.flutter.embedding.engine.plugins.FlutterPlugin

/** The standard Mate has no extra native parts; a custom Mate gets this file written by custom_mate.py. */
object CustomParts {
  val reactPackages: List<ReactPackage> get() = emptyList()

  fun flutterPlugins(): List<FlutterPlugin> = emptyList()

  val names = emptyList<String>()
}

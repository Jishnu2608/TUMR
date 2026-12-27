package com.tumr.mate.engine

import com.facebook.react.ReactPackage
import com.horcrux.svg.SvgPackage
import com.reactcommunity.rndatetimepicker.RNDateTimePickerPackage
import com.reactnativecommunity.asyncstorage.AsyncStoragePackage
import com.reactnativecommunity.netinfo.NetInfoPackage
import com.reactnativecommunity.slider.ReactSliderPackage
import com.reactnativecommunity.webview.RNCWebViewPackage
import com.reactnativepagerview.PagerViewPackage
import com.swmansion.gesturehandler.RNGestureHandlerPackage
import com.swmansion.reanimated.ReanimatedPackage
import com.swmansion.rnscreens.RNScreensPackage
import com.swmansion.worklets.WorkletsPackage
import com.th3rdwave.safeareacontext.SafeAreaContextPackage
import io.flutter.embedding.engine.plugins.FlutterPlugin
import org.reactnative.maskedview.RNCMaskedViewPackage

/**
 * The libraries of React Native projects in the standard Mates (settings.gradle). TMW-05: for a custom Mate
 * `tumr mate build` writes this object, with the libraries of its projects and in their versions.
 */
object LinkedParts {
  val reactPackages: List<ReactPackage>
    get() = listOf(
      AsyncStoragePackage(), NetInfoPackage(), PagerViewPackage(), ReactSliderPackage(), ReanimatedPackage(), RNCMaskedViewPackage(), RNCWebViewPackage(),
      RNDateTimePickerPackage(), RNGestureHandlerPackage(), RNScreensPackage(), SafeAreaContextPackage(), SvgPackage(), WorkletsPackage(),
    )

  /** Flutter plugins beside those of [flutterPlugins]. */
  fun flutterPlugins(): List<FlutterPlugin> = emptyList()
}

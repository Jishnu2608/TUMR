package com.tumr.mate.engine

import com.baseflow.geolocator.GeolocatorPlugin
import com.baseflow.permissionhandler.PermissionHandlerPlugin
import com.github.dart_lang.jni.JniPlugin
import com.github.dart_lang.jni_flutter.JniFlutterPlugin
import com.it_nomads.fluttersecurestorage.FlutterSecureStoragePlugin
import com.tekartik.sqflite.SqflitePlugin
import dev.fluttercommunity.plus.connectivity.ConnectivityPlugin
import dev.fluttercommunity.plus.device_info.DeviceInfoPlusPlugin
import dev.fluttercommunity.plus.packageinfo.PackageInfoPlugin
import io.flutter.embedding.engine.plugins.FlutterPlugin
import io.flutter.plugins.flutter_plugin_android_lifecycle.FlutterAndroidLifecyclePlugin
import io.flutter.plugins.imagepicker.ImagePickerPlugin
import io.flutter.plugins.sharedpreferences.SharedPreferencesPlugin
import io.flutter.plugins.urllauncher.UrlLauncherPlugin
import io.flutter.plugins.videoplayer.VideoPlayerPlugin
import io.flutter.plugins.webviewflutter.WebViewFlutterPlugin

/** The plugins of ../flutter/plugins.json (MATE-068), as Flutter's own registrant would list them in an app. */
fun flutterPlugins(): List<FlutterPlugin> = listOf(
  ConnectivityPlugin(),
  DeviceInfoPlusPlugin(),
  FlutterAndroidLifecyclePlugin(),
  FlutterSecureStoragePlugin(),
  GeolocatorPlugin(),
  ImagePickerPlugin(),
  JniPlugin(),
  JniFlutterPlugin(),
  PackageInfoPlugin(),
  PermissionHandlerPlugin(),
  SharedPreferencesPlugin(),
  SqflitePlugin(),
  UrlLauncherPlugin(),
  VideoPlayerPlugin(),
  WebViewFlutterPlugin(),
)

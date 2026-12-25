package com.tumr.mate.engine

import android.content.Context
import android.os.Bundle
import com.tumr.mate.MateApplication
import com.tumr.mate.data.Projects
import com.tumr.mate.link.FlutterErrors
import com.tumr.mate.link.OpenProject
import com.tumr.mate.link.Report
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine

/** One Flutter project in an engine of its own; its process ends with it. */
class FlutterProjectActivity : FlutterActivity() {
  private var loading: Loading? = null

  override fun provideFlutterEngine(context: Context): FlutterEngine? =
    Projects(this).find(OpenProject.idIn(intent))?.let { (application as MateApplication).flutterEngines.start(it) }

  // the default looks for a class that only a Flutter app has; the standard Mate has no plugins
  override fun configureFlutterEngine(flutterEngine: FlutterEngine) = Unit

  override fun onCreate(savedInstanceState: Bundle?) {
    OpenProject.ownWebData(OpenProject.idIn(intent))
    super.onCreate(savedInstanceState)
    Projects(this).find(OpenProject.idIn(intent))?.let { loading = Loading(this, it.name) }
    OpenProject.obey(this, OpenProject.idIn(intent))
    FlutterErrors.watch()
  }

  override fun onFlutterUiDisplayed() {
    super.onFlutterUiDisplayed()
    loading?.done()
    Report.drawn()
  }

  override fun onDestroy() {
    super.onDestroy()
    OpenProject.ended(this)
  }
}

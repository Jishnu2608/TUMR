package com.tumr.mate

import android.content.Intent
import android.os.Bundle
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import com.tumr.mate.data.Project
import com.tumr.mate.data.ProjectList
import com.tumr.mate.data.Projects
import com.tumr.mate.link.MateLink
import com.tumr.mate.link.OpenProject
import com.tumr.mate.link.Running
import com.tumr.mate.ui.AboutScreen
import com.tumr.mate.ui.HomeScreen
import com.tumr.mate.ui.MateTheme
import kotlin.concurrent.thread

class MainActivity : ComponentActivity() {
  private var list by mutableStateOf(ProjectList(emptyList(), emptyList()))
  private var busy by mutableStateOf(false)

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    // Mate's icon or its notification while a project is open: Android lays a second list over the
    // project when TUMR had started Mate. The project is what the person wants back (MATE-116).
    if (!isTaskRoot && intent.action == Intent.ACTION_MAIN && intent.hasCategory(Intent.CATEGORY_LAUNCHER)) return finish()
    enableEdgeToEdge()
    setContent {
      MateTheme {
        var about by rememberSaveable { mutableStateOf(false) }
        if (about) {
          AboutScreen { about = false }
        } else {
          HomeScreen(list, busy, ::open, ::forget, onRead = { Running.crash = null }, onAbout = { about = true })
        }
        // a crash is more important than the notices
        LaunchedEffect(Running.crash) { if (Running.crash != null) about = false }
      }
    }
  }

  override fun onStart() {
    super.onStart()
    MateLink.start(this)
  }

  // not in onStart: a project that crashes at once comes and goes before Android stops this screen
  override fun onResume() {
    super.onResume()
    list = Projects(this).all()
  }

  private fun open(project: Project) = work { OpenProject.open(this, project) }

  private fun forget(project: Project) = work { OpenProject.forget(applicationContext, project) }

  /** One thing at a time, and never on the main thread. */
  private fun work(what: () -> Unit) {
    busy = true
    thread(name = "mate-work") {
      try {
        what()
      } catch (e: Exception) { // a damaged project must not take Mate down
        Log.e("Mate", "it failed", e)
        Running.failure = e.message ?: e.javaClass.simpleName
      }
      val now = Projects(this).all()
      runOnUiThread {
        busy = false
        list = now
      }
    }
  }
}

package com.tumr.mate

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
  private var message by mutableStateOf<String?>(null)

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    enableEdgeToEdge()
    setContent {
      MateTheme {
        var about by rememberSaveable { mutableStateOf(false) }
        if (about) {
          AboutScreen { about = false }
        } else {
          HomeScreen(list, busy, message, Running.crash, ::open, onRead = { Running.crash = null }, onAbout = { about = true })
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

  private fun open(project: Project) {
    busy = true
    message = null
    thread(name = "mate-open") {
      val problem = try {
        OpenProject.open(this, project)
      } catch (e: Exception) { // a damaged project must not take Mate down
        Log.e("Mate", "opening ${project.id} failed", e)
        e.message ?: e.javaClass.simpleName
      }
      runOnUiThread {
        busy = false
        // a crash has its own card
        message = problem?.takeIf { Running.crash == null }?.let { getString(R.string.open_failed, project.name, it) }
      }
    }
  }
}

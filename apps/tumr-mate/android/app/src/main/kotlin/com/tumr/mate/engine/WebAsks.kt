package com.tumr.mate.engine

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.net.Uri
import android.webkit.PermissionRequest
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts.RequestMultiplePermissions
import androidx.activity.result.contract.ActivityResultContracts.StartActivityForResult
import com.tumr.mate.R
import com.tumr.mate.data.Memory
import com.tumr.mate.data.Project
import com.tumr.mate.data.mateDir

/**
 * What a web page asks the person for: camera, microphone, files (MATE-067). Android asks once for
 * Mate; Mate asks for each project, so that one yes does not open the camera to all others. A yes is
 * kept until the project is forgotten, a no until it is closed. Android writes the page's console to
 * the device's log, where TUMR reads it.
 */
class WebAsks(private val screen: ComponentActivity, private val project: Project) : WebChromeClient() {
  private enum class Part(val resource: String, val permission: String, val key: String) {
    CAMERA(PermissionRequest.RESOURCE_VIDEO_CAPTURE, Manifest.permission.CAMERA, "camera"),
    MICROPHONE(PermissionRequest.RESOURCE_AUDIO_CAPTURE, Manifest.permission.RECORD_AUDIO, "microphone"),
  }

  private val memory = Memory(screen.mateDir)
  private val refused = mutableSetOf<Part>()
  private var asked: PermissionRequest? = null
  private var question: AlertDialog? = null
  private var files: ValueCallback<Array<Uri>>? = null

  private val android = screen.registerForActivityResult(RequestMultiplePermissions()) { asked?.let(::answer) }
  private val picker = screen.registerForActivityResult(StartActivityForResult()) { r ->
    val several = r.data?.clipData?.let { c -> List(c.itemCount) { c.getItemAt(it).uri } }
    val chosen = several ?: listOfNotNull(r.data?.data)
    files?.onReceiveValue(chosen.takeIf { r.resultCode == Activity.RESULT_OK && it.isNotEmpty() }?.toTypedArray())
    files = null
  }

  override fun onPermissionRequest(request: PermissionRequest) {
    val parts = Part.entries.filter { it.resource in request.resources }
    val own = Uri.parse(project.url)
    // a page of somebody else inside the project's page gets nothing
    if (parts.isEmpty() || request.origin.host != own.host || request.origin.port != own.port || parts.any { it in refused }) return request.deny()
    asked = request
    if (memory.allowed(project.id).containsAll(parts.map { it.key })) return permissions(request, parts)
    val text = if (parts.size > 1) R.string.asks_both else if (parts[0] == Part.CAMERA) R.string.asks_camera else R.string.asks_microphone
    question = AlertDialog.Builder(screen)
      .setMessage(screen.getString(text, project.name))
      .setPositiveButton(R.string.allow) { _, _ ->
        memory.allow(project.id, parts.mapTo(HashSet()) { it.key })
        permissions(request, parts)
      }
      .setNegativeButton(R.string.refuse) { _, _ ->
        refused += parts
        request.deny()
      }
      .setOnCancelListener { request.deny() }
      .show()
  }

  private fun permissions(request: PermissionRequest, parts: List<Part>) {
    if (parts.all(::has)) answer(request) else android.launch(parts.map { it.permission }.toTypedArray())
  }

  private fun has(p: Part) = screen.checkSelfPermission(p.permission) == PERMISSION_GRANTED

  private fun answer(request: PermissionRequest) {
    asked = null
    val parts = Part.entries.filter { it.resource in request.resources }
    if (parts.all(::has)) request.grant(parts.map { it.resource }.toTypedArray()) else request.deny()
  }

  /** The page does not wait any more. */
  override fun onPermissionRequestCanceled(request: PermissionRequest) {
    if (asked == request) asked = null
    question?.dismiss()
  }

  override fun onShowFileChooser(page: WebView, answer: ValueCallback<Array<Uri>>, wanted: FileChooserParams): Boolean {
    files?.onReceiveValue(null)
    files = answer
    val several = wanted.mode == FileChooserParams.MODE_OPEN_MULTIPLE
    return try {
      picker.launch(wanted.createIntent().putExtra(Intent.EXTRA_ALLOW_MULTIPLE, several))
      true
    } catch (_: ActivityNotFoundException) {
      files = null
      false
    }
  }
}

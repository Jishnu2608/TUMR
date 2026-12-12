package com.tumr.matetest

import android.app.Activity
import android.os.Bundle
import android.util.Log
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.credentials.CredentialManager
import androidx.credentials.CredentialManagerCallback
import androidx.credentials.GetCredentialRequest
import androidx.credentials.GetCredentialResponse
import androidx.credentials.exceptions.GetCredentialException
import com.google.android.libraries.identity.googleid.GetSignInWithGoogleOption
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage

/** POC-16: push messages and Google sign-in, in Preview and in Full. Shows and logs no personal data. */
class MainActivity : Activity() {
  private lateinit var push: TextView
  private lateinit var sign: TextView

  override fun onCreate(state: Bundle?) {
    super.onCreate(state)
    push = TextView(this).apply { text = "Push: not used"; setTextIsSelectable(true) }
    sign = TextView(this).apply { text = "Sign-in: not used" }
    val root = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setPadding(40, 320, 40, 40) }
    root.addView(TextView(this).apply { text = "Package: $packageName" })
    root.addView(Button(this).apply { text = "Push token"; setOnClickListener { token() } })
    root.addView(push)
    root.addView(Button(this).apply { text = "Sign in with Google"; setOnClickListener { signIn() } })
    root.addView(sign)
    setContentView(root)
    Log.i("Check", "CHECK google-test opened")
  }

  private fun report(key: String, view: TextView, label: String, result: String, shown: String = result) {
    view.text = "$label: $shown"
    Log.i("Check", "CHECK google-test $key $result")
  }

  /** The token is an address for test messages to this installation. It is shown, not logged. */
  private fun token() = try {
    FirebaseMessaging.getInstance().token.addOnCompleteListener {
      if (it.isSuccessful) openFileOutput("push-token.txt", 0).use { f -> f.write(it.result.toByteArray()) } // for the test message
      if (it.isSuccessful) report("push", push, "Push", "ok", it.result) else report("push", push, "Push", "failed ${it.exception}")
    }
  } catch (e: Exception) {
    report("push", push, "Push", "failed $e")
  }

  private fun signIn() {
    val id = resources.getIdentifier("default_web_client_id", "string", "com.tumr.matetest").let { if (it == 0) "" else getString(it) }
    try {
      val request = GetCredentialRequest.Builder().addCredentialOption(GetSignInWithGoogleOption.Builder(id).build()).build()
      CredentialManager.create(this).getCredentialAsync(this, request, null, mainExecutor, object : CredentialManagerCallback<GetCredentialResponse, GetCredentialException> {
        override fun onResult(result: GetCredentialResponse) = report("google-sign-in", sign, "Sign-in", "ok")
        override fun onError(e: GetCredentialException) = report("google-sign-in", sign, "Sign-in", "failed ${e.javaClass.simpleName} ${e.message}")
      })
    } catch (e: Exception) {
      report("google-sign-in", sign, "Sign-in", "failed $e")
    }
  }
}

class Push : FirebaseMessagingService() {
  override fun onMessageReceived(message: RemoteMessage) {
    Log.i("Check", "CHECK google-test push-message ok")
  }
}

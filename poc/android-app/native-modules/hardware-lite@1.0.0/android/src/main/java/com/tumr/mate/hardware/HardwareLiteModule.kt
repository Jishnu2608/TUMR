package com.tumr.mate.hardware

import android.annotation.SuppressLint
import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.location.LocationManager
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Handler
import android.os.Looper
import android.os.Process
import expo.modules.kotlin.Promise
import expo.modules.kotlin.exception.CodedException
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

/** POC-07: the least a React Native project needs to prove that it reaches hardware. Saves nothing. */
@SuppressLint("MissingPermission")
class HardwareLiteModule : Module() {
  private val context: Context get() = appContext.reactContext!!
  private val main = Handler(Looper.getMainLooper())
  private var camera: CameraDevice? = null
  private var held: AudioRecord? = null

  override fun definition() = ModuleDefinition {
    Name("HardwareLite")

    AsyncFunction("openCamera") { promise: Promise ->
      val manager = context.getSystemService(CameraManager::class.java)
      manager.openCamera(manager.cameraIdList.first(), object : CameraDevice.StateCallback() {
        override fun onOpened(device: CameraDevice) {
          camera = device
          promise.resolve("open")
        }

        override fun onDisconnected(device: CameraDevice) = device.close()

        override fun onError(device: CameraDevice, error: Int) {
          device.close()
          promise.reject(CodedException("camera error $error"))
        }
      }, main)
    }

    Function("closeCamera") {
      camera?.close()
      camera = null
    }

    AsyncFunction("recordSecond") {
      val rate = 16000
      val recorder = AudioRecord(MediaRecorder.AudioSource.MIC, rate, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, rate * 2)
      val samples = ShortArray(rate)
      try {
        recorder.startRecording()
        recorder.read(samples, 0, samples.size)
      } finally {
        recorder.release()
      }
    }

    // POC-09: a careless module. It never stops recording, not even when its project is closed
    Function("holdMicrophone") {
      held = AudioRecord(MediaRecorder.AudioSource.MIC, 16000, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, 32000).apply { startRecording() }
    }

    // POC-09: what a crash in C++ does: the process gets a SIGSEGV
    Function("crashNatively") { Process.sendSignal(Process.myPid(), 11) }

    AsyncFunction("sensorEvent") { promise: Promise ->
      val manager = context.getSystemService(SensorManager::class.java)
      manager.registerListener(object : SensorEventListener {
        override fun onSensorChanged(event: SensorEvent) {
          manager.unregisterListener(this)
          promise.resolve("event")
        }

        override fun onAccuracyChanged(sensor: Sensor, accuracy: Int) = Unit
      }, manager.getDefaultSensor(Sensor.TYPE_ACCELEROMETER), SensorManager.SENSOR_DELAY_UI)
    }

    Function("locationOn") { context.getSystemService(LocationManager::class.java).isLocationEnabled }
  }
}

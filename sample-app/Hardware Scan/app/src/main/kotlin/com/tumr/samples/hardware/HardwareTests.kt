package com.tumr.samples.hardware

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.bluetooth.BluetoothManager
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanResult
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.ImageFormat
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.location.LocationManager
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.AudioTrack
import android.media.ImageReader
import android.media.MediaRecorder
import android.media.MediaRecorder.AudioSource
import android.nfc.NfcAdapter
import android.os.Build
import android.os.CancellationSignal
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.util.Size
import android.view.Surface
import java.io.File
import java.util.concurrent.Executor
import kotlin.math.abs
import kotlin.math.sin

/** How a test ends: result and detail (see [reportLine]). */
typealias Done = (result: String, detail: String) -> Unit

/**
 * A test, the permissions it needs and whether any one of them is enough. [key] is the name on its
 * key; [waits]: a person has to do something, so "Scan all" leaves it out.
 */
class HwTest(
    val id: String,
    val key: String,
    val label: String,
    val permissions: List<String>,
    val anyPermission: Boolean = false,
    val waits: Boolean = false,
    val run: (Activity, Done) -> Unit,
)

private val main = Handler(Looper.getMainLooper())

private fun Context.exec(): Executor = mainExecutor

/** Every test the app offers, in screen order. */
fun allTests(): List<HwTest> = listOf(
    HwTest("camera_rear_photo", "Rear camera", "Rear camera: photo", listOf(Manifest.permission.CAMERA)) { a, d ->
        photo(a, CameraCharacteristics.LENS_FACING_BACK, d)
    },
    HwTest("camera_front_photo", "Front camera", "Front camera: photo", listOf(Manifest.permission.CAMERA)) { a, d ->
        photo(a, CameraCharacteristics.LENS_FACING_FRONT, d)
    },
    HwTest("camera_video", "Video", "Rear camera: 2 s video", listOf(Manifest.permission.CAMERA)) { a, d -> video(a, d) },
    HwTest("flashlight", "Flashlight", "Flashlight: 1 s", emptyList()) { a, d -> torch(a, d) },
    HwTest("mic_record", "Microphone", "Microphone: record 2 s, play back", listOf(Manifest.permission.RECORD_AUDIO)) { a, d ->
        mic(a, d)
    },
    HwTest("audio_playback", "Speaker", "Speaker: 1 s tone", emptyList()) { _, d -> tone(d) },
    HwTest("biometric", "Biometric", "Biometric prompt", emptyList(), waits = true) { a, d -> biometric(a, d) },
    HwTest(
        "location", "Location",
        "Location: one fix",
        listOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION),
        anyPermission = true,
    ) { a, d -> location(a, d) },
    HwTest(
        "background_location", "Background",
        "Background location: ask",
        listOf(Manifest.permission.ACCESS_BACKGROUND_LOCATION),
        waits = true,
    ) { _, d -> d("ok", "background location granted") },
    HwTest("contacts_undeclared", "Contacts", "Contacts: read (permission not declared)", emptyList()) { a, d ->
        contacts(a, d)
    },
    HwTest("sensors", "Sensors", "Sensors: 2 s of readings", emptyList()) { a, d -> sensors(a, d) },
    HwTest(
        "bluetooth_scan", "Bluetooth",
        "Bluetooth LE: 5 s scan",
        if (Build.VERSION.SDK_INT >= 31) listOf(Manifest.permission.BLUETOOTH_SCAN)
        else listOf(Manifest.permission.ACCESS_FINE_LOCATION),
    ) { a, d -> bleScan(a, d) },
    HwTest("nfc", "NFC", "NFC: hold a tag (15 s)", emptyList(), waits = true) { a, d -> nfc(a, d) },
    HwTest("vibration", "Vibration", "Vibration: 0.3 s", emptyList()) { a, d -> vibrate(a, d) },
    HwTest(
        "notification", "Notification",
        "Notification: post one",
        if (Build.VERSION.SDK_INT >= 33) listOf(Manifest.permission.POST_NOTIFICATIONS) else emptyList(),
    ) { a, d -> notify(a, d) },
)

// ---- camera --------------------------------------------------------------------------------

private fun cameraFacing(cm: CameraManager, facing: Int): String? =
    cm.cameraIdList.firstOrNull { cm.getCameraCharacteristics(it).get(CameraCharacteristics.LENS_FACING) == facing }

private fun closest(sizes: Array<Size>?, w: Int, h: Int): Size? =
    sizes?.minByOrNull { abs(it.width * it.height - w * h) }

/** Opens a camera on its own thread; [onOpened] gets the device and the thread's handler. */
@SuppressLint("MissingPermission") // asked for before the test runs
private fun openCamera(
    ctx: Context,
    id: String,
    done: Done,
    onOpened: (CameraDevice, Handler, () -> Unit) -> Unit,
) {
    val cm = ctx.getSystemService(CameraManager::class.java)
    val thread = HandlerThread("tumr-camera").apply { start() }
    val h = Handler(thread.looper)
    var device: CameraDevice? = null
    var finished = false
    val close = {
        device?.close()
        thread.quitSafely()
    }
    val finish: Done = { r, detail ->
        if (!finished) {
            finished = true
            close()
            main.post { done(r, detail) }
        }
    }
    try {
        cm.openCamera(id, object : CameraDevice.StateCallback() {
            override fun onOpened(cam: CameraDevice) {
                device = cam
                onOpened(cam, h) { finish("ok", "") }
            }

            override fun onDisconnected(cam: CameraDevice) = finish("failed", "camera disconnected (another app took it)")
            override fun onError(cam: CameraDevice, error: Int) = finish("failed", "camera error $error")
        }, h)
    } catch (e: Exception) {
        finish("failed", "cannot open the camera: ${e.message}")
    }
}

private fun photo(a: Activity, facing: Int, done: Done) {
    val cm = a.getSystemService(CameraManager::class.java)
    val id = cameraFacing(cm, facing) ?: return done("unavailable", "no camera facing that way")
    val map = cm.getCameraCharacteristics(id).get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
    val size = closest(map?.getOutputSizes(ImageFormat.JPEG), 1280, 960)
        ?: return done("failed", "the camera lists no JPEG size")
    val reader = ImageReader.newInstance(size.width, size.height, ImageFormat.JPEG, 1)
    var result = "ok" to ""
    openCamera(a, id, { r, d ->
        reader.close()
        if (r == "ok") done(result.first, result.second) else done(r, d)
    }) { cam, h, finish ->
        reader.setOnImageAvailableListener({ r ->
            r.acquireLatestImage()?.use { img ->
                result = "ok" to "photo ${size.width}x${size.height}, ${img.planes[0].buffer.remaining()} bytes, not saved"
            }
            finish()
        }, h)
        val outputs = listOf(OutputConfiguration(reader.surface))
        cam.createCaptureSession(
            SessionConfiguration(SessionConfiguration.SESSION_REGULAR, outputs, { h.post(it) },
                object : CameraCaptureSession.StateCallback() {
                    override fun onConfigured(s: CameraCaptureSession) {
                        val req = cam.createCaptureRequest(CameraDevice.TEMPLATE_STILL_CAPTURE)
                        req.addTarget(reader.surface)
                        s.capture(req.build(), null, h)
                    }

                    override fun onConfigureFailed(s: CameraCaptureSession) {
                        result = "failed" to "capture session refused"
                        finish()
                    }
                }),
        )
    }
}

private fun video(a: Activity, done: Done) {
    val cm = a.getSystemService(CameraManager::class.java)
    val id = cameraFacing(cm, CameraCharacteristics.LENS_FACING_BACK)
        ?: return done("unavailable", "no rear camera")
    val map = cm.getCameraCharacteristics(id).get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
    val size = closest(map?.getOutputSizes(MediaRecorder::class.java), 1280, 720)
        ?: return done("failed", "the camera lists no video size")
    val file = File(a.cacheDir, "tumr-video-test.mp4")
    val rec = if (Build.VERSION.SDK_INT >= 31) MediaRecorder(a) else @Suppress("DEPRECATION") MediaRecorder()
    try {
        rec.setVideoSource(MediaRecorder.VideoSource.SURFACE)
        rec.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
        rec.setVideoEncoder(MediaRecorder.VideoEncoder.H264)
        rec.setVideoSize(size.width, size.height)
        rec.setVideoFrameRate(30)
        rec.setVideoEncodingBitRate(2_000_000)
        rec.setOutputFile(file)
        rec.prepare()
    } catch (e: Exception) {
        rec.release()
        return done("failed", "the video recorder refused: ${e.message}")
    }
    var result = "failed" to "no video"
    openCamera(a, id, { r, d ->
        rec.release()
        val bytes = file.length()
        file.delete()
        if (r == "ok") done(result.first, result.second.replace("{bytes}", bytes.toString())) else done(r, d)
    }) { cam, h, finish ->
        val surface: Surface = rec.surface
        cam.createCaptureSession(
            SessionConfiguration(SessionConfiguration.SESSION_REGULAR, listOf(OutputConfiguration(surface)), { h.post(it) },
                object : CameraCaptureSession.StateCallback() {
                    override fun onConfigured(s: CameraCaptureSession) {
                        val req = cam.createCaptureRequest(CameraDevice.TEMPLATE_RECORD)
                        req.addTarget(surface)
                        s.setRepeatingRequest(req.build(), null, h)
                        rec.start()
                        h.postDelayed({
                            result = try {
                                rec.stop()
                                "ok" to "video ${size.width}x${size.height}, 2 s, {bytes} bytes, deleted (no sound)"
                            } catch (e: Exception) {
                                "failed" to "recording stopped with an error: ${e.message}"
                            }
                            s.close()
                            finish()
                        }, 2000)
                    }

                    override fun onConfigureFailed(s: CameraCaptureSession) {
                        result = "failed" to "capture session refused"
                        finish()
                    }
                }),
        )
    }
}

private fun torch(a: Activity, done: Done) {
    val cm = a.getSystemService(CameraManager::class.java)
    val id = cm.cameraIdList.firstOrNull {
        cm.getCameraCharacteristics(it).get(CameraCharacteristics.FLASH_INFO_AVAILABLE) == true
    } ?: return done("unavailable", "no camera with a flash")
    try {
        cm.setTorchMode(id, true)
        main.postDelayed({
            try {
                cm.setTorchMode(id, false)
                done("ok", "torch on for 1 s, then off")
            } catch (e: Exception) {
                done("failed", "could not switch the torch off: ${e.message}")
            }
        }, 1000)
    } catch (e: Exception) {
        done("failed", "torch refused (camera in use?): ${e.message}")
    }
}

// ---- audio ---------------------------------------------------------------------------------

private const val RATE = 16_000

private fun play(samples: ShortArray, count: Int) {
    val track = AudioTrack.Builder()
        .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).build())
        .setAudioFormat(
            AudioFormat.Builder().setSampleRate(RATE).setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                .setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build(),
        )
        .setTransferMode(AudioTrack.MODE_STATIC)
        .setBufferSizeInBytes(count * 2)
        .build()
    track.write(samples, 0, count)
    track.play()
    main.postDelayed({ track.release() }, count * 1000L / RATE + 300)
}

@SuppressLint("MissingPermission") // asked for before the test runs
private fun mic(a: Activity, done: Done) {
    if (!a.packageManager.hasSystemFeature(PackageManager.FEATURE_MICROPHONE)) {
        return done("unavailable", "no microphone")
    }
    Thread {
        val min = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
        val rec = try {
            AudioRecord(AudioSource.MIC, RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, min * 4)
        } catch (e: Exception) {
            main.post { done("failed", "the microphone refused: ${e.message}") }
            return@Thread
        }
        if (rec.state != AudioRecord.STATE_INITIALIZED) {
            rec.release()
            main.post { done("failed", "the microphone could not start (in use by another app?)") }
            return@Thread
        }
        val buf = ShortArray(RATE * 2)
        rec.startRecording()
        var n = 0
        while (n < buf.size) {
            val r = rec.read(buf, n, buf.size - n)
            if (r <= 0) break
            n += r
        }
        rec.stop()
        rec.release()
        val peak = (0 until n).maxOfOrNull { abs(buf[it].toInt()) } ?: 0
        play(buf, n)
        // silence (all zeros) is what Android gives when the mic privacy toggle is on
        val detail = "recorded ${n * 1000 / RATE} ms, peak level $peak of 32767, played back, not saved" +
            if (peak == 0) " (silent: the microphone may be blocked in quick settings)" else ""
        main.post { done(if (peak == 0) "failed" else "ok", detail) }
    }.start()
}

private fun tone(done: Done) {
    val n = RATE
    val s = ShortArray(n) { (sin(2 * Math.PI * 440 * it / RATE) * 8000).toInt().toShort() }
    try {
        play(s, n)
        done("ok", "440 Hz tone for 1 s on the media stream (listen on the phone)")
    } catch (e: Exception) {
        done("failed", "audio output refused: ${e.message}")
    }
}

// ---- biometric -----------------------------------------------------------------------------

private fun biometric(a: Activity, done: Done) {
    if (Build.VERSION.SDK_INT >= 30) {
        val bm = a.getSystemService(BiometricManager::class.java)
        when (bm.canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_WEAK)) {
            BiometricManager.BIOMETRIC_ERROR_NO_HARDWARE -> return done("unavailable", "no biometric hardware")
            BiometricManager.BIOMETRIC_ERROR_HW_UNAVAILABLE -> return done("failed", "biometric hardware busy or unavailable")
            BiometricManager.BIOMETRIC_ERROR_NONE_ENROLLED ->
                return done("off", "no fingerprint or face enrolled on the phone")
            else -> {}
        }
    }
    var attempts = 0
    val prompt = BiometricPrompt.Builder(a)
        .setTitle("TUMR hardware test")
        .setSubtitle("Touch the sensor or look at the phone")
        .setNegativeButton("Cancel", a.exec()) { _, _ -> }
        .build()
    reportLine("biometric", "started", "prompt shown")
    prompt.authenticate(CancellationSignal(), a.exec(), object : BiometricPrompt.AuthenticationCallback() {
        override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) =
            done("ok", "authenticated after ${attempts + 1} attempt(s) (no biometric data read)")

        override fun onAuthenticationFailed() {
            attempts++
            reportLine("biometric", "started", "attempt $attempts not recognised")
        }

        override fun onAuthenticationError(code: Int, msg: CharSequence) {
            val r = when (code) {
                BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED, BiometricPrompt.BIOMETRIC_ERROR_CANCELED -> "cancelled"
                BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT, BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT_PERMANENT -> "failed"
                else -> "failed"
            }
            done(r, "error $code: $msg")
        }
    })
}

// ---- location ------------------------------------------------------------------------------

@SuppressLint("MissingPermission") // asked for before the test runs
private fun location(a: Activity, done: Done) {
    val lm = a.getSystemService(LocationManager::class.java)
    if (!lm.isLocationEnabled) return done("off", "location is switched off on the phone")
    val precise = a.checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED
    val kind = if (precise) "precise" else "approximate"
    val provider = when {
        Build.VERSION.SDK_INT >= 31 && lm.hasProvider(LocationManager.FUSED_PROVIDER) -> LocationManager.FUSED_PROVIDER
        precise && lm.isProviderEnabled(LocationManager.GPS_PROVIDER) -> LocationManager.GPS_PROVIDER
        else -> LocationManager.NETWORK_PROVIDER
    }
    reportLine("location", "started", "asking $provider for one $kind fix")
    if (Build.VERSION.SDK_INT >= 30) {
        lm.getCurrentLocation(provider, CancellationSignal(), a.exec()) { loc ->
            if (loc == null) done("failed", "no fix from $provider (indoors? try near a window)")
            else done("ok", "$kind fix from ${loc.provider}, accuracy ${loc.accuracy.toInt()} m (coordinates not logged)")
        }
    } else {
        @Suppress("DEPRECATION")
        lm.requestSingleUpdate(provider, { loc ->
            done("ok", "$kind fix from ${loc.provider}, accuracy ${loc.accuracy.toInt()} m (coordinates not logged)")
        }, Looper.getMainLooper())
    }
}

// ---- a permission the app forgot to declare (USB-503 case 3) -------------------------------

private fun contacts(a: Activity, done: Done) {
    try {
        a.contentResolver.query(
            android.provider.ContactsContract.Contacts.CONTENT_URI,
            arrayOf(android.provider.ContactsContract.Contacts._ID),
            null,
            null,
            null,
        )?.use { done("ok", "read ${it.count} contact row(s) (nothing kept)") }
            ?: done("failed", "no contacts provider")
    } catch (e: SecurityException) {
        done("denied", "READ_CONTACTS is not declared in the manifest: ${e.message?.take(120)}")
    }
}

// ---- sensors -------------------------------------------------------------------------------

private fun sensors(a: Activity, done: Done) {
    val sm = a.getSystemService(SensorManager::class.java)
    val wanted = listOf(
        Sensor.TYPE_ACCELEROMETER to "accelerometer",
        Sensor.TYPE_GYROSCOPE to "gyroscope",
        Sensor.TYPE_MAGNETIC_FIELD to "magnetometer",
        Sensor.TYPE_LIGHT to "light",
        Sensor.TYPE_PROXIMITY to "proximity",
        Sensor.TYPE_PRESSURE to "barometer",
    )
    val counts = mutableMapOf<String, Int>()
    val listeners = mutableListOf<SensorEventListener>()
    val missing = mutableListOf<String>()
    for ((type, name) in wanted) {
        val s = sm.getDefaultSensor(type)
        if (s == null) {
            missing += name
            continue
        }
        counts[name] = 0
        val l = object : SensorEventListener {
            override fun onSensorChanged(e: SensorEvent) {
                counts[name] = (counts[name] ?: 0) + 1
            }

            override fun onAccuracyChanged(s: Sensor, accuracy: Int) {}
        }
        sm.registerListener(l, s, SensorManager.SENSOR_DELAY_GAME, main)
        listeners += l
    }
    if (counts.isEmpty()) return done("unavailable", "none of the sensors exist")
    main.postDelayed({
        listeners.forEach { sm.unregisterListener(it) }
        val parts = counts.map { (k, v) -> "$k $v" }
        // light and proximity only report changes, so 0 events is not a failure
        val silent = counts.filter { it.value == 0 && it.key in setOf("accelerometer", "gyroscope", "magnetometer") }
        val detail = "events in 2 s: ${parts.joinToString()}" +
            (if (missing.isNotEmpty()) "; not on this phone: ${missing.joinToString()}" else "")
        done(if (silent.isEmpty()) "ok" else "failed", detail)
    }, 2000)
}

// ---- radios --------------------------------------------------------------------------------

@SuppressLint("MissingPermission") // asked for before the test runs
private fun bleScan(a: Activity, done: Done) {
    val adapter = a.getSystemService(BluetoothManager::class.java)?.adapter
        ?: return done("unavailable", "no Bluetooth")
    if (!a.packageManager.hasSystemFeature(PackageManager.FEATURE_BLUETOOTH_LE)) {
        return done("unavailable", "no Bluetooth LE")
    }
    if (!adapter.isEnabled) return done("off", "Bluetooth is switched off on the phone")
    val scanner = adapter.bluetoothLeScanner ?: return done("failed", "no LE scanner")
    val seen = mutableSetOf<String>()
    var error = 0
    val cb = object : ScanCallback() {
        override fun onScanResult(callbackType: Int, result: ScanResult) {
            seen += result.device.address
        }

        override fun onScanFailed(errorCode: Int) {
            error = errorCode
        }
    }
    scanner.startScan(cb)
    reportLine("bluetooth_scan", "started", "scanning 5 s")
    main.postDelayed({
        scanner.stopScan(cb)
        if (error != 0) done("failed", "scan failed, code $error")
        else done("ok", "${seen.size} device(s) nearby in 5 s (addresses and names not logged)")
    }, 5000)
}

private fun nfc(a: Activity, done: Done) {
    val adapter = NfcAdapter.getDefaultAdapter(a) ?: return done("unavailable", "no NFC")
    if (!adapter.isEnabled) return done("off", "NFC is switched off on the phone")
    var got = false
    val flags = NfcAdapter.FLAG_READER_NFC_A or NfcAdapter.FLAG_READER_NFC_B or
        NfcAdapter.FLAG_READER_NFC_F or NfcAdapter.FLAG_READER_NFC_V
    adapter.enableReaderMode(a, { tag ->
        if (!got) {
            got = true
            val techs = tag.techList.joinToString { it.substringAfterLast('.') }
            main.post {
                adapter.disableReaderMode(a)
                done("ok", "tag read, technologies: $techs (tag ID not logged)")
            }
        }
    }, flags, null)
    reportLine("nfc", "started", "hold a tag or card to the back of the phone for 15 s")
    main.postDelayed({
        if (!got) {
            got = true
            adapter.disableReaderMode(a)
            done("cancelled", "no tag within 15 s")
        }
    }, 15_000)
}

// ---- vibration and notifications -----------------------------------------------------------

private fun vibrate(a: Activity, done: Done) {
    val v: Vibrator = if (Build.VERSION.SDK_INT >= 31) {
        a.getSystemService(VibratorManager::class.java).defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        a.getSystemService(Vibrator::class.java)
    }
    if (!v.hasVibrator()) return done("unavailable", "no vibrator")
    v.vibrate(VibrationEffect.createOneShot(300, VibrationEffect.DEFAULT_AMPLITUDE))
    done("ok", "vibrated 0.3 s (feel it on the phone; silent mode or touch-vibration settings may mute it)")
}

private fun notify(a: Activity, done: Done) {
    val nm = a.getSystemService(NotificationManager::class.java)
    if (!nm.areNotificationsEnabled()) return done("off", "notifications for this app are switched off on the phone")
    nm.createNotificationChannel(NotificationChannel("tumr-test", "TUMR test", NotificationManager.IMPORTANCE_DEFAULT))
    val n = Notification.Builder(a, "tumr-test")
        .setSmallIcon(android.R.drawable.ic_dialog_info)
        .setContentTitle("TUMR hardware test")
        .setContentText("This notification came from the test app.")
        .setAutoCancel(true)
        .build()
    nm.notify(1, n)
    done("ok", "posted one notification (look at the phone's shade)")
}

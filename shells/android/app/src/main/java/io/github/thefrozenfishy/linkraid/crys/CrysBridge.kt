package io.github.thefrozenfishy.linkraid.crys

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Path
import android.util.Log
import android.view.Display
import android.view.WindowInsets
import android.view.WindowManager
import com.google.android.gms.tasks.Tasks
import com.google.mlkit.vision.common.InputImage
import com.google.mlkit.vision.text.TextRecognition
import com.google.mlkit.vision.text.latin.TextRecognizerOptions
import io.github.thefrozenfishy.linkraid.RunLog
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference

/**
 * What the crys reader's Rust side calls back into (by name and JNI signature, see
 * shells/android/rust/src/crys.rs). All methods are called on the worker thread running
 * [CrysNative.run] and may block.
 */
class CrysBridge(
    private val service: AccessibilityService,
    /** Makes the crys overlay touch-transparent (true) or not around each gesture. */
    private val passThrough: (Boolean) -> Unit,
    private val output: File,
    private val onInfo: (String) -> Unit,
    /** Called after every kioku with the number of kioku in the file so far. */
    private val onProgress: (Int) -> Unit,
) {
    private val callbacks = Executors.newSingleThreadExecutor()
    private val recognizer by lazy { TextRecognition.getClient(TextRecognizerOptions.DEFAULT_OPTIONS) }

    /** 8-byte header (u32 LE width, height) + RGBA pixels; null if no screenshot could be taken. */
    /** When the last screenshot was taken, and how far apart this device lets them be (learned). */
    private var lastShotMs = 0L
    private var intervalMs = 340L

    fun capture(): ByteArray? {
        repeat(6) {
            // Asking too early fails with code 3 and costs a retry; wait out the interval instead.
            val wait = lastShotMs + intervalMs - System.currentTimeMillis()
            if (wait > 0) Thread.sleep(wait)
            val latch = CountDownLatch(1)
            val out = AtomicReference<ByteArray?>(null)
            val abandoned = AtomicBoolean(false)
            val err = AtomicInteger(-1)
            service.takeScreenshot(Display.DEFAULT_DISPLAY, callbacks, object : AccessibilityService.TakeScreenshotCallback {
                override fun onSuccess(result: AccessibilityService.ScreenshotResult) {
                    try {
                        val hw = Bitmap.wrapHardwareBuffer(result.hardwareBuffer, result.colorSpace)
                        if (hw != null && !abandoned.get()) {
                            val bmp = hw.copy(Bitmap.Config.ARGB_8888, false)
                            hw.recycle()
                            val buf = ByteBuffer.allocate(8 + bmp.width * bmp.height * 4).order(ByteOrder.LITTLE_ENDIAN)
                            buf.putInt(bmp.width)
                            buf.putInt(bmp.height)
                            bmp.copyPixelsToBuffer(buf) // ARGB_8888 is RGBA in memory
                            bmp.recycle()
                            out.set(buf.array())
                        }
                    } catch (e: Throwable) { // OutOfMemoryError too: don't let a callback kill the app
                        warn("screenshot conversion failed", e)
                    } finally {
                        result.hardwareBuffer.close()
                        latch.countDown()
                    }
                }

                override fun onFailure(errorCode: Int) {
                    err.set(errorCode)
                    latch.countDown()
                }
            })
            if (!latch.await(5, TimeUnit.SECONDS)) abandoned.set(true)
            // getAndSet(null): system_server keeps the callback (and so `out`) reachable over binder
            // until its own GC runs, which leaked every 10 MB screenshot until the app ran out of memory.
            out.getAndSet(null)?.let {
                lastShotMs = System.currentTimeMillis()
                return it
            }
            if (err.get() == AccessibilityService.ERROR_TAKE_SCREENSHOT_INTERVAL_TIME_SHORT) {
                intervalMs = (intervalMs + 120).coerceAtMost(1500)
                RunLog.line("D", "screenshot too soon, spacing them ${intervalMs} ms apart")
            } else {
                RunLog.line("W", "screenshot attempt ${it + 1} failed (code ${err.get()})")
                Thread.sleep(600)
            }
        }
        return null
    }

    /** Gestures pass through the overlay (it must never swallow the reader's own taps). */
    private fun gesture(path: Path, durationMs: Long): Boolean {
        passThrough(true)
        try {
            return dispatch(path, durationMs)
        } finally {
            passThrough(false)
        }
    }

    private fun dispatch(path: Path, durationMs: Long): Boolean {
        val latch = CountDownLatch(1)
        val ok = AtomicBoolean(false)
        val g = GestureDescription.Builder()
            .addStroke(GestureDescription.StrokeDescription(path, 0, durationMs))
            .build()
        val sent = service.dispatchGesture(g, object : AccessibilityService.GestureResultCallback() {
            override fun onCompleted(gestureDescription: GestureDescription?) {
                ok.set(true)
                latch.countDown()
            }

            override fun onCancelled(gestureDescription: GestureDescription?) {
                latch.countDown()
            }
        }, null)
        if (!sent) {
            RunLog.line("W", "gesture was not dispatched")
            return false
        }
        latch.await(durationMs + 3000, TimeUnit.MILLISECONDS)
        if (!ok.get()) RunLog.line("W", "gesture was cancelled")
        return ok.get()
    }

    private fun warn(what: String, e: Throwable) {
        Log.w(TAG, what, e)
        RunLog.line("W", "$what: ${Log.getStackTraceString(e)}")
    }

    fun tap(x: Float, y: Float): Boolean = gesture(Path().apply { moveTo(x, y) }, 60)

    /**
     * Drag, then keep the finger still for a moment before lifting, so the list stops where the
     * drag ended instead of coasting. (This used to be a short tap at the end of the drag, which on
     * Bebe-O'-Lantern's Stock panel landed on her EX crys and opened its popup, ending the run.)
     */
    fun swipe(x: Float, y0: Float, y1: Float, ms: Int): Boolean {
        passThrough(true)
        try {
            val drag = GestureDescription.StrokeDescription(
                Path().apply { moveTo(x, y0); lineTo(x, y1) }, 0, ms.toLong(), true,
            )
            if (!dispatchStroke(drag, ms.toLong())) return false
            // same finger, not moving: no speed left at release, so no fling
            val hold = drag.continueStroke(Path().apply { moveTo(x, y1) }, 0, HOLD_MS, false)
            return dispatchStroke(hold, HOLD_MS)
        } finally {
            passThrough(false)
        }
    }

    private fun dispatchStroke(stroke: GestureDescription.StrokeDescription, durationMs: Long): Boolean {
        val latch = CountDownLatch(1)
        val ok = AtomicBoolean(false)
        val g = GestureDescription.Builder().addStroke(stroke).build()
        val sent = service.dispatchGesture(g, object : AccessibilityService.GestureResultCallback() {
            override fun onCompleted(gestureDescription: GestureDescription?) {
                ok.set(true)
                latch.countDown()
            }

            override fun onCancelled(gestureDescription: GestureDescription?) {
                latch.countDown()
            }
        }, null)
        if (!sent) {
            RunLog.line("W", "gesture was not dispatched")
            return false
        }
        latch.await(durationMs + 3000, TimeUnit.MILLISECONDS)
        if (!ok.get()) RunLog.line("W", "gesture was cancelled")
        return ok.get()
    }

    /** JSON [{"t": text, "r": [x0, y0, x1, y1]}] in image pixels. */
    fun ocrLines(rgba: ByteArray, w: Int, h: Int): String {
        var bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        bmp.copyPixelsFromBuffer(ByteBuffer.wrap(rgba))
        // ML Kit needs at least 32x32; pad small crops with their corner colour
        if (w < 32 || h < 32) {
            val padded = Bitmap.createBitmap(maxOf(w, 32), maxOf(h, 32), Bitmap.Config.ARGB_8888)
            Canvas(padded).apply {
                drawColor(bmp.getPixel(0, 0))
                drawBitmap(bmp, 0f, 0f, null)
            }
            bmp.recycle()
            bmp = padded
        }
        val arr = JSONArray()
        try {
            val text = Tasks.await(recognizer.process(InputImage.fromBitmap(bmp, 0)), 15, TimeUnit.SECONDS)
            for (block in text.textBlocks) {
                for (line in block.lines) {
                    val r = line.boundingBox ?: continue
                    arr.put(JSONObject().put("t", line.text).put("r", JSONArray().put(r.left).put(r.top).put(r.right).put(r.bottom)))
                }
            }
        } catch (e: Exception) {
            warn("OCR failed", e)
        } finally {
            bmp.recycle()
        }
        return arr.toString()
    }

    /** Display-cutout inset in px; the game keeps its UI this far from both short edges. */
    fun safeInset(): Float {
        val wm = service.getSystemService(WindowManager::class.java) ?: return 0f
        val insets = wm.currentWindowMetrics.windowInsets.getInsetsIgnoringVisibility(WindowInsets.Type.displayCutout())
        return maxOf(insets.left, insets.right).toFloat()
    }

    fun log(level: Int, msg: String) {
        RunLog.line(arrayOf("D", "I", "W", "E").getOrElse(level) { "E" }, msg)
        when (level) {
            0 -> Log.d(TAG, msg)
            1 -> {
                Log.i(TAG, msg)
                onInfo(msg)
            }
            2 -> Log.w(TAG, msg)
            else -> {
                Log.e(TAG, msg)
                onInfo(msg)
            }
        }
    }

    fun saveResult(json: String) {
        CrysStore.write(output, json)
        onProgress(try { JSONObject(json).length() } catch (e: Exception) { 0 })
    }

    fun httpGet(url: String): String? = try {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 10_000
        c.readTimeout = 15_000
        try {
            if (c.responseCode == 200) c.inputStream.bufferedReader().use { it.readText() } else null
        } finally {
            c.disconnect()
        }
    } catch (e: Exception) {
        null
    }

    fun close() {
        callbacks.shutdown()
        recognizer.close()
    }

    companion object {
        const val TAG = "CrysReader"

        /** How long a swipe holds still at its end before lifting (see [swipe]). */
        const val HOLD_MS = 250L
    }
}

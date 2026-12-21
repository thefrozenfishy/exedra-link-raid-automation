package io.github.thefrozenfishy.linkraid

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
import org.json.JSONArray
import org.json.JSONObject
import android.content.ContentValues
import android.os.Environment
import android.provider.MediaStore
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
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
 * What the Rust kernel calls back into (by name and JNI signature, see shells/android/rust).
 * All methods are called on the worker thread running [Native.run] and may block.
 */
class Bridge(
    private val service: AccessibilityService,
    /** Makes the bot's overlay touch-transparent (true) or not around each gesture. */
    private val passThrough: (Boolean) -> Unit,
    /** Info/warn/error lines, for the panel. */
    private val onInfo: (Int, String) -> Unit,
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

    /** The Android back button: what the PC version's right click does in the game. */
    fun back(): Boolean = service.performGlobalAction(AccessibilityService.GLOBAL_ACTION_BACK)

    /**
     * A slow drag. Unlike the crys reader there is no tap at the end to stop the list: on the
     * join list that tap could land on a Join button. 800 ms drags barely coast.
     */
    fun swipe(x: Float, y0: Float, y1: Float, ms: Int): Boolean =
        gesture(Path().apply { moveTo(x, y0); lineTo(x, y1) }, ms.toLong())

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
                onInfo(level, msg)
            }
            2 -> {
                Log.w(TAG, msg)
                onInfo(level, msg)
            }
            else -> {
                Log.e(TAG, msg)
                onInfo(level, msg)
            }
        }
    }

    /**
     * Gold drops, EX drops, the daily reward: Pictures/LinkRaid/<tag>/<time>.png (gallery).
     * A [tag] ending in .png is the file itself, replaced each time (debug step screenshots,
     * Pictures/LinkRaid/debug/steps/<w>x<h>/<STATE>.png).
     */
    fun saveImage(rgba: ByteArray, w: Int, h: Int, tag: String) {
        try {
            val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
            bmp.copyPixelsFromBuffer(ByteBuffer.wrap(rgba))
            val fixed = tag.endsWith(".png")
            val dir = if (fixed) tag.substringBeforeLast('/', "") else tag
            val name = if (fixed) tag.substringAfterLast('/')
            else SimpleDateFormat("yyyy-MM-dd'T'HH-mm-ss", Locale.ROOT).format(Date()) + ".png"
            val relPath = "${Environment.DIRECTORY_PICTURES}/LinkRaid/$dir"
            val resolver = service.contentResolver
            if (fixed) {
                // MediaStore never overwrites (it would add "NAME (1).png"): drop the old one first.
                // Works for files this install made; after a reinstall the old file may stay.
                try {
                    resolver.delete(
                        MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
                        "${MediaStore.Images.Media.RELATIVE_PATH}=? AND ${MediaStore.Images.Media.DISPLAY_NAME}=?",
                        arrayOf("$relPath/", name),
                    )
                } catch (e: Exception) {
                    RunLog.line("D", "could not replace $relPath/$name: $e")
                }
            }
            val values = ContentValues().apply {
                put(MediaStore.Images.Media.DISPLAY_NAME, name)
                put(MediaStore.Images.Media.MIME_TYPE, "image/png")
                put(MediaStore.Images.Media.RELATIVE_PATH, relPath)
            }
            val uri = resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values)
            if (uri != null) resolver.openOutputStream(uri)?.use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
            bmp.recycle()
            RunLog.line("I", "saved $relPath/$name")
        } catch (e: Throwable) {
            warn("could not save the $tag screenshot", e)
        }
    }

    /** A text file in the app's storage (the PvP no-fight list and log), null if missing. */
    fun loadText(name: String): String? = try {
        java.io.File(service.filesDir, name).let { if (it.exists()) it.readText() else null }
    } catch (e: Exception) {
        null
    }

    fun saveText(name: String, text: String) {
        Store.write(java.io.File(service.filesDir, name), text)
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
        const val TAG = "LinkRaid"
    }
}

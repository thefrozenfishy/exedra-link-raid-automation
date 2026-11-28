package io.github.thefrozenfishy.crysreader

import android.accessibilityservice.AccessibilityService
import android.annotation.SuppressLint
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import org.json.JSONObject
import java.io.File
import kotlin.math.abs

/**
 * Takes the screenshots and performs the taps (accessibility service: no screen-recording prompt,
 * no "display over other apps" permission), and shows the control panel in the top-left corner of
 * the game, an area the reader never reads or taps.
 *
 * The panel can be minimised (the ◀ button, or swipe it to the left) to a small tab at the left
 * edge showing a spinner and the number of kioku read; tap or swipe the tab right to open it again.
 */
class CrysService : AccessibilityService() {
    private val main = Handler(Looper.getMainLooper())
    private var root: FrameLayout? = null
    private lateinit var panel: LinearLayout
    private lateinit var pill: LinearLayout
    private lateinit var status: TextView
    private lateinit var count: TextView
    private lateinit var pillCount: TextView
    private lateinit var pillIcon: TextView
    private lateinit var spinner: ProgressBar
    private lateinit var primary: Button
    private lateinit var stop: Button
    private lateinit var share: Button
    private lateinit var lp: WindowManager.LayoutParams

    private var worker: Thread? = null
    private var paused = false
    private var minimised = false
    private var kioku = 0
    private var lastFile: File? = null

    private enum class State { IDLE, RUNNING, DONE }

    private var state = State.IDLE

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
        installCrashLog()
        showOverlay()
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {}

    override fun onInterrupt() {}

    override fun onDestroy() {
        if (worker != null) Native.stop()
        root?.let { getSystemService(WindowManager::class.java)?.removeView(it) }
        root = null
        instance = null
        super.onDestroy()
    }

    /** Uncaught Kotlin/Java exceptions go into the run log before the app dies. */
    private fun installCrashLog() {
        val prev = Thread.getDefaultUncaughtExceptionHandler()
        if (prev is CrashLogger) return
        Thread.setDefaultUncaughtExceptionHandler(CrashLogger(prev))
    }

    private class CrashLogger(val prev: Thread.UncaughtExceptionHandler?) : Thread.UncaughtExceptionHandler {
        override fun uncaughtException(t: Thread, e: Throwable) {
            RunLog.line("E", "CRASH in thread ${t.name}: ${Log.getStackTraceString(e)}")
            RunLog.close()
            prev?.uncaughtException(t, e)
        }
    }

    private fun dp(v: Int): Int =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics).toInt()

    private fun button(label: String, onClick: () -> Unit) = Button(this).apply {
        text = label
        isAllCaps = false
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
        minHeight = 0
        minimumHeight = 0
        minWidth = 0
        minimumWidth = 0
        setPadding(dp(10), dp(4), dp(10), dp(4))
        setOnClickListener { onClick() }
    }

    private fun panelBg(left: Boolean) = GradientDrawable().apply {
        val r = dp(10).toFloat()
        // the minimised tab sits flush against the left edge: round only its right corners
        cornerRadii = if (left) floatArrayOf(0f, 0f, r, r, r, r, 0f, 0f) else floatArrayOf(r, r, r, r, r, r, r, r)
        setColor(Color.argb(200, 20, 20, 28))
    }

    private fun white(size: Float) = TextView(this).apply {
        setTextColor(Color.WHITE)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
    }

    /** Horizontal swipe on [v]: left calls [onLeft], right calls [onRight]; a tap calls [onTap]. */
    @SuppressLint("ClickableViewAccessibility")
    private fun swipeable(v: View, onLeft: () -> Unit, onRight: () -> Unit, onTap: (() -> Unit)?) {
        var x0 = 0f
        var y0 = 0f
        v.setOnTouchListener { _, e ->
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    x0 = e.rawX
                    y0 = e.rawY
                    true
                }
                MotionEvent.ACTION_UP -> {
                    val dx = e.rawX - x0
                    val dy = e.rawY - y0
                    when {
                        dx < -dp(30) && abs(dx) > abs(dy) -> onLeft()
                        dx > dp(30) && abs(dx) > abs(dy) -> onRight()
                        abs(dx) < dp(10) && abs(dy) < dp(10) -> onTap?.invoke()
                    }
                    true
                }
                else -> true
            }
        }
    }

    private fun showOverlay() {
        if (root != null) return
        status = white(12f).apply {
            maxWidth = dp(220)
            maxLines = 3
        }
        count = white(11f).apply { alpha = 0.8f }
        val minimise = button("◀") { setMinimised(true) }
        primary = button("Start") { onPrimary() }
        stop = button("Stop") {
            Native.stop()
            status.text = "Stopping after this step..."
        }
        share = button("Share") { lastFile?.let { Store.share(this, it) } }
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            addView(primary)
            addView(stop)
            addView(share)
            addView(minimise)
        }
        panel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(8), dp(6), dp(8), dp(6))
            background = panelBg(false)
            addView(status)
            addView(count)
            addView(row)
        }
        swipeable(panel, onLeft = { setMinimised(true) }, onRight = {}, onTap = null)

        spinner = ProgressBar(this, null, android.R.attr.progressBarStyleSmall).apply {
            isIndeterminate = true
            indeterminateTintList = ColorStateList.valueOf(Color.WHITE)
            layoutParams = LinearLayout.LayoutParams(dp(16), dp(16)).apply { gravity = Gravity.CENTER_VERTICAL }
        }
        pillIcon = white(13f).apply { gravity = Gravity.CENTER_VERTICAL }
        pillCount = white(13f).apply {
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(6), 0, 0, 0)
        }
        pill = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(dp(8), dp(6), dp(10), dp(6))
            background = panelBg(true)
            addView(spinner)
            addView(pillIcon)
            addView(pillCount)
            visibility = View.GONE
        }
        swipeable(pill, onLeft = {}, onRight = { setMinimised(false) }, onTap = { setMinimised(false) })

        val frame = FrameLayout(this).apply {
            addView(panel)
            addView(pill)
        }
        lp = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = dp(4)
            y = dp(4)
        }
        getSystemService(WindowManager::class.java)?.addView(frame, lp)
        root = frame
        setState(State.IDLE)
    }

    private fun setMinimised(m: Boolean) {
        minimised = m
        panel.visibility = if (m) View.GONE else View.VISIBLE
        pill.visibility = if (m) View.VISIBLE else View.GONE
        lp.x = if (m) 0 else dp(4)
        lp.y = if (m) dp(48) else dp(4)
        root?.let { getSystemService(WindowManager::class.java)?.updateViewLayout(it, lp) }
        refreshCount()
    }

    private fun refreshCount() {
        count.text = if (state == State.IDLE) "" else "$kioku kioku read"
        count.visibility = if (state == State.IDLE) View.GONE else View.VISIBLE
        pillCount.text = if (state == State.IDLE) "Crys" else "$kioku"
        val running = state == State.RUNNING && !paused
        spinner.visibility = if (running) View.VISIBLE else View.GONE
        pillIcon.visibility = if (running) View.GONE else View.VISIBLE
        pillIcon.text = when {
            state == State.RUNNING -> "⏸"
            state == State.DONE -> "✓"
            else -> "▶"
        }
    }

    private fun setState(s: State, text: String? = null) {
        state = s
        when (s) {
            State.IDLE -> {
                status.text = text ?: "Open a kioku's Crystalis tab, then Start"
                primary.text = "Start"
                stop.visibility = View.GONE
                share.visibility = View.GONE
            }
            State.RUNNING -> {
                status.text = text ?: "Starting..."
                primary.text = if (paused) "Resume" else "Pause"
                stop.visibility = View.VISIBLE
                share.visibility = View.GONE
            }
            State.DONE -> {
                status.text = text ?: "Done"
                primary.text = "OK"
                stop.visibility = View.GONE
                share.visibility = if (lastFile?.exists() == true) View.VISIBLE else View.GONE
            }
        }
        refreshCount()
    }

    private fun onPrimary() {
        when (state) {
            State.IDLE -> startRun()
            State.RUNNING -> {
                paused = !paused
                Native.setPaused(paused)
                RunLog.line("I", if (paused) "paused" else "resumed")
                setState(State.RUNNING, if (paused) "Paused" else status.text.toString())
            }
            State.DONE -> setState(State.IDLE)
        }
    }

    private fun startRun() {
        if (worker != null) return
        val continueName = Store.output(this)
        val file = if (continueName.isNotEmpty() && File(Store.dir(this), continueName).exists()) {
            File(Store.dir(this), continueName)
        } else {
            Store.nextFile(this)
        }
        val existing = if (file.exists()) file.readText() else ""
        val version = try {
            packageManager.getPackageInfo(packageName, 0).versionName ?: "apk"
        } catch (e: Exception) {
            "apk"
        }
        val options = JSONObject()
            .put("skip_crys", Store.skipCrys(this))
            .put("sleep", Store.speed(this).toDouble())
            .put("version", "apk-$version")
            .toString()
        lastFile = file
        paused = false
        kioku = if (file.exists()) Store.kiokuCount(file) else 0
        RunLog.start(this, "apk-$version")
        RunLog.line("I", "options $options, output ${file.name} ($kioku kioku already in it)")
        // continue this file next time too, so a stopped run can be resumed
        Store.setOutput(this, file.name)
        setState(State.RUNNING, "Reading into ${file.name}...")
        val bridge = Bridge(
            this,
            file,
            onInfo = { msg -> main.post { if (state == State.RUNNING && !paused) status.text = msg } },
            onProgress = { n -> main.post { kioku = n; refreshCount() } },
        )
        // The image work runs in Rust on this thread; give it a big stack (Java threads get ~1 MB).
        worker = Thread(null, {
            val result = try {
                JSONObject(Native.run(bridge, options, existing))
            } catch (e: Throwable) {
                RunLog.line("E", "run failed: ${Log.getStackTraceString(e)}")
                JSONObject().put("ok", false).put("error", e.toString())
            }
            RunLog.line("I", "result $result")
            RunLog.close()
            bridge.close()
            main.post {
                worker = null
                kioku = result.optInt("kioku", kioku)
                val text = when {
                    !result.optBoolean("ok") -> "Stopped: ${result.optString("error")}"
                    result.optBoolean("stopped") -> "Stopped. $kioku kioku saved in ${file.name}"
                    else -> "Done! $kioku kioku saved in ${file.name}"
                }
                setState(State.DONE, text)
            }
        }, "crys-reader", 64L shl 20).apply { start() }
    }

    companion object {
        /** Set while the service is enabled (MainActivity shows the setup state from it). */
        @Volatile
        var instance: CrysService? = null
    }
}

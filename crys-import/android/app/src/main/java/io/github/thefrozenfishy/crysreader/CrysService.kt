package io.github.thefrozenfishy.crysreader

import android.accessibilityservice.AccessibilityService
import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.content.Context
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
import android.view.animation.DecelerateInterpolator
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import org.json.JSONObject
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.hypot

/**
 * Takes the screenshots and performs the taps (accessibility service: no screen-recording prompt,
 * no "display over other apps" permission), and shows the controls over the game.
 *
 * Two forms:
 * - the panel (status + Start/Pause/Stop/Share), always opened in the top-left corner, an area the
 *   reader never reads or taps;
 * - the bubble: a small circle with a spinner and the number of kioku read. Drag it anywhere; on
 *   release it snaps to the nearest left/right edge (the cutout/edge strips the reader doesn't use).
 *   Tap it to open the panel. Start minimises to the bubble.
 *
 * The overlay is made touch-transparent while the reader's own taps and swipes run, so it can never
 * swallow them. Screenshots do include it, which is why it lives at the edges.
 */
class CrysService : AccessibilityService() {
    private val main = Handler(Looper.getMainLooper())
    private var root: FrameLayout? = null
    private lateinit var panel: LinearLayout
    private lateinit var bubble: FrameLayout
    private lateinit var status: TextView
    private lateinit var count: TextView
    private lateinit var bubbleCount: TextView
    private lateinit var bubbleIcon: TextView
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

    /** True while a run is going (MainActivity won't edit the output file then). */
    val running: Boolean get() = worker != null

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
        root?.let { wm()?.removeView(it) }
        root = null
        instance = null
        super.onDestroy()
    }

    private fun wm() = getSystemService(WindowManager::class.java)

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

    // ------------------------------------------------------------------ touch pass-through

    /**
     * Called by [Bridge] around every tap/swipe: while [through] is true the overlay ignores touches,
     * so a gesture landing on it reaches the game. Blocks (briefly) until the window has updated.
     */
    fun passThrough(through: Boolean) {
        val done = CountDownLatch(1)
        main.post {
            val r = root
            if (r != null) {
                lp.flags = if (through) lp.flags or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE
                else lp.flags and WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE.inv()
                wm()?.updateViewLayout(r, lp)
            }
            done.countDown()
        }
        done.await(500, TimeUnit.MILLISECONDS)
    }

    // ------------------------------------------------------------------ views

    private fun dp(v: Int): Int =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics).toInt()

    private val bg = Color.argb(215, 22, 22, 32)

    private fun button(label: String, onClick: () -> Unit) = Button(this).apply {
        text = label
        isAllCaps = false
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
        setTextColor(Color.WHITE)
        minHeight = 0
        minimumHeight = 0
        minWidth = 0
        minimumWidth = 0
        setPadding(dp(14), dp(6), dp(14), dp(6))
        background = GradientDrawable().apply {
            cornerRadius = dp(16).toFloat()
            setColor(Color.argb(255, 70, 70, 96))
        }
        layoutParams = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT,
            LinearLayout.LayoutParams.WRAP_CONTENT,
        ).apply { marginEnd = dp(6) }
        setOnClickListener { onClick() }
    }

    private fun white(size: Float) = TextView(this).apply {
        setTextColor(Color.WHITE)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
    }

    private fun prefs() = getSharedPreferences("overlay", Context.MODE_PRIVATE)

    private fun screenW() = wm()?.currentWindowMetrics?.bounds?.width() ?: resources.displayMetrics.widthPixels
    private fun screenH() = wm()?.currentWindowMetrics?.bounds?.height() ?: resources.displayMetrics.heightPixels

    private val bubbleSize get() = dp(50)

    /** Bubble position: left or right edge, and y. */
    private fun bubbleX() = if (prefs().getBoolean("right", false)) screenW() - bubbleSize else 0
    private fun bubbleY() = prefs().getInt("y", dp(64)).coerceIn(0, maxOf(0, screenH() - bubbleSize))

    /** Drag the window by [v]; a touch that doesn't move is a tap. On release the bubble snaps to an edge. */
    @SuppressLint("ClickableViewAccessibility")
    private fun draggable(v: View, onTap: () -> Unit) {
        var rx = 0f
        var ry = 0f
        var x0 = 0
        var y0 = 0
        var dragging = false
        v.setOnTouchListener { _, e ->
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    rx = e.rawX
                    ry = e.rawY
                    x0 = lp.x
                    y0 = lp.y
                    dragging = false
                }
                MotionEvent.ACTION_MOVE -> {
                    val dx = e.rawX - rx
                    val dy = e.rawY - ry
                    if (!dragging && hypot(dx, dy) > dp(8)) dragging = true
                    if (dragging) {
                        lp.x = (x0 + dx).toInt().coerceIn(0, maxOf(0, screenW() - v.width))
                        lp.y = (y0 + dy).toInt().coerceIn(0, maxOf(0, screenH() - v.height))
                        root?.let { wm()?.updateViewLayout(it, lp) }
                    }
                }
                MotionEvent.ACTION_UP -> if (dragging) snap(v) else onTap()
                MotionEvent.ACTION_CANCEL -> if (dragging) snap(v)
            }
            true
        }
    }

    private fun snap(v: View) {
        val right = lp.x + v.width / 2 > screenW() / 2
        prefs().edit().putBoolean("right", right).putInt("y", lp.y).apply()
        val target = if (right) screenW() - v.width else 0
        ValueAnimator.ofInt(lp.x, target).apply {
            duration = 180
            interpolator = DecelerateInterpolator()
            addUpdateListener {
                lp.x = it.animatedValue as Int
                root?.let { r -> wm()?.updateViewLayout(r, lp) }
            }
            start()
        }
    }

    private fun showOverlay() {
        if (root != null) return

        // ---- panel
        status = white(13f).apply {
            maxWidth = dp(240)
            maxLines = 3
        }
        count = white(11f).apply {
            alpha = 0.75f
            setPadding(0, dp(2), 0, dp(6))
        }
        primary = button("Start") { onPrimary() }
        stop = button("Stop") {
            Native.stop()
            status.text = "Stopping after this step..."
        }
        share = button("Share") { lastFile?.let { Store.share(this, it) } }
        val minimise = button("—") { setMinimised(true) }
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            addView(primary)
            addView(stop)
            addView(share)
            addView(minimise)
        }
        panel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(12), dp(12), dp(12))
            background = GradientDrawable().apply {
                cornerRadius = dp(24).toFloat()
                setColor(bg)
            }
            elevation = dp(6).toFloat()
            addView(status)
            addView(count)
            addView(row)
        }

        // ---- bubble
        spinner = ProgressBar(this, null, android.R.attr.progressBarStyleSmall).apply {
            isIndeterminate = true
            indeterminateTintList = ColorStateList.valueOf(Color.WHITE)
            layoutParams = LinearLayout.LayoutParams(dp(18), dp(18)).apply { gravity = Gravity.CENTER_HORIZONTAL }
        }
        bubbleIcon = white(14f).apply { gravity = Gravity.CENTER }
        bubbleCount = white(10f).apply { gravity = Gravity.CENTER }
        val inner = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            addView(spinner)
            addView(bubbleIcon)
            addView(bubbleCount)
        }
        bubble = FrameLayout(this).apply {
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(bg)
                setStroke(dp(2), Color.argb(160, 255, 255, 255))
            }
            elevation = dp(6).toFloat()
            addView(inner, FrameLayout.LayoutParams(bubbleSize, bubbleSize, Gravity.CENTER))
            layoutParams = FrameLayout.LayoutParams(bubbleSize, bubbleSize)
            visibility = View.GONE
        }
        draggable(bubble) { setMinimised(false) }

        val frame = FrameLayout(this).apply {
            // room for the shadows
            setPadding(dp(4), dp(4), dp(4), dp(4))
            clipToPadding = false
            addView(panel)
            addView(bubble)
        }
        lp = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL or
                WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = dp(4)
            y = dp(4)
        }
        wm()?.addView(frame, lp)
        root = frame
        setState(State.IDLE)
    }

    private fun setMinimised(m: Boolean) {
        minimised = m
        panel.visibility = if (m) View.GONE else View.VISIBLE
        bubble.visibility = if (m) View.VISIBLE else View.GONE
        root?.setPadding(if (m) 0 else dp(4), if (m) 0 else dp(4), if (m) 0 else dp(4), if (m) 0 else dp(4))
        if (m) {
            lp.x = bubbleX()
            lp.y = bubbleY()
        } else {
            lp.x = dp(4)
            lp.y = dp(4)
        }
        root?.let { wm()?.updateViewLayout(it, lp) }
        refreshCount()
    }

    private fun refreshCount() {
        count.text = "$kioku kioku read"
        count.visibility = if (state == State.IDLE) View.GONE else View.VISIBLE
        val running = state == State.RUNNING && !paused
        spinner.visibility = if (running) View.VISIBLE else View.GONE
        bubbleIcon.visibility = if (running) View.GONE else View.VISIBLE
        bubbleIcon.text = when (state) {
            State.RUNNING -> "⏸"
            State.DONE -> "✓"
            State.IDLE -> "▶"
        }
        bubbleCount.text = if (state == State.IDLE) "" else "$kioku"
        bubbleCount.visibility = if (state == State.IDLE) View.GONE else View.VISIBLE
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
        setMinimised(true)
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

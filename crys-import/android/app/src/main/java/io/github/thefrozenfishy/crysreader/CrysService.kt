package io.github.thefrozenfishy.crysreader

import android.accessibilityservice.AccessibilityService
import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.res.ColorStateList
import android.graphics.PixelFormat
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
import kotlin.math.abs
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
 *   Tap it to open the panel. Start minimises to the bubble. While dragging, a ✕ target appears at
 *   the bottom; dropping the bubble on it closes the overlay (and stops a run). Opening the app's
 *   "Open the game" / "Show the panel" brings it back.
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
    private lateinit var openApp: Button
    private lateinit var lp: WindowManager.LayoutParams
    private lateinit var p: Palette
    private var closeTarget: FrameLayout? = null
    private lateinit var closeLp: WindowManager.LayoutParams

    private var worker: Thread? = null
    private var paused = false
    private var minimised = false
    private var kioku = 0
    private var lastFile: File? = null

    private enum class State { IDLE, RUNNING, DONE }

    private var state = State.IDLE

    /** True while a run is going (MainActivity won't edit the output file then). */
    val running: Boolean get() = worker != null

    /** False after the bubble was dropped on ✕. */
    val overlayShown: Boolean get() = root != null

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
        hideOverlay()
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

    private fun button(label: String, accent: Boolean = false, onClick: () -> Unit) =
        Look.button(this, p, label, accent, small = true, onClick = onClick).apply {
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { marginEnd = dp(6) }
        }

    private fun white(size: Float) = TextView(this).apply {
        setTextColor(p.text)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
    }

    private fun prefs() = getSharedPreferences("overlay", Context.MODE_PRIVATE)

    private fun screenW() = wm()?.currentWindowMetrics?.bounds?.width() ?: resources.displayMetrics.widthPixels
    private fun screenH() = wm()?.currentWindowMetrics?.bounds?.height() ?: resources.displayMetrics.heightPixels

    private val bubbleSize get() = dp(50)

    /** Bubble position: left or right edge, and y. */
    private fun bubbleX() = if (prefs().getBoolean("right", false)) screenW() - bubbleSize else 0
    private fun bubbleY() = freeY(prefs().getInt("y", dp(64)), prefs().getBoolean("right", false))

    /**
     * Bands of the screen height (fractions) the bubble must not cover, per edge: on the left the
     * Stock screen's three equipped-crys slots (y 0.35 / 0.48 / 0.61, regions_crys.toml, plus their
     * size), on the right the back button (y 0.05) and the kioku screen's SET button (y 0.43).
     * A bubble there would be in the screenshots the reader checks and in the way of its taps.
     */
    private val avoidLeft = listOf(0.26f to 0.70f)
    private val avoidRight = listOf(0.0f to 0.11f, 0.36f to 0.50f)

    /** The nearest y to [y] where the bubble covers none of its edge's bands. */
    private fun freeY(y: Int, right: Boolean): Int {
        val h = screenH()
        val size = bubbleSize
        val gap = dp(6)
        val bands = (if (right) avoidRight else avoidLeft).map { (a, b) -> (a * h).toInt() to (b * h).toInt() }
        fun hits(t: Int) = bands.any { (a, b) -> t < b && t + size > a }
        val yy = y.coerceIn(0, maxOf(0, h - size))
        if (!hits(yy)) return yy
        return bands
            .flatMap { (a, b) -> listOf(a - size - gap, b + gap) }
            .map { it.coerceIn(0, maxOf(0, h - size)) }
            .filter { !hits(it) }
            .minByOrNull { abs(it - yy) } ?: yy
    }

    /** Where the panel was dragged to (it opens in the top-left corner until moved). */
    private var panelX = -1
    private var panelY = -1

    /**
     * Drag the window by [v]; a touch that doesn't move is a tap. The bubble ([isBubble]) snaps to
     * an edge on release and can be dropped on the ✕ target; the panel stays where it's put.
     * Buttons inside the panel keep their own clicks (only touches on its background drag).
     */
    @SuppressLint("ClickableViewAccessibility")
    private fun draggable(v: View, isBubble: Boolean, onTap: () -> Unit) {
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
                    if (!dragging && hypot(dx, dy) > dp(8)) {
                        dragging = true
                        if (isBubble) showCloseTarget()
                    }
                    if (dragging) {
                        val w = root?.width ?: v.width
                        val h = root?.height ?: v.height
                        lp.x = (x0 + dx).toInt().coerceIn(0, maxOf(0, screenW() - w))
                        lp.y = (y0 + dy).toInt().coerceIn(0, maxOf(0, screenH() - h))
                        root?.let { wm()?.updateViewLayout(it, lp) }
                        if (isBubble) highlightClose(overClose(v))
                    }
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> when {
                    dragging && isBubble -> drop(v)
                    dragging -> {
                        panelX = lp.x
                        panelY = lp.y
                    }
                    e.actionMasked == MotionEvent.ACTION_UP -> onTap()
                }
            }
            true
        }
    }

    private fun drop(v: View) {
        val close = overClose(v)
        hideCloseTarget()
        if (close) closeOverlay() else snap(v)
    }

    // ---- the ✕ target shown at the bottom while the bubble is dragged

    private val closeSize get() = dp(64)

    private fun showCloseTarget() {
        if (closeTarget != null) return
        val x = white(22f).apply {
            text = "✕"
            gravity = Gravity.CENTER
        }
        val label = white(11f).apply {
            text = "Close"
            gravity = Gravity.CENTER
        }
        val inner = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            addView(x)
            addView(label)
        }
        val t = FrameLayout(this).apply {
            background = Look.oval(this@CrysService, p.overlay, p.borderStrong)
            elevation = dp(6).toFloat()
            addView(inner, FrameLayout.LayoutParams(closeSize, closeSize, Gravity.CENTER))
        }
        closeLp = WindowManager.LayoutParams(
            closeSize,
            closeSize,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL
            y = dp(28)
        }
        wm()?.addView(t, closeLp)
        closeTarget = t
        closeHot = false
        t.alpha = 0f
        t.animate().alpha(1f).setDuration(150).start()
    }

    private fun hideCloseTarget() {
        closeTarget?.let { wm()?.removeView(it) }
        closeTarget = null
    }

    /** Is the dragged bubble's centre close to the ✕ target? */
    private fun overClose(v: View): Boolean {
        if (closeTarget == null) return false
        val bx = lp.x + v.width / 2f
        val by = lp.y + v.height / 2f
        val tx = screenW() / 2f
        val ty = screenH() - dp(28) - closeSize / 2f
        return hypot(bx - tx, by - ty) < dp(70)
    }

    private var closeHot = false

    private fun highlightClose(on: Boolean) {
        val t = closeTarget ?: return
        if (on != closeHot) {
            closeHot = on
            val scale = if (on) 1.2f else 1f
            t.animate().scaleX(scale).scaleY(scale).setDuration(100).start()
            t.background = Look.oval(this, if (on) p.danger else p.overlay, if (on) p.danger else p.borderStrong)
        }
    }

    /** Back to the Crys Reader app (results, sharing, settings); the overlay closes. */
    private fun openApp() {
        hideOverlay()
        startActivity(
            Intent(this, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_REORDER_TO_FRONT),
        )
    }

    /** Dropped on ✕: stop a run and remove the overlay until the app shows it again. */
    private fun closeOverlay() {
        if (worker != null) {
            Native.setPaused(false)
            Native.stop()
            RunLog.line("I", "overlay closed, stopping")
        }
        hideOverlay()
    }

    fun hideOverlay() {
        hideCloseTarget()
        root?.let { wm()?.removeView(it) }
        root = null
    }

    /** To the nearest side edge, and up/down out of the bands the reader needs ([freeY]). */
    private fun snap(v: View) {
        val right = lp.x + v.width / 2 > screenW() / 2
        val x0 = lp.x
        val y0 = lp.y
        val tx = if (right) screenW() - v.width else 0
        val ty = freeY(lp.y, right)
        prefs().edit().putBoolean("right", right).putInt("y", ty).apply()
        ValueAnimator.ofFloat(0f, 1f).apply {
            duration = 200
            interpolator = DecelerateInterpolator()
            addUpdateListener {
                val t = it.animatedValue as Float
                lp.x = (x0 + (tx - x0) * t).toInt()
                lp.y = (y0 + (ty - y0) * t).toInt()
                root?.let { r -> wm()?.updateViewLayout(r, lp) }
            }
            start()
        }
    }

    fun showOverlay() {
        if (root != null) return
        p = Look.palette(this)

        // ---- panel
        status = white(13f).apply {
            maxWidth = dp(240)
            maxLines = 3
        }
        count = white(11f).apply {
            setTextColor(p.accent)
            setPadding(0, dp(2), 0, dp(6))
        }
        primary = button("Start", accent = true) { onPrimary() }
        stop = button("Stop") {
            Native.stop()
            status.text = "Stopping after this step..."
        }
        openApp = button("Open app") { openApp() }
        val minimise = button("—") { setMinimised(true) }
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            addView(primary)
            addView(stop)
            addView(openApp)
            addView(minimise)
        }
        panel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(12), dp(12), dp(12))
            background = Look.rounded(this@CrysService, p.overlay, 24, p.borderStrong)
            elevation = dp(6).toFloat()
            addView(status)
            addView(count)
            addView(row)
        }

        // ---- bubble
        spinner = ProgressBar(this, null, android.R.attr.progressBarStyleSmall).apply {
            isIndeterminate = true
            indeterminateTintList = ColorStateList.valueOf(p.accent)
            layoutParams = LinearLayout.LayoutParams(dp(18), dp(18)).apply { gravity = Gravity.CENTER_HORIZONTAL }
        }
        bubbleIcon = white(14f).apply {
            gravity = Gravity.CENTER
            setTextColor(p.accent)
        }
        bubbleCount = white(10f).apply { gravity = Gravity.CENTER }
        val inner = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            addView(spinner)
            addView(bubbleIcon)
            addView(bubbleCount)
        }
        bubble = FrameLayout(this).apply {
            background = Look.oval(this@CrysService, p.overlay, p.borderStrong)
            elevation = dp(6).toFloat()
            addView(inner, FrameLayout.LayoutParams(bubbleSize, bubbleSize, Gravity.CENTER))
            layoutParams = FrameLayout.LayoutParams(bubbleSize, bubbleSize)
            visibility = View.GONE
        }
        draggable(bubble, isBubble = true) { setMinimised(false) }
        draggable(panel, isBubble = false) {}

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
            lp.x = if (panelX >= 0) panelX else dp(4)
            lp.y = if (panelY >= 0) panelY else dp(4)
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
                openApp.visibility = View.VISIBLE
            }
            State.RUNNING -> {
                status.text = text ?: "Starting..."
                primary.text = if (paused) "Resume" else "Pause"
                stop.visibility = View.VISIBLE
                openApp.visibility = View.GONE
            }
            State.DONE -> {
                status.text = text ?: "Done"
                primary.text = "OK"
                stop.visibility = View.GONE
                openApp.visibility = View.VISIBLE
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

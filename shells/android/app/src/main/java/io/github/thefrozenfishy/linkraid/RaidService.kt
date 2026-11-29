package io.github.thefrozenfishy.linkraid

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
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.abs
import kotlin.math.hypot

/**
 * Takes the screenshots and does the taps (accessibility service: no screen-recording prompt, no
 * "display over other apps" permission), and runs the bot on a worker thread.
 *
 * The app is where everything is set up and started. Over the game there is only a bubble, to
 * show the bot is running (spinner; pause bars when paused; ✓ / ! when it ended) and as a way back:
 * tap it for a small panel with the current screen, Pause / Stop and "Open app". Drag the bubble
 * anywhere; it snaps to the left or right edge, out of the heights the bot reads or taps there
 * ([freeY]). Dragging shows a ✕ at the bottom: drop it there to stop and close.
 *
 * The overlay is made touch-transparent while the bot's own taps and swipes run, so it can never
 * swallow them. Screenshots do include it, which is why it keeps to the free edge strips.
 */
class RaidService : AccessibilityService() {
    private val main = Handler(Looper.getMainLooper())
    private var root: FrameLayout? = null
    private lateinit var panel: LinearLayout
    private lateinit var bubble: FrameLayout
    private lateinit var title: TextView
    private lateinit var status: TextView
    private lateinit var bubbleIcon: TextView
    private lateinit var spinner: ProgressBar
    private lateinit var pauseBtn: Button
    private lateinit var stopBtn: Button
    private lateinit var closeBtn: Button
    private lateinit var lp: WindowManager.LayoutParams
    private lateinit var p: Palette
    private var closeTarget: FrameLayout? = null
    private lateinit var closeLp: WindowManager.LayoutParams

    private var worker: Thread? = null
    private var paused = false
    private var minimised = true

    private enum class State { RUNNING, DONE, FAILED }

    private var state = State.DONE
    private var screen = ""
    private var lastMsg = ""

    /** True while the bot runs. */
    val running: Boolean get() = worker != null

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
        installCrashLog()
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

    /** Bubble position: left or right edge, and y (first time: left, a quarter down). */
    private fun bubbleX() = if (prefs().getBoolean("right", false)) screenW() - bubbleSize else 0
    private fun bubbleY() = freeY(prefs().getInt("y", screenH() / 4), prefs().getBoolean("right", false))

    /**
     * Heights (fractions of the screen) the bubble must not cover, per edge: where a region the
     * bot reads or taps reaches the outer 170 px (at 1080p) on any of 2340x1080, 2400x1080,
     * 1920x1080 and 2960x1440 (kernel/examples/edges.rs). The left edge is free from 10 % to 90 %
     * except a band on 16:9 screens; the right edge only has a gap at 22-37 %.
     */
    private val avoidLeft = listOf(0.0f to 0.10f, 0.48f to 0.57f, 0.88f to 1.0f)
    private val avoidRight = listOf(0.0f to 0.22f, 0.37f to 1.0f)

    /** The nearest y to [y] where the bubble covers none of its edge's bands. */
    private fun freeY(y: Int, right: Boolean): Int {
        val h = screenH()
        val size = bubbleSize
        val gap = dp(4)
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
            text = if (worker != null) "Stop" else "Close"
            gravity = Gravity.CENTER
        }
        val inner = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            addView(x)
            addView(label)
        }
        val t = FrameLayout(this).apply {
            background = Look.oval(this@RaidService, p.overlay, p.borderStrong)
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

    /** Back to the app (settings, logs). The bot keeps running; the bubble stays. */
    private fun openApp() {
        setMinimised(true)
        startActivity(
            Intent(this, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_REORDER_TO_FRONT),
        )
    }

    /** Dropped on ✕ (or Close): stop a run and remove the overlay. */
    private fun closeOverlay() {
        stopRun()
        hideOverlay()
    }

    fun stopRun() {
        if (worker != null) {
            Native.setPaused(false)
            Native.stop()
            RunLog.line("I", "stopping")
        }
    }

    private fun hideOverlay() {
        hideCloseTarget()
        root?.let { wm()?.removeView(it) }
        root = null
    }

    /** To the nearest side edge, and up/down out of the bands the bot needs ([freeY]). */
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

    private fun showOverlay() {
        if (root != null) return
        p = Look.palette(this)

        // ---- panel
        title = white(14f).apply {
            setTextColor(p.accent)
            setTypeface(typeface, android.graphics.Typeface.BOLD)
            maxWidth = dp(260)
        }
        status = white(12f).apply {
            setTextColor(p.muted)
            maxWidth = dp(260)
            maxLines = 3
            setPadding(0, dp(2), 0, dp(8))
        }
        pauseBtn = button("Pause", accent = true) { togglePause() }
        stopBtn = button("Stop") {
            stopRun()
            status.text = "Stopping..."
        }
        closeBtn = button("Close") { closeOverlay() }
        val open = button("Open app") { openApp() }
        val minimise = button("—") { setMinimised(true) }
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            addView(pauseBtn)
            addView(stopBtn)
            addView(closeBtn)
            addView(open)
            addView(minimise)
        }
        panel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(12), dp(12), dp(12))
            background = Look.rounded(this@RaidService, p.overlay, 24, p.borderStrong)
            elevation = dp(6).toFloat()
            addView(title)
            addView(status)
            addView(row)
            visibility = View.GONE
        }

        // ---- bubble
        spinner = ProgressBar(this, null, android.R.attr.progressBarStyleSmall).apply {
            isIndeterminate = true
            indeterminateTintList = ColorStateList.valueOf(p.accent)
            layoutParams = LinearLayout.LayoutParams(dp(18), dp(18)).apply { gravity = Gravity.CENTER_HORIZONTAL }
        }
        bubbleIcon = white(15f).apply {
            gravity = Gravity.CENTER
            setTextColor(p.accent)
        }
        val label = white(9f).apply {
            gravity = Gravity.CENTER
            text = "LR"
        }
        val inner = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            addView(spinner)
            addView(bubbleIcon)
            addView(label)
        }
        bubble = FrameLayout(this).apply {
            background = Look.oval(this@RaidService, p.overlay, p.borderStrong)
            elevation = dp(6).toFloat()
            addView(inner, FrameLayout.LayoutParams(bubbleSize, bubbleSize, Gravity.CENTER))
            layoutParams = FrameLayout.LayoutParams(bubbleSize, bubbleSize)
        }
        draggable(bubble, isBubble = true) { setMinimised(false) }
        draggable(panel, isBubble = false) {}

        val frame = FrameLayout(this).apply {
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
        }
        wm()?.addView(frame, lp)
        root = frame
        setMinimised(true)
    }

    private fun setMinimised(m: Boolean) {
        if (root == null) return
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
        refresh()
    }

    /** "HOME_SCREEN_CAN_HOST" -> "Home screen can host". */
    private fun pretty(s: String) = s.replace('_', ' ').lowercase().replaceFirstChar { it.uppercase() }

    private fun refresh() {
        if (root == null) return
        val spinning = state == State.RUNNING && !paused
        spinner.visibility = if (spinning) View.VISIBLE else View.GONE
        bubbleIcon.visibility = if (spinning) View.GONE else View.VISIBLE
        bubbleIcon.text = when (state) {
            State.RUNNING -> "⏸"
            State.DONE -> "✓"
            State.FAILED -> "!"
        }
        bubbleIcon.setTextColor(if (state == State.FAILED) p.danger else p.accent)
        title.text = when (state) {
            State.RUNNING -> if (paused) "Paused" else if (screen.isEmpty()) "Starting..." else pretty(screen)
            State.DONE -> "Stopped"
            State.FAILED -> "Stopped with an error"
        }
        status.text = lastMsg
        status.setTextColor(if (state == State.FAILED) p.danger else p.muted)
        pauseBtn.text = if (paused) "Resume" else "Pause"
        pauseBtn.visibility = if (state == State.RUNNING) View.VISIBLE else View.GONE
        stopBtn.visibility = if (state == State.RUNNING) View.VISIBLE else View.GONE
        closeBtn.visibility = if (state == State.RUNNING) View.GONE else View.VISIBLE
    }

    private fun togglePause() {
        paused = !paused
        Native.setPaused(paused)
        RunLog.line("I", if (paused) "paused" else "resumed")
        refresh()
    }

    /**
     * Start the bot (from the app's Start button). It waits for the game to be in front
     * (landscape) before reading anything, so the app can open the game right after.
     */
    fun startRun(): String? {
        if (worker != null) return "Already running"
        val ini = Store.ini(this)
        val problem = Native.problems(ini)
        if (problem.isNotEmpty()) return problem
        val version = try {
            packageManager.getPackageInfo(packageName, 0).versionName ?: "apk"
        } catch (e: Exception) {
            "apk"
        }
        paused = false
        screen = ""
        lastMsg = "Waiting for the game..."
        state = State.RUNNING
        RunLog.start(this, "apk-$version")
        RunLog.line("I", "settings:\n$ini")
        showOverlay()
        setMinimised(true)
        refresh()
        val bridge = Bridge(this) { level, msg ->
            main.post {
                if (msg.startsWith("Current State: ")) {
                    screen = msg.removePrefix("Current State: ")
                } else if (level >= 1) {
                    lastMsg = msg
                }
                refresh()
            }
        }
        val friends = Store.friends(this)
        val hates = Store.hates(this)
        // The image work runs in Rust on this thread; give it a big stack (Java threads get ~1 MB).
        worker = Thread(null, {
            val result = try {
                JSONObject(Native.run(bridge, ini, friends, hates, "apk-$version"))
            } catch (e: Throwable) {
                RunLog.line("E", "run failed: ${Log.getStackTraceString(e)}")
                JSONObject().put("ok", false).put("error", e.toString())
            }
            RunLog.line("I", "result $result")
            RunLog.close()
            bridge.close()
            main.post {
                worker = null
                paused = false
                if (result.optBoolean("ok")) {
                    state = State.DONE
                    lastMsg = "Stopped."
                } else {
                    state = State.FAILED
                    lastMsg = result.optString("error")
                    setMinimised(false) // show the error
                }
                refresh()
            }
        }, "link-raid", 64L shl 20).apply { start() }
        return null
    }

    companion object {
        /** Set while the service is enabled (MainActivity shows the setup state from it). */
        @Volatile
        var instance: RaidService? = null
    }
}

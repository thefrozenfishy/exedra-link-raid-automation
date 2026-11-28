package io.github.thefrozenfishy.crysreader

import android.accessibilityservice.AccessibilityService
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import org.json.JSONObject
import java.io.File

/**
 * Takes the screenshots and performs the taps (accessibility service: no screen-recording prompt,
 * no "display over other apps" permission), and shows the small control panel in the top-left
 * corner of the game, an area the reader never reads or taps.
 */
class CrysService : AccessibilityService() {
    private val main = Handler(Looper.getMainLooper())
    private var panel: LinearLayout? = null
    private lateinit var status: TextView
    private lateinit var primary: Button
    private lateinit var stop: Button
    private lateinit var share: Button

    private var worker: Thread? = null
    private var paused = false
    private var lastFile: File? = null

    private enum class State { IDLE, RUNNING, DONE }

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
        showPanel()
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {}

    override fun onInterrupt() {}

    override fun onDestroy() {
        if (worker != null) Native.stop()
        panel?.let { getSystemService(WindowManager::class.java)?.removeView(it) }
        panel = null
        instance = null
        super.onDestroy()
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

    private fun showPanel() {
        if (panel != null) return
        status = TextView(this).apply {
            setTextColor(Color.WHITE)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            maxWidth = dp(220)
            maxLines = 3
        }
        primary = button("Start") { onPrimary() }
        stop = button("Stop") { Native.stop(); status.text = "Stopping after this step..." }
        share = button("Share") { lastFile?.let { Store.share(this, it) } }
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            addView(primary)
            addView(stop)
            addView(share)
        }
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(8), dp(6), dp(8), dp(6))
            background = GradientDrawable().apply {
                cornerRadius = dp(10).toFloat()
                setColor(Color.argb(200, 20, 20, 28))
            }
            addView(status)
            addView(row)
        }
        val lp = WindowManager.LayoutParams(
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
        getSystemService(WindowManager::class.java)?.addView(box, lp)
        panel = box
        setState(State.IDLE)
    }

    private fun setState(s: State, text: String? = null) {
        when (s) {
            State.IDLE -> {
                status.text = text ?: "Open a kioku's Crystalis tab, then Start"
                primary.text = "Start"
                primary.visibility = View.VISIBLE
                stop.visibility = View.GONE
                share.visibility = View.GONE
            }
            State.RUNNING -> {
                status.text = text ?: "Starting..."
                primary.text = if (paused) "Resume" else "Pause"
                primary.visibility = View.VISIBLE
                stop.visibility = View.VISIBLE
                share.visibility = View.GONE
            }
            State.DONE -> {
                status.text = text ?: "Done"
                primary.text = "OK"
                primary.visibility = View.VISIBLE
                stop.visibility = View.GONE
                share.visibility = if (lastFile?.exists() == true) View.VISIBLE else View.GONE
            }
        }
        state = s
    }

    private var state = State.IDLE

    private fun onPrimary() {
        when (state) {
            State.IDLE -> startRun()
            State.RUNNING -> {
                paused = !paused
                Native.setPaused(paused)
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
        // continue this file next time too, so a stopped run can be resumed
        Store.setOutput(this, file.name)
        setState(State.RUNNING, "Reading into ${file.name}...")
        val bridge = Bridge(this, file) { msg -> main.post { if (state == State.RUNNING && !paused) status.text = msg } }
        worker = Thread {
            val result = try {
                JSONObject(Native.run(bridge, options, existing))
            } catch (e: Throwable) {
                JSONObject().put("ok", false).put("error", e.toString())
            }
            bridge.close()
            main.post {
                worker = null
                val kioku = result.optInt("kioku", 0)
                val text = when {
                    !result.optBoolean("ok") -> "Stopped: ${result.optString("error")}"
                    result.optBoolean("stopped") -> "Stopped. $kioku kioku saved in ${file.name}"
                    else -> "Done! $kioku kioku saved in ${file.name}"
                }
                setState(State.DONE, text)
            }
        }.apply {
            name = "crys-reader"
            start()
        }
    }

    companion object {
        /** Set while the service is enabled (MainActivity shows the setup state from it). */
        @Volatile
        var instance: CrysService? = null
    }
}

package io.github.thefrozenfishy.linkraid

import android.accessibilityservice.AccessibilityService
import android.content.Context
import android.util.Log
import android.view.accessibility.AccessibilityEvent
import io.github.thefrozenfishy.linkraid.crys.CrysOverlay

/**
 * The app's one accessibility service: it takes the screenshots and does the taps (no
 * screen-recording prompt, no "display over other apps" permission) for both tools. Each tool has
 * its own overlay over the game: [raid] (the link raid bot's bubble) and [crys] (the crys
 * reader's panel). Only the one for the app's current [Mode] is shown.
 */
class ToolService : AccessibilityService() {
    /** The link raid bot's bubble and runs. */
    lateinit var raid: RaidOverlay
        private set

    /** The crys reader's panel and runs. */
    lateinit var crys: CrysOverlay
        private set

    override fun onServiceConnected() {
        super.onServiceConnected()
        raid = RaidOverlay(this)
        crys = CrysOverlay(this)
        instance = this
        installCrashLog()
        // the crys reader's panel is up whenever the service is (its Start is on the panel)
        if (mode(this) == Mode.CRYS) crys.showOverlay()
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {}

    override fun onInterrupt() {}

    override fun onDestroy() {
        instance = null
        if (::raid.isInitialized) raid.destroy()
        if (::crys.isInitialized) crys.destroy()
        super.onDestroy()
    }

    /** True while either tool is running. */
    val running: Boolean get() = (::raid.isInitialized && raid.running) || (::crys.isInitialized && crys.running)

    /** The app switched tools: show that tool's overlay, hide the other one's (when idle). */
    fun modeChanged(m: Mode) {
        when (m) {
            Mode.CRYS -> {
                if (!raid.running) raid.hideOverlay()
                crys.showOverlay()
            }
            Mode.RAID -> if (!crys.running) crys.hideOverlay()
        }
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

    /** Which tool the app shows (remembered: the app opens in the one used last). */
    enum class Mode { RAID, CRYS }

    companion object {
        /** Set while the service is enabled (MainActivity shows the setup state from it). */
        @Volatile
        var instance: ToolService? = null

        private fun prefs(ctx: Context) = ctx.getSharedPreferences("app", Context.MODE_PRIVATE)

        fun mode(ctx: Context): Mode =
            if (prefs(ctx).getString("mode", "raid") == "crys") Mode.CRYS else Mode.RAID

        fun setMode(ctx: Context, m: Mode) {
            prefs(ctx).edit().putString("mode", if (m == Mode.CRYS) "crys" else "raid").apply()
            instance?.modeChanged(m)
        }
    }
}

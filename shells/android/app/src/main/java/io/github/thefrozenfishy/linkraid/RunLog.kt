package io.github.thefrozenfishy.linkraid

import android.content.Context
import android.os.Build
import android.util.Log
import java.io.File
import java.io.FileWriter
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Every line a run logs (debug included) goes to files/logs/run-<time>.txt, flushed per line,
 * so the log survives a crash and can be shared from the app without adb. Keeps the last 5 runs.
 */
object RunLog {
    private var writer: FileWriter? = null
    private val time = SimpleDateFormat("HH:mm:ss.SSS", Locale.ROOT)

    fun dir(ctx: Context): File = File(ctx.filesDir, "logs").apply { mkdirs() }

    fun latest(ctx: Context): File? = dir(ctx).listFiles()?.filter { it.name.startsWith("run-") }?.maxByOrNull { it.name }

    @Synchronized
    /** [header]: the tool and its version, e.g. "Crys Reader apk-dev-40". */
    fun start(ctx: Context, header: String) {
        close()
        val stamp = SimpleDateFormat("yyyyMMdd-HHmmss", Locale.ROOT).format(Date())
        val f = File(dir(ctx), "run-$stamp.txt")
        writer = FileWriter(f, true)
        line("I", "$header, Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT}), ${Build.MANUFACTURER} ${Build.MODEL}")
        // keep the newest 5
        dir(ctx).listFiles()?.filter { it.name.startsWith("run-") }?.sortedByDescending { it.name }?.drop(5)?.forEach { it.delete() }
    }

    @Synchronized
    fun line(level: String, msg: String) {
        val w = writer ?: return
        try {
            w.write("${time.format(Date())} $level $msg\n")
            w.flush()
        } catch (e: Exception) {
            Log.w(Bridge.TAG, "log write failed", e)
        }
    }

    @Synchronized
    fun close() {
        try {
            writer?.close()
        } catch (_: Exception) {
        }
        writer = null
    }
}

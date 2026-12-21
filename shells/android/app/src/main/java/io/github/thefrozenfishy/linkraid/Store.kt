package io.github.thefrozenfishy.linkraid

import android.content.ClipData
import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import java.io.File

/**
 * The settings file (the same `link-raid-automation-settings.ini` as the PC versions, so it can
 * be shared both ways) and friends.txt / hates.txt, in the app's storage.
 */
object Store {
    const val SETTINGS = "link-raid-automation-settings.ini"

    private fun file(ctx: Context, name: String) = File(ctx.filesDir, name)

    fun settingsFile(ctx: Context) = file(ctx, SETTINGS)

    /** The settings, completed with every default (written back if that changed anything). */
    fun ini(ctx: Context): String {
        val f = settingsFile(ctx)
        val src = if (f.exists()) f.readText() else ""
        val full = Native.complete(src)
        if (full != src) write(f, full)
        return full
    }

    fun setIni(ctx: Context, text: String) = write(settingsFile(ctx), text)

    fun friends(ctx: Context): String = file(ctx, "friends.txt").let { if (it.exists()) it.readText() else "" }
    fun setFriends(ctx: Context, t: String) = write(file(ctx, "friends.txt"), t)
    fun hates(ctx: Context): String = file(ctx, "hates.txt").let { if (it.exists()) it.readText() else "" }
    fun setHates(ctx: Context, t: String) = write(file(ctx, "hates.txt"), t)
    /** The PvP no-fight list (the bot adds players it lost to). */
    fun pvpAvoid(ctx: Context): String = file(ctx, PVP_AVOID).let { if (it.exists()) it.readText() else "" }
    fun setPvpAvoid(ctx: Context, t: String) = write(file(ctx, PVP_AVOID), t)
    const val PVP_AVOID = "pvp_no_fight.txt"

    /** Player names in a friends/hates text (one per line, blank lines and # comments skipped). */
    fun nameCount(t: String): Int = t.lines().count { it.isNotBlank() && !it.trimStart().startsWith("#") }

    /** Write via a temp file so a crash never leaves half a file. */
    fun write(f: File, text: String) {
        val tmp = File(f.parentFile, f.name + ".tmp")
        tmp.writeText(text)
        if (!tmp.renameTo(f)) {
            f.writeText(text)
            tmp.delete()
        }
    }

    fun share(ctx: Context, f: File, mime: String = "text/plain") {
        val uri = FileProvider.getUriForFile(ctx, "${ctx.packageName}.files", f)
        val send = Intent(Intent.ACTION_SEND)
            .setType(mime)
            .putExtra(Intent.EXTRA_STREAM, uri)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        send.clipData = ClipData.newRawUri(f.name, uri)
        ctx.startActivity(Intent.createChooser(send, "Share ${f.name}").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
}

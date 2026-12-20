package io.github.thefrozenfishy.linkraid.crys

import android.content.ClipData
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.os.Environment
import android.provider.MediaStore
import androidx.core.content.FileProvider
import org.json.JSONObject
import java.io.File

/** The crys reader's output files (my_crys.json, my_crys_2.json, ...) and its settings. */
object CrysStore {
    private val NAME = Regex("""^my_crys(?:_(\d+))?\.json$""")

    fun dir(ctx: Context): File = File(ctx.filesDir, "crys").apply { mkdirs() }

    /** Existing result files, oldest number first. */
    fun files(ctx: Context): List<File> =
        (dir(ctx).listFiles() ?: emptyArray())
            .mapNotNull { f -> NAME.matchEntire(f.name)?.let { m -> (m.groupValues[1].toIntOrNull() ?: 1) to f } }
            .sortedBy { it.first }
            .map { it.second }

    fun nextFile(ctx: Context): File {
        val max = files(ctx).maxOfOrNull { f -> NAME.matchEntire(f.name)?.groupValues?.get(1)?.toIntOrNull() ?: 1 }
        return File(dir(ctx), if (max == null) "my_crys.json" else "my_crys_${max + 1}.json")
    }

    fun kiokuCount(f: File): Int = try {
        JSONObject(f.readText()).length()
    } catch (e: Exception) {
        0
    }

    /**
     * "Send to Toolbox": the Toolbox's character-crys page with the reading packed into the link
     * (`?crys=<base64url(raw deflate(json))>` after the `#`, which never reaches a server). Same
     * format as the kernel's `crys::toolbox_link`; the Toolbox imports it with its usual dialog.
     */
    fun toolboxLink(f: File): String {
        val data = f.readBytes()
        val d = java.util.zip.Deflater(9, true)
        d.setInput(data)
        d.finish()
        val out = java.io.ByteArrayOutputStream()
        val buf = ByteArray(16384)
        while (!d.finished()) out.write(buf, 0, d.deflate(buf))
        d.end()
        val packed = android.util.Base64.encodeToString(
            out.toByteArray(),
            android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING or android.util.Base64.NO_WRAP,
        )
        return "https://thefrozenfishy.github.io/exedra-dmg-calc/#/character-crys?crys=$packed"
    }

    /** Kioku names in a result file, alphabetical. */
    fun kioku(f: File): List<String> = try {
        JSONObject(f.readText()).keys().asSequence().toList().sortedBy { it.lowercase() }
    } catch (e: Exception) {
        emptyList()
    }

    /** Drop these kioku from the file, so the next run that continues it reads them again. */
    fun removeKioku(f: File, names: Collection<String>) {
        val o = JSONObject(f.readText())
        for (n in names) o.remove(n)
        write(f, o.toString(2))
    }

    /** Write via a temp file so a crash never leaves half a file. */
    fun write(f: File, text: String) {
        val tmp = File(f.parentFile, f.name + ".tmp")
        tmp.writeText(text)
        if (!tmp.renameTo(f)) {
            f.writeText(text)
            tmp.delete()
        }
    }

    fun share(ctx: Context, f: File, mime: String = "application/json") {
        val uri = FileProvider.getUriForFile(ctx, "${ctx.packageName}.files", f)
        val send = Intent(Intent.ACTION_SEND)
            .setType(mime)
            .putExtra(Intent.EXTRA_STREAM, uri)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        send.clipData = ClipData.newRawUri(f.name, uri)
        ctx.startActivity(Intent.createChooser(send, "Share ${f.name}").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    /** Copy to Downloads/CrysReader so it can be picked from a browser for the Toolbox import. */
    fun saveToDownloads(ctx: Context, f: File): Boolean {
        val values = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, f.name)
            put(MediaStore.Downloads.MIME_TYPE, "application/json")
            put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS + "/CrysReader")
        }
        val uri = ctx.contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values) ?: return false
        ctx.contentResolver.openOutputStream(uri)?.use { it.write(f.readBytes()) } ?: return false
        return true
    }

    // ---------------------------------------------------------------- settings

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("crys_settings", Context.MODE_PRIVATE)

    /** "" = new file, otherwise the name of the file to continue. */
    fun output(ctx: Context): String = prefs(ctx).getString("output", "") ?: ""
    fun setOutput(ctx: Context, v: String) = prefs(ctx).edit().putString("output", v).apply()

    fun skipCrys(ctx: Context): Boolean = prefs(ctx).getBoolean("skip_crys", false)
    fun setSkipCrys(ctx: Context, v: Boolean) = prefs(ctx).edit().putBoolean("skip_crys", v).apply()

    /** The tab the crys page and panel are on: "read" (the crys reader) or "reroll". */
    fun tool(ctx: Context): String = prefs(ctx).getString("tool", "read") ?: "read"
    fun setTool(ctx: Context, v: String) = prefs(ctx).edit().putString("tool", v).apply()
    fun rerolling(ctx: Context): Boolean = tool(ctx) == "reroll"

    /**
     * Reroll targets, 3 slots: effect key ("" = none) and min tier (9 = either S value, 10 = the
     * top value only). Keys and values as in the kernel's crys_kernel::reroll.
     */
    fun rerollTargets(ctx: Context): List<Pair<String, Int>> {
        val a = try { org.json.JSONArray(prefs(ctx).getString("reroll_targets", "[]")) } catch (e: Exception) { org.json.JSONArray() }
        return List(3) { i ->
            val o = a.optJSONObject(i)
            (o?.optString("effect", "") ?: "") to (o?.optInt("min_tier", 10) ?: 10)
        }
    }

    fun setRerollTarget(ctx: Context, i: Int, effect: String, minTier: Int) {
        val t = rerollTargets(ctx).toMutableList()
        t[i] = effect to minTier
        val a = org.json.JSONArray()
        for ((e, m) in t) a.put(JSONObject().put("effect", e).put("min_tier", m))
        prefs(ctx).edit().putString("reroll_targets", a.toString()).apply()
    }

    /** The boost effects the reroller can roll for: key, label, S values (tier 9, tier 10). */
    val EFFECTS = listOf(
        Triple("crit_rate", "Critical Rate", "4.5%" to "5%"),
        Triple("crit_dmg", "Critical DMG", "8.1%" to "10%"),
        Triple("break_effect", "Break Effect", "6.6%" to "12%"),
        Triple("spd", "SPD", "" to "+4"),
        Triple("max_hp", "Max HP", "+377" to "+420"),
        Triple("debuff_res", "Debuff RES", "4.5%" to "8%"),
        Triple("debuff_hit", "Debuff Hit Rate", "4.5%" to "8%"),
        Triple("atk", "ATK", "+30" to "+60"),
        Triple("def", "DEF", "+23" to "+45"),
        Triple("hp_recovery", "HP Recovery Amount", "4.5%" to "8%"),
    )

    /** Wait multiplier: 1 normal, 1.5 slow, 2 very slow. */
    fun speed(ctx: Context): Float = prefs(ctx).getFloat("speed", 1f)
    fun setSpeed(ctx: Context, v: Float) = prefs(ctx).edit().putFloat("speed", v).apply()
}

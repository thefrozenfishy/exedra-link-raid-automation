package io.github.thefrozenfishy.linkraid.crys

import android.app.Activity
import android.app.AlertDialog
import android.content.ComponentName
import android.content.ContextWrapper
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import android.view.View
import android.view.ViewGroup
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.Toast
import io.github.thefrozenfishy.linkraid.Look
import io.github.thefrozenfishy.linkraid.Palette
import io.github.thefrozenfishy.linkraid.RunLog
import io.github.thefrozenfishy.linkraid.ToolService
import java.io.File

/**
 * The app's crys reader page (MainActivity draws it in crys mode): setup checklist, settings,
 * open the game, the result files and the latest log, as cards added to [root]. [rebuild] redraws
 * the whole page.
 */
class CrysPage(
    private val activity: Activity,
    private val root: LinearLayout,
    private val p: Palette,
    private val rebuild: () -> Unit,
) : ContextWrapper(activity) {
    private fun dp(v: Int) = Look.dp(this, v)

    // ------------------------------------------------------------------ building blocks

    /** A rounded panel with a gold-tinted border and a small gold section title. */
    private fun card(title: String, fill: LinearLayout.() -> Unit) {
        val c = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = Look.rounded(this@CrysPage, p.panel, 18, p.border)
            setPadding(dp(16), dp(14), dp(16), dp(14))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                .apply { topMargin = dp(12) }
        }
        c.addView(Look.text(this, p, title.uppercase(), 12f, p.accentStrong, bold = true).apply { letterSpacing = 0.08f })
        c.fill()
        root.addView(c)
    }

    private fun LinearLayout.para(t: String, color: Int = p.text, sp: Float = 14f) =
        addView(Look.text(this@CrysPage, p, t, sp, color).apply { setPadding(0, dp(6), 0, dp(2)) })

    private fun LinearLayout.action(label: String, accent: Boolean = false, onClick: () -> Unit) =
        addView(Look.button(this@CrysPage, p, label, accent, onClick = onClick).apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                .apply { topMargin = dp(8) }
        })

    private fun LinearLayout.buttonRow(vararg buttons: Pair<String, () -> Unit>) {
        val row = LinearLayout(this@CrysPage).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(6), 0, 0)
        }
        for ((label, f) in buttons) {
            row.addView(Look.button(this@CrysPage, p, label, small = true, onClick = f).apply {
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) }
            })
        }
        addView(row)
    }

    private fun serviceEnabled(): Boolean {
        val me = ComponentName(this, ToolService::class.java)
        val enabled = Settings.Secure.getString(contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES) ?: ""
        return enabled.split(':').any { ComponentName.unflattenFromString(it) == me }
    }

    // ------------------------------------------------------------------ the page

    fun build() {
        // the app's bottom nav picks the crys reader or the reroller (CrysStore.tool)
        val reroll = CrysStore.rerolling(this)
        if (reroll) {
            buildReroll()
            return
        }
        root.addView(Look.text(this, p, "Reads the crystalis, levels and ascension of every kioku into a file for TFF's Exedra Toolbox.", 14f, p.muted)
            .apply { setPadding(0, dp(4), 0, dp(4)) })

        setupCard()

        buildRead()
    }

    private fun setupCard() {
        card("1. Setup") {
            if (serviceEnabled()) {
                para("✓ Accessibility service is on.", p.success)
                para("The panel comes up in the top-left corner over the game once you leave this app (or use Open the game below). Start shrinks it to a bubble you can drag along the edges; drag the bubble onto ✕ at the bottom to close it.", p.muted, 13f)
            } else {
                para("✗ Turn on the accessibility service. It takes the screenshots and does the taps while you watch; it only acts when you press Start.", p.danger)
                action("Open accessibility settings", accent = true) { startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)) }
                para("Find \"TFF\" under Installed apps / Downloaded apps and turn it on.\n\n" +
                    "If the switch is greyed out (\"Restricted setting\"): open App info below, tap ⋮ in the top-right corner, " +
                    "choose \"Allow restricted settings\", confirm, then come back and turn it on.", p.muted, 13f)
                action("Open app info") {
                    startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName")))
                }
            }
        }

    }

    private fun buildRead() {
        val files = CrysStore.files(this)
        card("2. Settings") {
            para("Output", p.muted, 13f)
            val current = CrysStore.output(this@CrysPage)
            val outputs = RadioGroup(this@CrysPage)
            outputs.addView(RadioButton(this@CrysPage).apply {
                text = "New file (${CrysStore.nextFile(this@CrysPage).name})"
                id = View.generateViewId()
                Look.tint(p, this)
                isChecked = current.isEmpty() || files.none { it.name == current }
                setOnClickListener { CrysStore.setOutput(this@CrysPage, "") }
            })
            for (f in files) {
                outputs.addView(RadioButton(this@CrysPage).apply {
                    text = "Continue ${f.name} (${CrysStore.kiokuCount(f)} kioku, skips those already read)"
                    id = View.generateViewId()
                    Look.tint(p, this)
                    isChecked = f.name == current
                    setOnClickListener { CrysStore.setOutput(this@CrysPage, f.name) }
                })
            }
            addView(outputs)

            addView(CheckBox(this@CrysPage).apply {
                text = "Only read levels (skip crys)"
                Look.tint(p, this)
                isChecked = CrysStore.skipCrys(this@CrysPage)
                setOnCheckedChangeListener { _, v -> CrysStore.setSkipCrys(this@CrysPage, v) }
            })

            para("Speed (slower if animations get cut off on your phone)", p.muted, 13f)
            val speeds = listOf("Normal" to 1f, "Slow" to 1.5f, "Very slow" to 2f)
            val speedGroup = RadioGroup(this@CrysPage).apply { orientation = RadioGroup.HORIZONTAL }
            val chosen = CrysStore.speed(this@CrysPage)
            for ((label, v) in speeds) {
                speedGroup.addView(RadioButton(this@CrysPage).apply {
                    text = label
                    id = View.generateViewId()
                    Look.tint(p, this)
                    isChecked = chosen == v
                    setOnClickListener { CrysStore.setSpeed(this@CrysPage, v) }
                })
            }
            addView(speedGroup)
        }

        card("3. Run") {
            para("Open the game, go to any kioku's Crystalis tab (remove filters if you want all kioku, crys sorted gold first), " +
                "then press Start Crys Reader on the panel. Pause and Stop are there too; progress is saved after every kioku.", p.muted, 13f)
            action("Open the game", accent = true) {
                ToolService.instance?.crys?.showOverlay()
                openGame()
            }
        }

        card("4. Results") {
            if (files.isEmpty()) {
                para("No results yet.", p.muted)
            } else {
                para("Send to Toolbox opens the Exedra Toolbox in your browser with the reading already in it; it shows what changed before saving anything.", p.muted, 13f)
                for (f in files.reversed()) {
                    addView(Look.text(this@CrysPage, p, "${f.name}  ·  ${CrysStore.kiokuCount(f)} kioku", 15f, p.text, bold = true)
                        .apply { setPadding(0, dp(12), 0, 0) })
                    action("Send to Toolbox", accent = true) {
                        try {
                            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(CrysStore.toolboxLink(f))))
                        } catch (e: Exception) {
                            Toast.makeText(this@CrysPage, "No browser found", Toast.LENGTH_SHORT).show()
                        }
                    }
                    buttonRow(
                        "Share" to { CrysStore.share(this@CrysPage, f) },
                        "Save to Downloads" to {
                            val ok = try { CrysStore.saveToDownloads(this@CrysPage, f) } catch (e: Exception) { false }
                            Toast.makeText(this@CrysPage, if (ok) "Saved to Downloads/CrysReader" else "Could not save", Toast.LENGTH_SHORT).show()
                        },
                    )
                    buttonRow(
                        "Remove kioku…" to { removeKiokuDialog(f) },
                        "Delete file…" to { deleteFileDialog(f) },
                    )
                }
            }
        }

        logsCard()
    }

    private fun logsCard() {
        card("Logs") {
            val log = RunLog.latest(this@CrysPage)
            if (log == null) {
                para("Every run writes a log (the last 5 are kept). If something goes wrong, share the latest one with TFF.", p.muted, 13f)
            } else {
                para("Latest run: ${log.name} (${log.length() / 1024} KB). If something went wrong, share this with TFF.", p.muted, 13f)
                action("Share latest log") { CrysStore.share(this@CrysPage, log, "text/plain") }
            }
        }
    }

    /** The crys reroller: targets, then the run over the game. */
    private fun buildReroll() {
        root.addView(Look.text(this, p, "Rolls a crystalis's boost effects with the game's Auto Roll until the targets you pick are perm-locked, rarest first.", 14f, p.muted)
            .apply { setPadding(0, dp(4), 0, dp(4)) })
        setupCard()
        card("2. Targets") {
            para("Up to three. S is the game's top rarity: either of the two values; or only the top one.", p.muted, 13f)
            val targets = CrysStore.rerollTargets(this@CrysPage)
            val labels = listOf("—") + CrysStore.EFFECTS.map { it.second }
            for (i in 0 until 3) {
                val (key, tier) = targets[i]
                val sp = android.widget.Spinner(this@CrysPage)
                sp.adapter = android.widget.ArrayAdapter(this@CrysPage, android.R.layout.simple_spinner_dropdown_item, labels)
                val chosen = CrysStore.EFFECTS.indexOfFirst { it.first == key }
                sp.setSelection(chosen + 1)
                sp.background = Look.rounded(this@CrysPage, p.buttonFill, 12, p.buttonStroke)
                sp.layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                    .apply { topMargin = dp(10) }
                sp.onItemSelectedListener = object : android.widget.AdapterView.OnItemSelectedListener {
                    override fun onItemSelected(parent: android.widget.AdapterView<*>?, v: View?, pos: Int, id: Long) {
                        (v as? android.widget.TextView)?.setTextColor(p.text)
                        val k = if (pos == 0) "" else CrysStore.EFFECTS[pos - 1].first
                        if (k != key) {
                            CrysStore.setRerollTarget(this@CrysPage, i, k, tier)
                            rebuild()
                        }
                    }
                    override fun onNothingSelected(parent: android.widget.AdapterView<*>?) {}
                }
                addView(sp)
                val e = CrysStore.EFFECTS.getOrNull(chosen) ?: continue
                val (s9, s10) = e.third
                if (s9.isEmpty()) {
                    para("Only $s10", p.muted, 13f)
                    continue
                }
                val g = RadioGroup(this@CrysPage).apply { orientation = RadioGroup.HORIZONTAL }
                for ((label, t) in listOf("$s9 or $s10" to 9, "$s10 only" to 10)) {
                    g.addView(RadioButton(this@CrysPage).apply {
                        text = label
                        id = View.generateViewId()
                        Look.tint(p, this)
                        isChecked = tier == t
                        setOnClickListener { CrysStore.setRerollTarget(this@CrysPage, i, key, t) }
                    })
                }
                addView(g)
            }
        }
        card("3. Run") {
            para("Open the game on the crys's Boost Effect Roll screen, then press Start Crys Reroller on the panel. " +
                "Each Auto Roll is up to 500 rolls (250,000 coins); it keeps going until every target is hit, or you Stop.", p.muted, 13f)
            action("Open the game", accent = true) {
                ToolService.instance?.crys?.showOverlay()
                openGame()
            }
        }
        logsCard()
    }

    /**
     * Pick kioku to drop from [f]. Continuing that file afterwards reads only those again
     * (the reader skips kioku already in the file).
     */
    private fun removeKiokuDialog(f: File) {
        if (ToolService.instance?.crys?.running == true) {
            Toast.makeText(this, "Stop the running read first", Toast.LENGTH_SHORT).show()
            return
        }
        val names = CrysStore.kioku(f)
        if (names.isEmpty()) {
            Toast.makeText(this, "No kioku in ${f.name}", Toast.LENGTH_SHORT).show()
            return
        }
        val picked = BooleanArray(names.size)
        AlertDialog.Builder(activity)
            .setTitle("Remove from ${f.name}")
            .setMultiChoiceItems(names.toTypedArray(), picked) { _, i, on -> picked[i] = on }
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Remove") { _, _ ->
                val gone = names.filterIndexed { i, _ -> picked[i] }
                if (gone.isEmpty()) return@setPositiveButton
                CrysStore.removeKioku(f, gone)
                // continue this file next run, so exactly the removed ones get read again
                CrysStore.setOutput(this, f.name)
                Toast.makeText(
                    this,
                    "Removed ${gone.size}. Start a run (continuing ${f.name}) to read them again.",
                    Toast.LENGTH_LONG,
                ).show()
                rebuild()
            }
            .show()
    }

    /** Delete a whole result file (after asking). A run continuing it starts a new file instead. */
    private fun deleteFileDialog(f: File) {
        if (ToolService.instance?.crys?.running == true) {
            Toast.makeText(this, "Stop the running read first", Toast.LENGTH_SHORT).show()
            return
        }
        AlertDialog.Builder(activity)
            .setTitle("Delete ${f.name}?")
            .setMessage("All ${CrysStore.kiokuCount(f)} kioku in it are gone for good (share or save it first if you want a copy).")
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Delete") { _, _ ->
                if (!f.delete()) {
                    Toast.makeText(this, "Could not delete ${f.name}", Toast.LENGTH_SHORT).show()
                    return@setPositiveButton
                }
                if (CrysStore.output(this) == f.name) CrysStore.setOutput(this, "")
                Toast.makeText(this, "Deleted ${f.name}", Toast.LENGTH_SHORT).show()
                rebuild()
            }
            .show()
    }

    /** Find the game among the installed launcher apps by its name. */
    private fun openGame() {
        val launcher = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        val game = packageManager.queryIntentActivities(launcher, 0).firstOrNull {
            val label = it.loadLabel(packageManager).toString().lowercase()
            "exedra" in label || "madoka" in label || "まどドラ" in label
        }
        if (game == null) {
            Toast.makeText(this, "Couldn't find the game; open it yourself", Toast.LENGTH_LONG).show()
            return
        }
        startActivity(packageManager.getLaunchIntentForPackage(game.activityInfo.packageName) ?: return)
    }
}

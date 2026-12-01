package io.github.thefrozenfishy.crysreader

import android.app.Activity
import android.app.AlertDialog
import android.content.ComponentName
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsetsController
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.ScrollView
import android.widget.Toast
import java.io.File

/** Setup checklist, settings, open the game, the result files and the latest log, as cards. */
class MainActivity : Activity() {
    private lateinit var root: LinearLayout
    private lateinit var p: Palette

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        actionBar?.hide() // the page has its own title
        root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(20), dp(16), dp(32))
        }
        setContentView(ScrollView(this).apply { addView(root) })
    }

    override fun onResume() {
        super.onResume()
        build()
    }

    private fun dp(v: Int) = Look.dp(this, v)

    /** Colours follow the phone's dark/light setting (re-read on every resume). */
    private fun applyColours() {
        p = Look.palette(this)
        window.decorView.setBackgroundColor(p.bg)
        @Suppress("DEPRECATION")
        window.statusBarColor = p.bg
        @Suppress("DEPRECATION")
        window.navigationBarColor = p.bg
        val light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
        window.insetsController?.setSystemBarsAppearance(if (p.dark) 0 else light, light)
    }

    // ------------------------------------------------------------------ building blocks

    /** A rounded panel with a gold-tinted border and a small gold section title. */
    private fun card(title: String, fill: LinearLayout.() -> Unit) {
        val c = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = Look.rounded(this@MainActivity, p.panel, 18, p.border)
            setPadding(dp(16), dp(14), dp(16), dp(14))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                .apply { topMargin = dp(12) }
        }
        c.addView(Look.text(this, p, title.uppercase(), 12f, p.accentStrong, bold = true).apply { letterSpacing = 0.08f })
        c.fill()
        root.addView(c)
    }

    private fun LinearLayout.para(t: String, color: Int = p.text, sp: Float = 14f) =
        addView(Look.text(this@MainActivity, p, t, sp, color).apply { setPadding(0, dp(6), 0, dp(2)) })

    private fun LinearLayout.action(label: String, accent: Boolean = false, onClick: () -> Unit) =
        addView(Look.button(this@MainActivity, p, label, accent, onClick = onClick).apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                .apply { topMargin = dp(8) }
        })

    private fun LinearLayout.buttonRow(vararg buttons: Pair<String, () -> Unit>) {
        val row = LinearLayout(this@MainActivity).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(6), 0, 0)
        }
        for ((label, f) in buttons) {
            row.addView(Look.button(this@MainActivity, p, label, small = true, onClick = f).apply {
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) }
            })
        }
        addView(row)
    }

    private fun serviceEnabled(): Boolean {
        val me = ComponentName(this, CrysService::class.java)
        val enabled = Settings.Secure.getString(contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES) ?: ""
        return enabled.split(':').any { ComponentName.unflattenFromString(it) == me }
    }

    // ------------------------------------------------------------------ the page

    private fun build() {
        applyColours()
        root.removeAllViews()
        root.addView(Look.text(this, p, getString(R.string.app_name), 26f, p.accent, bold = true))
        root.addView(Look.text(this, p, "Reads the crystalis, levels and ascension of every kioku into a file for TFF's Exedra Toolbox.", 14f, p.muted)
            .apply { setPadding(0, dp(4), 0, dp(4)) })

        card("1. Setup") {
            if (serviceEnabled()) {
                para("✓ Accessibility service is on.", p.success)
                if (CrysService.instance?.overlayShown == false) {
                    para("The panel is closed.", p.muted)
                    action("Show the panel") { CrysService.instance?.showOverlay() }
                } else {
                    para("The panel sits in the top-left corner of the screen. Start shrinks it to a bubble you can drag along the edges; drag the bubble onto ✕ at the bottom to close it.", p.muted, 13f)
                }
            } else {
                para("✗ Turn on the accessibility service. It takes the screenshots and does the taps while you watch; it only acts when you press Start.", p.danger)
                action("Open accessibility settings", accent = true) { startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)) }
                para("Find \"Crys Reader\" under Installed apps / Downloaded apps and turn it on.\n\n" +
                    "If the switch is greyed out (\"Restricted setting\"): open App info below, tap ⋮ in the top-right corner, " +
                    "choose \"Allow restricted settings\", confirm, then come back and turn it on.", p.muted, 13f)
                action("Open app info") {
                    startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName")))
                }
            }
        }

        val files = Store.files(this)
        card("2. Settings") {
            para("Output", p.muted, 13f)
            val current = Store.output(this@MainActivity)
            val outputs = RadioGroup(this@MainActivity)
            outputs.addView(RadioButton(this@MainActivity).apply {
                text = "New file (${Store.nextFile(this@MainActivity).name})"
                id = View.generateViewId()
                Look.tint(p, this)
                isChecked = current.isEmpty() || files.none { it.name == current }
                setOnClickListener { Store.setOutput(this@MainActivity, "") }
            })
            for (f in files) {
                outputs.addView(RadioButton(this@MainActivity).apply {
                    text = "Continue ${f.name} (${Store.kiokuCount(f)} kioku, skips those already read)"
                    id = View.generateViewId()
                    Look.tint(p, this)
                    isChecked = f.name == current
                    setOnClickListener { Store.setOutput(this@MainActivity, f.name) }
                })
            }
            addView(outputs)

            addView(CheckBox(this@MainActivity).apply {
                text = "Only read levels (skip crys)"
                Look.tint(p, this)
                isChecked = Store.skipCrys(this@MainActivity)
                setOnCheckedChangeListener { _, v -> Store.setSkipCrys(this@MainActivity, v) }
            })

            para("Speed (slower if animations get cut off on your phone)", p.muted, 13f)
            val speeds = listOf("Normal" to 1f, "Slow" to 1.5f, "Very slow" to 2f)
            val speedGroup = RadioGroup(this@MainActivity).apply { orientation = RadioGroup.HORIZONTAL }
            val chosen = Store.speed(this@MainActivity)
            for ((label, v) in speeds) {
                speedGroup.addView(RadioButton(this@MainActivity).apply {
                    text = label
                    id = View.generateViewId()
                    Look.tint(p, this)
                    isChecked = chosen == v
                    setOnClickListener { Store.setSpeed(this@MainActivity, v) }
                })
            }
            addView(speedGroup)
        }

        card("3. Run") {
            para("Open the game, go to any kioku's Crystalis tab (remove filters if you want all kioku, crys sorted gold first), " +
                "then press Start on the panel. Pause and Stop are there too; progress is saved after every kioku.", p.muted, 13f)
            action("Open the game", accent = true) {
                CrysService.instance?.showOverlay()
                openGame()
            }
        }

        card("4. Results") {
            if (files.isEmpty()) {
                para("No results yet.", p.muted)
            } else {
                para("Send to Toolbox opens the Exedra Toolbox in your browser with the reading already in it; it shows what changed before saving anything.", p.muted, 13f)
                for (f in files.reversed()) {
                    addView(Look.text(this@MainActivity, p, "${f.name}  ·  ${Store.kiokuCount(f)} kioku", 15f, p.text, bold = true)
                        .apply { setPadding(0, dp(12), 0, 0) })
                    action("Send to Toolbox", accent = true) {
                        try {
                            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(Store.toolboxLink(f))))
                        } catch (e: Exception) {
                            Toast.makeText(this@MainActivity, "No browser found", Toast.LENGTH_SHORT).show()
                        }
                    }
                    buttonRow(
                        "Share" to { Store.share(this@MainActivity, f) },
                        "Save to Downloads" to {
                            val ok = try { Store.saveToDownloads(this@MainActivity, f) } catch (e: Exception) { false }
                            Toast.makeText(this@MainActivity, if (ok) "Saved to Downloads/CrysReader" else "Could not save", Toast.LENGTH_SHORT).show()
                        },
                        "Remove kioku…" to { removeKiokuDialog(f) },
                    )
                }
            }
        }

        card("Logs") {
            val log = RunLog.latest(this@MainActivity)
            if (log == null) {
                para("Every run writes a log (the last 5 are kept). If something goes wrong, share the latest one with TFF.", p.muted, 13f)
            } else {
                para("Latest run: ${log.name} (${log.length() / 1024} KB). If something went wrong, share this with TFF.", p.muted, 13f)
                action("Share latest log") { Store.share(this@MainActivity, log, "text/plain") }
            }
        }
    }

    /**
     * Pick kioku to drop from [f]. Continuing that file afterwards reads only those again
     * (the reader skips kioku already in the file).
     */
    private fun removeKiokuDialog(f: File) {
        if (CrysService.instance?.running == true) {
            Toast.makeText(this, "Stop the running read first", Toast.LENGTH_SHORT).show()
            return
        }
        val names = Store.kioku(f)
        if (names.isEmpty()) {
            Toast.makeText(this, "No kioku in ${f.name}", Toast.LENGTH_SHORT).show()
            return
        }
        val picked = BooleanArray(names.size)
        AlertDialog.Builder(this)
            .setTitle("Remove from ${f.name}")
            .setMultiChoiceItems(names.toTypedArray(), picked) { _, i, on -> picked[i] = on }
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Remove") { _, _ ->
                val gone = names.filterIndexed { i, _ -> picked[i] }
                if (gone.isEmpty()) return@setPositiveButton
                Store.removeKioku(f, gone)
                // continue this file next run, so exactly the removed ones get read again
                Store.setOutput(this, f.name)
                Toast.makeText(
                    this,
                    "Removed ${gone.size}. Start a run (continuing ${f.name}) to read them again.",
                    Toast.LENGTH_LONG,
                ).show()
                build()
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

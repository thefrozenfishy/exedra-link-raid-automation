package io.github.thefrozenfishy.crysreader

import android.app.Activity
import android.app.AlertDialog
import android.content.ComponentName
import android.content.Intent
import android.graphics.Typeface
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.util.TypedValue
import android.view.View
import android.widget.Button
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import java.io.File

/** Setup checklist, settings, open the game, and the result files. */
class MainActivity : Activity() {
    private lateinit var root: LinearLayout

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(16), dp(16), dp(24))
        }
        setContentView(ScrollView(this).apply { addView(root) })
    }

    override fun onResume() {
        super.onResume()
        build()
    }

    private fun dp(v: Int): Int =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics).toInt()

    private fun heading(t: String) = root.addView(TextView(this).apply {
        text = t
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
        setTypeface(typeface, Typeface.BOLD)
        setPadding(0, dp(18), 0, dp(6))
    })

    private fun para(t: String) = root.addView(TextView(this).apply {
        text = t
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
        setPadding(0, dp(2), 0, dp(6))
    })

    private fun action(label: String, onClick: () -> Unit) = root.addView(Button(this).apply {
        text = label
        isAllCaps = false
        setOnClickListener { onClick() }
    })

    private fun serviceEnabled(): Boolean {
        val me = ComponentName(this, CrysService::class.java)
        val enabled = Settings.Secure.getString(contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES) ?: ""
        return enabled.split(':').any { ComponentName.unflattenFromString(it) == me }
    }

    private fun build() {
        root.removeAllViews()
        root.addView(TextView(this).apply {
            text = getString(R.string.app_name)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 24f)
            setTypeface(typeface, Typeface.BOLD)
        })
        para("Reads the crystalis, levels and ascension of every kioku into a file for TFF's Exedra Toolbox.")

        // ---- setup
        heading("1. Setup")
        if (serviceEnabled()) {
            para("✓ Accessibility service is on. A small panel appears in the top-left corner of the screen; \"—\" turns it into a bubble you can drag along the edges.")
        } else {
            para("✗ Turn on the accessibility service. It takes the screenshots and does the taps while you watch; it only acts when you press Start.")
            action("Open accessibility settings") { startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)) }
            para("Find \"Crys Reader\" under Installed apps / Downloaded apps and turn it on.\n\n" +
                "If the switch is greyed out (\"Restricted setting\"): open App info below, tap ⋮ in the top-right corner, " +
                "choose \"Allow restricted settings\", confirm, then come back and turn it on.")
            action("Open app info") {
                startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName")))
            }
        }

        // ---- settings
        heading("2. Settings")
        para("Output")
        val files = Store.files(this)
        val current = Store.output(this)
        val outputs = RadioGroup(this)
        val newBtn = RadioButton(this).apply {
            text = "New file (${Store.nextFile(this@MainActivity).name})"
            id = View.generateViewId()
            isChecked = current.isEmpty() || files.none { it.name == current }
            setOnClickListener { Store.setOutput(this@MainActivity, "") }
        }
        outputs.addView(newBtn)
        for (f in files) {
            outputs.addView(RadioButton(this).apply {
                text = "Continue ${f.name} (${Store.kiokuCount(f)} kioku, skips those already read)"
                id = View.generateViewId()
                isChecked = f.name == current
                setOnClickListener { Store.setOutput(this@MainActivity, f.name) }
            })
        }
        root.addView(outputs)

        root.addView(CheckBox(this).apply {
            text = "Only read levels (skip crys)"
            isChecked = Store.skipCrys(this@MainActivity)
            setOnCheckedChangeListener { _, v -> Store.setSkipCrys(this@MainActivity, v) }
        })

        para("Speed (slower if animations get cut off on your phone)")
        val speeds = listOf("Normal" to 1f, "Slow" to 1.5f, "Very slow" to 2f)
        val speedGroup = RadioGroup(this).apply { orientation = RadioGroup.HORIZONTAL }
        val chosen = Store.speed(this)
        for ((label, v) in speeds) {
            speedGroup.addView(RadioButton(this).apply {
                text = label
                id = View.generateViewId()
                isChecked = chosen == v
                setOnClickListener { Store.setSpeed(this@MainActivity, v) }
            })
        }
        root.addView(speedGroup)

        // ---- run
        heading("3. Run")
        para("Open the game, go to any kioku's Crystalis tab (remove filters if you want all kioku, crys sorted gold first), " +
            "then press Start on the panel in the top-left corner. Pause and Stop are there too; progress is saved after every kioku.")
        action("Open the game") { openGame() }

        // ---- results
        heading("4. Results")
        if (files.isEmpty()) {
            para("No results yet.")
        } else {
            para("Import a file in the Exedra Toolbox (character-crys page). Share it to yourself, or save it to Downloads and pick it in the browser.")
            for (f in files.reversed()) {
                para("${f.name}: ${Store.kiokuCount(f)} kioku")
                val row = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
                row.addView(Button(this).apply {
                    text = "Share"
                    isAllCaps = false
                    setOnClickListener { Store.share(this@MainActivity, f) }
                })
                row.addView(Button(this).apply {
                    text = "Save to Downloads"
                    isAllCaps = false
                    setOnClickListener {
                        val ok = try { Store.saveToDownloads(this@MainActivity, f) } catch (e: Exception) { false }
                        Toast.makeText(this@MainActivity, if (ok) "Saved to Downloads/CrysReader" else "Could not save", Toast.LENGTH_SHORT).show()
                    }
                })
                root.addView(row)
                action("Remove kioku (to read them again)…") { removeKiokuDialog(f) }
            }
            action("Open the Exedra Toolbox") {
                startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://thefrozenfishy.github.io/exedra-dmg-calc/#/character-crys")))
            }
        }

        // ---- logs
        heading("Logs")
        val log = RunLog.latest(this)
        if (log == null) {
            para("Every run writes a log (the last 5 are kept). If something goes wrong, share the latest one with the developer.")
        } else {
            para("Latest run: ${log.name} (${log.length() / 1024} KB). If something went wrong, share this with the developer.")
            action("Share latest log") { Store.share(this, log, "text/plain") }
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

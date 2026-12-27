package io.github.thefrozenfishy.linkraid

import android.app.Activity
import android.content.ComponentName
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsetsController
import android.widget.ArrayAdapter
import android.widget.CheckBox
import android.widget.EditText
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.ScrollView
import android.widget.Spinner
import android.widget.TextView
import android.widget.Toast
import io.github.thefrozenfishy.linkraid.crys.CrysPage
import io.github.thefrozenfishy.linkraid.crys.CrysStore
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL

/**
 * The app, with a tool per tab in the bottom nav bar (remembered: [ToolService.mode], and for
 * the crys tools [CrysStore.tool]):
 * - link raid: setup checklist, every setting (the same pages as the PC app, drawn from the
 *   kernel's form via [Native.form]; saved straight into the same ini file), friends / hates,
 *   Start, logs. Start runs the bot and opens the game; a bubble over the game shows it is running.
 * - crys reader and crys reroller: [CrysPage]; started from their panel over the game.
 */
class MainActivity : Activity() {
    private lateinit var root: LinearLayout
    private lateinit var nav: LinearLayout
    private lateinit var p: Palette
    private val form by lazy { JSONObject(Native.form()) }
    private var page = 0

    /** Text boxes that hold a value the bot would reject, by "section.key". */
    private val invalid = mutableSetOf<String>()
    private var problemView: TextView? = null
    private var startButton: View? = null
    private var community: Int? = null
    private var communityView: TextView? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        actionBar?.hide() // the page has its own title
        root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(20), dp(16), dp(32))
        }
        // the page scrolls; the tool tabs stay at the bottom (like a phone app's nav bar)
        nav = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(ScrollView(this@MainActivity).apply { addView(root) }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
            addView(nav, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        })
        fetchCommunityCount()
        fetchLatestVersion()
    }

    override fun onResume() {
        super.onResume()
        // the crys reader's panel is for over the game: not on top of the app itself
        val crys = ToolService.instance?.crys
        if (crys != null && !crys.running) crys.hideOverlay()
        build()
    }

    /** Leaving the app in crys mode (to the game): its panel comes up, ready to Start. */
    override fun onStop() {
        super.onStop()
        if (ToolService.mode(this) == ToolService.Mode.CRYS) ToolService.instance?.crys?.showOverlay()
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
    private fun card(title: String, fill: LinearLayout.() -> Unit): LinearLayout {
        val c = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = Look.rounded(this@MainActivity, p.panel, 18, p.border)
            setPadding(dp(16), dp(14), dp(16), dp(14))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                .apply { topMargin = dp(12) }
        }
        if (title.isNotEmpty()) {
            c.addView(Look.text(this, p, title.uppercase(), 12f, p.accentStrong, bold = true).apply { letterSpacing = 0.08f })
        }
        c.fill()
        root.addView(c)
        return c
    }

    private fun LinearLayout.para(t: String, color: Int = p.text, sp: Float = 14f) =
        Look.text(this@MainActivity, p, t, sp, color).apply { setPadding(0, dp(6), 0, dp(2)) }.also { addView(it) }

    private fun LinearLayout.action(label: String, accent: Boolean = false, onClick: () -> Unit) =
        Look.button(this@MainActivity, p, label, accent, onClick = onClick).apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                .apply { topMargin = dp(8) }
        }.also { addView(it) }

    private fun edit(text: String, hint: String = "", multiLine: Boolean = false) = EditText(this).apply {
        setText(text)
        this.hint = hint
        setTextColor(p.text)
        setHintTextColor(p.muted)
        setTextSize(android.util.TypedValue.COMPLEX_UNIT_SP, 14f)
        background = Look.rounded(this@MainActivity, p.buttonFill, 12, p.buttonStroke)
        setPadding(dp(12), dp(8), dp(12), dp(8))
        if (multiLine) {
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            minLines = 5
            gravity = Gravity.TOP or Gravity.START
        } else {
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            setSingleLine(true)
        }
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            .apply { topMargin = dp(4) }
    }

    private fun onChange(e: EditText, f: (String) -> Unit) = e.addTextChangedListener(object : TextWatcher {
        override fun beforeTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
        override fun onTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
        override fun afterTextChanged(s: Editable?) = f(s?.toString() ?: "")
    })

    private fun serviceEnabled(): Boolean {
        val me = ComponentName(this, ToolService::class.java)
        val enabled = Settings.Secure.getString(contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES) ?: ""
        return enabled.split(':').any { ComponentName.unflattenFromString(it) == me }
    }

    private fun ini() = Store.ini(this)

    private fun set(section: String, key: String, value: String) {
        val cur = ini()
        if (Native.iniGet(cur, section, key) == value.trim()) return
        Store.setIni(this, Native.iniSet(cur, section, key, value))
        refreshProblems()
    }

    private fun on(v: String) = v.trim().lowercase() in setOf("1", "yes", "true", "on")

    // ------------------------------------------------------------------ the page

    /** The three tools, as a phone app's bottom nav bar: Link Raid, Crys Reader, Reroller. */
    private enum class Tab(val label: String, val icon: String) { RAID("Autoplayer", "⚔"), READ("Crys Reader", "◆"), REROLL("Reroller", "↻") }

    private fun currentTab(): Tab = when {
        ToolService.mode(this) == ToolService.Mode.RAID -> Tab.RAID
        CrysStore.rerolling(this) -> Tab.REROLL
        else -> Tab.READ
    }

    private fun buildNav() {
        nav.removeAllViews()
        nav.setBackgroundColor(p.panel)
        nav.setPadding(0, dp(6), 0, dp(8))
        val current = currentTab()
        for (t in Tab.values()) {
            val on = t == current
            val colour = if (on) p.accent else p.muted
            nav.addView(LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                gravity = android.view.Gravity.CENTER
                isClickable = true
                isFocusable = true
                addView(Look.text(this@MainActivity, p, t.icon, 20f, colour, bold = on).apply { gravity = android.view.Gravity.CENTER })
                addView(Look.text(this@MainActivity, p, t.label, 12f, colour, bold = on).apply { gravity = android.view.Gravity.CENTER })
                setOnClickListener {
                    if (t == currentTab()) return@setOnClickListener
                    if (ToolService.instance?.running == true) {
                        Toast.makeText(this@MainActivity, "Stop the running tool first", Toast.LENGTH_SHORT).show()
                        return@setOnClickListener
                    }
                    when (t) {
                        Tab.RAID -> ToolService.setMode(this@MainActivity, ToolService.Mode.RAID)
                        Tab.READ -> {
                            CrysStore.setTool(this@MainActivity, "read")
                            ToolService.setMode(this@MainActivity, ToolService.Mode.CRYS)
                        }
                        Tab.REROLL -> {
                            CrysStore.setTool(this@MainActivity, "reroll")
                            ToolService.setMode(this@MainActivity, ToolService.Mode.CRYS)
                        }
                    }
                    build()
                }
            }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        }
    }

    private fun build() {
        applyColours()
        invalid.clear()
        problemView = null
        startButton = null
        communityView = null
        root.removeAllViews()
        buildNav()
        val mode = ToolService.mode(this)
        val title = when (currentTab()) {
            Tab.RAID -> "Autoplayer"
            Tab.READ -> "Crys Reader"
            Tab.REROLL -> "Crys Reroller"
        }
        root.addView(Look.text(this, p, title, 26f, p.accent, bold = true))
        screenWarning()
        bannerSlot = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        root.addView(bannerSlot)
        showUpdateBanner()
        if (mode == ToolService.Mode.CRYS) {
            CrysPage(this, root, p) { build() }.build()
            return
        }
        root.addView(Look.text(this, p, "Plays link raid, farms crys and does your daily chores for you, like the PC version.", 14f, p.muted)
            .apply { setPadding(0, dp(4), 0, dp(4)) })

        val enabled = serviceEnabled()
        card("1. Setup") {
            if (enabled) {
                para("✓ Accessibility service is on.", p.success)
            } else {
                para("✗ Turn on the accessibility service. It takes the screenshots and does the taps; it only acts after you press Start.", p.danger)
                action("Open accessibility settings", accent = true) { startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)) }
                para("Find \"TFF\" under Installed apps / Downloaded apps and turn it on.\n\n" +
                    "If the switch is greyed out (\"Restricted setting\"): open App info below, tap ⋮ in the top-right corner, " +
                    "choose \"Allow restricted settings\", confirm, then come back and turn it on.", p.muted, 13f)
                action("Open app info") {
                    startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName")))
                }
            }
            // a cloned copy (Island / work profile, dual apps): which one Start opens
            if (GameLauncher.games(this@MainActivity).size > 1) {
                val g = GameLauncher.current(this@MainActivity)
                para("Game: " + (g?.label ?: "asks when you press Start"), p.muted, 13f)
                action("Choose which game to open") { GameLauncher.choose(this@MainActivity) { build() } }
            }
        }

        card("2. Settings") { settingsUi() }

        card("3. Run") {
            val running = ToolService.instance?.raid?.running == true
            if (running) {
                para("Running. The bubble over the game shows it; tap it to pause or stop.", p.success, 13f)
                action("Open the game", accent = true) { openGame() }
                action("Stop") {
                    ToolService.instance?.raid?.stopRun()
                    Toast.makeText(this@MainActivity, "Stopping", Toast.LENGTH_SHORT).show()
                    root.postDelayed({ build() }, 800)
                }
            } else {
                para("Start opens the game and plays from whatever screen it is on. A small bubble shows it is running: " +
                    "tap it for the current screen, Pause / Stop and a way back here. Drag it onto ✕ at the bottom to stop.", p.muted, 13f)
                startButton = action("Start Autoplayer", accent = true) { start() }
                problemView = para("", p.danger, 13f)
                refreshProblems()
            }
        }

        card("Logs") {
            val log = RunLog.latest(this@MainActivity)
            if (log == null) {
                para("Every run writes a log (the last 5 are kept). If something goes wrong, share the latest one with TFF.", p.muted, 13f)
            } else {
                para("Latest run: ${log.name} (${log.length() / 1024} KB). If something went wrong, share this with TFF.", p.muted, 13f)
                action("Share latest log") { Store.share(this@MainActivity, log) }
            }
            para("Gold drops, EX drops and daily rewards (when turned on) are saved in Pictures/LinkRaid.", p.muted, 13f)
            action("Share the settings file") { Store.share(this@MainActivity, Store.settingsFile(this@MainActivity)) }
        }
    }

    private fun refreshProblems() {
        val v = problemView ?: return
        val problem = if (invalid.isNotEmpty()) "Fix the settings marked in red first." else Native.problems(ini())
        v.text = problem
        v.visibility = if (problem.isEmpty()) View.GONE else View.VISIBLE
        startButton?.isEnabled = problem.isEmpty()
        startButton?.alpha = if (problem.isEmpty()) 1f else 0.5f
    }

    private fun start() {
        val svc = ToolService.instance?.raid
        if (svc == null || !serviceEnabled()) {
            Toast.makeText(this, "Turn on the accessibility service first (1. Setup)", Toast.LENGTH_LONG).show()
            return
        }
        val err = svc.startRun()
        if (err != null) {
            Toast.makeText(this, err, Toast.LENGTH_LONG).show()
            return
        }
        openGame()
    }

    // ------------------------------------------------------------------ settings

    private fun LinearLayout.settingsUi() {
        val pages = form.getJSONArray("pages")
        // page tabs
        val tabs = LinearLayout(this@MainActivity).apply { orientation = LinearLayout.HORIZONTAL; setPadding(0, dp(8), 0, dp(4)) }
        for (i in 0 until pages.length()) {
            val title = pages.getJSONObject(i).getString("title")
            tabs.addView(Look.button(this@MainActivity, p, title, accent = i == page, small = true) {
                page = i
                build()
            }.apply {
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                    .apply { marginEnd = dp(6) }
                if (i != page) setTextColor(p.muted)
            })
        }
        addView(HorizontalScrollView(this@MainActivity).apply {
            isHorizontalScrollBarEnabled = false
            addView(tabs)
        })
        val pg = pages.getJSONObject(page)
        if (pg.getString("intro").isNotEmpty()) para(pg.getString("intro"), p.muted, 13f)
        val cur = ini()
        if (pg.getBoolean("teams")) {
            val default = Native.iniGet(cur, "general", "default_team")
            val teams = form.getJSONArray("teams")
            for (i in 0 until teams.length()) {
                val t = teams.getJSONObject(i)
                val key = t.getString("key")
                val row = LinearLayout(this@MainActivity).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(0, dp(2), 0, dp(2))
                }
                row.addView(Look.text(this@MainActivity, p, t.getString("label"), 14f).apply {
                    layoutParams = LinearLayout.LayoutParams(dp(64), ViewGroup.LayoutParams.WRAP_CONTENT)
                })
                val e = edit(Native.iniGet(cur, "team_overrides", key), default).apply {
                    layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
                }
                onChange(e) { set("team_overrides", key, it) }
                row.addView(e)
                addView(row)
            }
            return
        }
        val fields = pg.getJSONArray("fields")
        for (i in 0 until fields.length()) {
            val f = fields.getJSONObject(i)
            val needs = f.optString("needs", "")
            if (needs.isNotEmpty() && needs != "null" && !on(Native.iniGet(cur, f.getString("section"), needs))) continue
            field(f, cur)
        }
        if (pg.getBoolean("lists")) listsUi()
        if (pg.optBoolean("pvp_list")) pvpListUi()
    }

    /** The PvP no-fight list (pvp_no_fight.txt in the app's storage; the bot adds players it lost to). */
    private fun LinearLayout.pvpListUi() {
        val text = Store.pvpAvoid(this@MainActivity)
        addView(View(this@MainActivity).apply { layoutParams = LinearLayout.LayoutParams(1, dp(12)) })
        val head = Look.text(this@MainActivity, p, "PvP no-fight list (${Store.nameCount(text)} names)", 14f, p.text, bold = true)
        addView(head)
        addView(Look.text(this@MainActivity, p, "One player name per line: never picked as a PvP opponent. Players it loses to are added here.", 12f, p.muted))
        val e = edit(text, multiLine = true)
        onChange(e) { t ->
            Store.setPvpAvoid(this@MainActivity, t)
            head.text = "PvP no-fight list (${Store.nameCount(t)} names)"
        }
        addView(e)
    }

    private fun LinearLayout.field(f: JSONObject, cur: String) {
        val section = f.getString("section")
        val key = f.getString("key")
        val label = f.getString("label")
        val kind = f.getJSONObject("kind")
        val value = Native.iniGet(cur, section, key)
        val gap = View(this@MainActivity).apply { layoutParams = LinearLayout.LayoutParams(1, dp(8)) }
        addView(gap)
        when (kind.getString("type")) {
            "bool" -> addView(CheckBox(this@MainActivity).apply {
                text = label
                Look.tint(p, this)
                isChecked = on(value)
                setOnCheckedChangeListener { _, v ->
                    set(section, key, if (v) "true" else "false")
                    build() // settings that depend on this one appear / disappear
                }
            })
            "choice" -> {
                addView(Look.text(this@MainActivity, p, label, 14f))
                val opts = kind.getJSONArray("options").let { a -> List(a.length()) { a.getString(it) } }
                val norm = { s: String -> s.replace(" ", "").lowercase() }
                val chosen = opts.indexOfFirst { norm(it) == norm(value) }
                if (kind.optBoolean("icons")) {
                    // the elements as their in-game icons (res/drawable-nodpi/element_<name>.png)
                    addView(iconChoice(opts, chosen) { set(section, key, it) })
                } else if (opts.size > 6) {
                    val sp = Spinner(this@MainActivity)
                    sp.adapter = ArrayAdapter(this@MainActivity, android.R.layout.simple_spinner_dropdown_item, opts)
                    if (chosen >= 0) sp.setSelection(chosen)
                    sp.background = Look.rounded(this@MainActivity, p.buttonFill, 12, p.buttonStroke)
                    sp.onItemSelectedListener = object : android.widget.AdapterView.OnItemSelectedListener {
                        override fun onItemSelected(parent: android.widget.AdapterView<*>?, v: View?, pos: Int, id: Long) {
                            (v as? TextView)?.setTextColor(p.text)
                            set(section, key, opts[pos])
                        }
                        override fun onNothingSelected(parent: android.widget.AdapterView<*>?) {}
                    }
                    addView(sp)
                } else {
                    val g = RadioGroup(this@MainActivity)
                    for ((i, o) in opts.withIndex()) {
                        g.addView(RadioButton(this@MainActivity).apply {
                            text = o
                            id = View.generateViewId()
                            Look.tint(p, this)
                            isChecked = i == chosen
                            setOnClickListener { set(section, key, o) }
                        })
                    }
                    addView(g)
                }
            }
            "speed" -> {
                addView(Look.text(this@MainActivity, p, label, 14f))
                val speeds = listOf("Normal" to "1", "Slow" to "1.5", "Very slow" to "2")
                val g = RadioGroup(this@MainActivity).apply { orientation = RadioGroup.HORIZONTAL }
                val v = value.toFloatOrNull() ?: 1f
                for ((l, s) in speeds) {
                    g.addView(RadioButton(this@MainActivity).apply {
                        text = l
                        id = View.generateViewId()
                        Look.tint(p, this)
                        isChecked = kotlin.math.abs(v - s.toFloat()) < 0.001f
                        setOnClickListener { set(section, key, s) }
                    })
                }
                if (speeds.none { kotlin.math.abs(v - it.second.toFloat()) < 0.001f }) {
                    g.addView(RadioButton(this@MainActivity).apply {
                        text = "Custom ($value)"
                        id = View.generateViewId()
                        Look.tint(p, this)
                        isChecked = true
                    })
                }
                addView(g)
            }
            else -> { // text, level, levels
                addView(Look.text(this@MainActivity, p, label, 14f))
                val e = edit(value)
                val id = "$section.$key"
                onChange(e) { t ->
                    val err = Native.check(section, key, t)
                    if (err.isEmpty()) {
                        e.error = null
                        invalid.remove(id)
                        set(section, key, t)
                    } else {
                        e.error = err
                        invalid.add(id)
                        refreshProblems()
                    }
                }
                addView(e)
            }
        }
        val help = f.getString("help")
        if (help.isNotEmpty()) addView(Look.text(this@MainActivity, p, help, 12f, p.muted))
    }

    /** A row of icons, one per option; the chosen one framed in gold. */
    private fun iconChoice(opts: List<String>, chosen: Int, onPick: (String) -> Unit): LinearLayout {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(4), 0, dp(2))
        }
        val views = mutableListOf<ImageView>()
        fun mark(sel: Int) {
            for ((i, v) in views.withIndex()) {
                v.background = if (i == sel) Look.rounded(this, p.buttonFill, 12, p.accent) else null
            }
        }
        for ((i, o) in opts.withIndex()) {
            val res = when (o) {
                "flame" -> R.drawable.element_flame
                "aqua" -> R.drawable.element_aqua
                "forest" -> R.drawable.element_forest
                "light" -> R.drawable.element_light
                "dark" -> R.drawable.element_dark
                "void" -> R.drawable.element_void
                else -> 0
            }
            val v = ImageView(this).apply {
                if (res != 0) setImageResource(res)
                contentDescription = o.replaceFirstChar { it.uppercase() }
                setPadding(dp(6), dp(6), dp(6), dp(6))
                layoutParams = LinearLayout.LayoutParams(dp(48), dp(48)).apply { marginEnd = dp(4) }
                setOnClickListener {
                    mark(i)
                    onPick(o)
                }
            }
            views.add(v)
            row.addView(v)
        }
        mark(chosen)
        return row
    }

    private fun LinearLayout.listsUi() {
        for ((title, read, write) in listOf(
            Triple("Friends", { Store.friends(this@MainActivity) }, { t: String -> Store.setFriends(this@MainActivity, t) }),
            Triple("Hates", { Store.hates(this@MainActivity) }, { t: String -> Store.setHates(this@MainActivity, t) }),
        )) {
            val text = read()
            addView(View(this@MainActivity).apply { layoutParams = LinearLayout.LayoutParams(1, dp(12)) })
            val head = Look.text(this@MainActivity, p, "$title (${Store.nameCount(text)} names)", 14f, p.text, bold = true)
            addView(head)
            addView(Look.text(this@MainActivity, p, "One player name per line.", 12f, p.muted))
            val e = edit(text, multiLine = true)
            onChange(e) { t ->
                write(t)
                head.text = "$title (${Store.nameCount(t)} names)"
            }
            addView(e)
        }
        communityView = para(communityText(), p.muted, 13f)
        action("Add yourself to the community list") {
            try {
                startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://thefrozenfishy.github.io/exedra-dmg-calc/#/link-raid")))
            } catch (e: Exception) {
                Toast.makeText(this@MainActivity, "No browser found", Toast.LENGTH_SHORT).show()
            }
        }
    }

    private fun communityText() = community?.let { "Community list: $it players (fetched when the bot starts)." }
        ?: "Community list: fetched when the bot starts."

    /**
     * A warning when this screen's shape is not one the tools were tested on (16:9 to 22:9),
     * e.g. a fold phone unfolded. Checked on every page build: folding or unfolding recreates
     * the activity, so the warning follows the screen the app is on now.
     */
    private fun screenWarning() {
        val b = windowManager.maximumWindowMetrics.bounds
        val (w, h) = maxOf(b.width(), b.height()) to minOf(b.width(), b.height())
        if (w <= 0 || h <= 0 || Native.aspectTested(w, h)) return
        val ratio = String.format(java.util.Locale.US, "%.1f:9", 9f * w / h)
        root.addView(Look.text(this, p, "Warning: this screen's shape (${w}×${h}, about $ratio) is not one the tools are tested on (16:9 to 22:9), so they might not work on this phone. If you can, change your phone's screen ratio, or on a fold phone use the outer screen.", 14f, p.text).apply {
            background = Look.rounded(this@MainActivity, p.buttonFill, 12, p.danger)
            setPadding(dp(12), dp(10), dp(12), dp(10))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(8) }
        })
    }

    /** The screen changed (folded / unfolded) while the app stayed open: redraw with it. */
    override fun onConfigurationChanged(newConfig: android.content.res.Configuration) {
        super.onConfigurationChanged(newConfig)
        build()
    }

    /** The newer release and its changes (shells/cli/src/update.rs does the same on PC: keep the two in step). */
    private data class Change(val title: String, val body: String)
    private data class Update(val latest: String, val url: String, val dev: Boolean, val changes: List<Change>, val more: Int, val rest: List<Change>)

    private var update: Update? = null
    /** "…and N more" was tapped: every change is listed (until "Show fewer"). */
    private var allChanges = false
    private var bannerSlot: LinearLayout? = null

    /** Whether the banner lists the changes (else just its two lines): open until hidden, remembered. */
    private var updateDetails: Boolean
        get() = getSharedPreferences("ui", MODE_PRIVATE).getBoolean("update_details", true)
        set(v) = getSharedPreferences("ui", MODE_PRIVATE).edit().putBoolean("update_details", v).apply()

    /** "A new version is available" under the title (tap it for the release page), then the last
     *  change titles (Hide details folds them away). */
    private fun showUpdateBanner() {
        val slot = bannerSlot ?: return
        slot.removeAllViews()
        val u = update ?: return
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = Look.rounded(this@MainActivity, p.buttonFill, 12, p.accent)
            setPadding(dp(12), dp(10), dp(12), dp(10))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(8) }
        }
        val head = if (u.dev) "The latest release is ${u.latest} (this is a dev build). Tap to download."
        else "A new version is available (${u.latest}, you have ${appVersion()}). Tap to download."
        box.addView(Look.text(this, p, head, 14f, p.accent).apply {
            setOnClickListener { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(u.url))) }
        })
        if (u.changes.isNotEmpty()) {
            val open = updateDetails
            box.addView(LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                setPadding(0, dp(6), 0, dp(2))
                addView(Look.text(this@MainActivity, p, if (u.dev) "Latest changes" else "What you're missing", 13f, p.text, bold = true)
                    .apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f) })
                addView(Look.text(this@MainActivity, p, if (open) "Hide details" else "Show details", 12f, p.muted).apply {
                    paintFlags = paintFlags or android.graphics.Paint.UNDERLINE_TEXT_FLAG
                    setOnClickListener {
                        updateDetails = !open
                        showUpdateBanner()
                    }
                })
            })
            if (open) {
                for (c in u.changes) box.addView(Look.text(this, p, "• ${c.title}", 13f, p.text))
                if (u.more > 0) {
                    if (allChanges) for (c in u.rest) box.addView(Look.text(this, p, "• ${c.title}", 13f, p.text))
                    box.addView(Look.text(this, p, if (allChanges) "Show fewer" else "…and ${u.more} more", 12f, p.muted).apply {
                        paintFlags = paintFlags or android.graphics.Paint.UNDERLINE_TEXT_FLAG
                        setOnClickListener {
                            allChanges = !allChanges
                            showUpdateBanner()
                        }
                    })
                }
            }
        }
        slot.addView(box)
    }

    private fun appVersion(): String = try {
        packageManager.getPackageInfo(packageName, 0).versionName ?: "dev"
    } catch (e: Exception) {
        "dev"
    }

    private fun httpGet(url: String): String? = try {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 10_000
        c.readTimeout = 15_000
        c.setRequestProperty("User-Agent", "exedra-link-raid-automation")
        try {
            if (c.responseCode == 200) c.inputStream.bufferedReader().use { it.readText() } else null
        } finally {
            c.disconnect()
        }
    } catch (e: Exception) {
        null
    }

    /** A commit message as a title and a description (trailers dropped, long ones cut). */
    private fun splitMessage(m: String): Change {
        val lines = m.lines()
        val rest = lines.drop(1).map { it.trimEnd() }
            .filter { !it.startsWith("Co-authored-by:") && !it.startsWith("Signed-off-by:") }
            .dropWhile { it.isBlank() }
        val kept = rest.take(BODY_LINES).dropLastWhile { it.isBlank() }
        var body = kept.joinToString("\n")
        if (rest.drop(BODY_LINES).any { it.isNotBlank() }) body += "\n…"
        return Change(lines.firstOrNull()?.trim() ?: "", body)
    }

    /** Release builds are "v<run>": the changes after their own release. Dev builds ("dev-<run>")
     *  count as v1, so they always show the latest release and its last three changes. Changes are
     *  non-merge commits touching the code folders (not the boss schedule / community list), "Internal:"
     *  ones left out (see CONTRIBUTING.md). */
    private fun fetchLatestVersion() {
        val mineNum = appVersion().removePrefix("v").toIntOrNull()
        val dev = mineNum == null
        val mine = mineNum ?: 1
        Thread {
            val found = try {
                val tag = JSONObject(httpGet("$API/releases/latest") ?: "{}").optString("tag_name")
                val latest = tag.removePrefix("version-").removePrefix("v").toIntOrNull()
                if (latest == null || latest <= mine) null else {
                    val seen = HashSet<String>()
                    val code = ArrayList<Triple<String, String, String>>() // sha, date, message
                    for (path in CODE_PATHS) {
                        val a = org.json.JSONArray(httpGet("$API/commits?sha=$tag&path=$path&per_page=30") ?: "[]")
                        for (i in 0 until a.length()) {
                            val c = a.getJSONObject(i)
                            if ((c.optJSONArray("parents")?.length() ?: 0) > 1) continue
                            val sha = c.optString("sha")
                            if (!seen.add(sha)) continue
                            val commit = c.getJSONObject("commit")
                            if (commit.optString("message").lowercase().startsWith("internal:")) continue
                            code.add(Triple(sha, commit.optJSONObject("committer")?.optString("date") ?: "", commit.optString("message")))
                        }
                    }
                    code.sortByDescending { it.second }
                    var list: List<Triple<String, String, String>> = code
                    if (!dev) {
                        httpGet("$API/compare/version-$mine...$tag")?.let { b ->
                            val a = JSONObject(b).optJSONArray("commits")
                            if (a != null) {
                                val since = (0 until a.length()).map { a.getJSONObject(it).optString("sha") }.toHashSet()
                                list = code.filter { it.first in since }
                            }
                        }
                    }
                    Update("v$latest", "https://github.com/thefrozenfishy/exedra-link-raid-automation/releases/tag/$tag", dev,
                        list.take(SHOWN).map { splitMessage(it.third) }, maxOf(0, list.size - SHOWN),
                        list.drop(SHOWN).map { splitMessage(it.third) })
                }
            } catch (e: Exception) {
                null
            }
            // only the banner: rebuilding the page would take the focus out of a text box
            if (found != null) runOnUiThread {
                update = found
                showUpdateBanner()
            }
        }.start()
    }

    private fun fetchCommunityCount() {
        Thread {
            val n = try {
                val c = URL(COMMUNITY_URL).openConnection() as HttpURLConnection
                c.connectTimeout = 10_000
                c.readTimeout = 15_000
                try {
                    if (c.responseCode == 200) Store.nameCount(c.inputStream.bufferedReader().use { it.readText() }) else null
                } finally {
                    c.disconnect()
                }
            } catch (e: Exception) {
                null
            }
            // only the label: rebuilding the page would take the focus out of a text box
            if (n != null) runOnUiThread {
                community = n
                communityView?.text = communityText()
            }
        }.start()
    }

    private fun openGame() = GameLauncher.open(this)

    companion object {
        const val COMMUNITY_URL = "https://raw.githubusercontent.com/thefrozenfishy/exedra-link-raid-automation/main/community.txt"
        const val API = "https://api.github.com/repos/thefrozenfishy/exedra-link-raid-automation"
        /** The folders whose commits are patches (the exe and the APK are built from these). */
        val CODE_PATHS = listOf("core", "kernel", "crys", "shells")
        /** How many changes the banner lists, and description lines per change. */
        const val SHOWN = 3
        const val BODY_LINES = 8
    }
}

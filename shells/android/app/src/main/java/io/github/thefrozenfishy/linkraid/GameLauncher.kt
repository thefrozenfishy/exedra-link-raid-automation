package io.github.thefrozenfishy.linkraid

import android.app.Activity
import android.app.AlertDialog
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.LauncherApps
import android.os.Process
import android.os.UserHandle
import android.os.UserManager
import android.widget.Toast

/**
 * Finds and opens the game, also a copy of it cloned into a work profile (Island, Shelter, a
 * phone's own "dual apps"): with more than one the player picks which, and the pick is kept.
 * The bot itself only reads the screen, so it plays whichever copy is in front.
 */
object GameLauncher {
    class Game(val label: String, val component: ComponentName, val user: UserHandle, val key: String)

    private fun isGame(label: String) = label.lowercase().let { "exedra" in it || "madoka" in it || "まどドラ" in it }

    /** Every launchable copy of the game this app can see, in every profile it can reach. */
    fun games(ctx: Context): List<Game> {
        val la = ctx.getSystemService(LauncherApps::class.java)
        val um = ctx.getSystemService(UserManager::class.java)
        val me = Process.myUserHandle()
        val out = mutableListOf<Game>()
        val profiles = try { la.profiles } catch (e: Exception) { listOf(me) }
        for (user in profiles) {
            val acts = try { la.getActivityList(null, user) } catch (e: Exception) { emptyList() }
            for (a in acts) {
                val label = a.label.toString()
                if (!isGame(label)) continue
                val serial = um.getSerialNumberForUser(user)
                val where = when {
                    user == me -> ""
                    else -> " (work profile / Island)"
                }
                out += Game("$label$where", a.componentName, user, "$serial/${a.componentName.packageName}")
            }
        }
        if (out.isEmpty()) {
            // no LauncherApps answer: the plain lookup in this profile, as before
            val launcher = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
            ctx.packageManager.queryIntentActivities(launcher, 0)
                .filter { isGame(it.loadLabel(ctx.packageManager).toString()) }
                .forEach {
                    val c = ComponentName(it.activityInfo.packageName, it.activityInfo.name)
                    out += Game(it.loadLabel(ctx.packageManager).toString(), c, me, "${um.getSerialNumberForUser(me)}/${c.packageName}")
                }
        }
        // two in one profile ("dual apps" with their own package): tell them apart by package
        val dupes = out.groupBy { it.label }.filter { it.value.size > 1 }.keys
        return out.map { if (it.label in dupes) Game("${it.label} · ${it.component.packageName}", it.component, it.user, it.key) else it }
    }

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("app", Context.MODE_PRIVATE)
    private fun chosen(ctx: Context) = prefs(ctx).getString("game", null)

    /** The copy that Start / Open the game opens: the one picked, or the only one. */
    fun current(ctx: Context): Game? {
        val g = games(ctx)
        return g.firstOrNull { it.key == chosen(ctx) } ?: g.singleOrNull()
    }

    /** Opens the game; with several copies and none picked yet, asks which first. */
    fun open(a: Activity) {
        val g = games(a)
        val pick = g.firstOrNull { it.key == chosen(a) } ?: g.singleOrNull()
        when {
            g.isEmpty() -> Toast.makeText(a, "Couldn't find the game; open it yourself", Toast.LENGTH_LONG).show()
            pick != null -> launch(a, pick)
            else -> choose(a) { launch(a, it) }
        }
    }

    /** Asks which copy of the game to use and keeps the answer. */
    fun choose(a: Activity, then: (Game) -> Unit = {}) {
        val g = games(a)
        if (g.isEmpty()) {
            Toast.makeText(a, "Couldn't find the game", Toast.LENGTH_LONG).show()
            return
        }
        AlertDialog.Builder(a)
            .setTitle("Which game should it open?")
            .setItems(g.map { it.label }.toTypedArray()) { _, i ->
                prefs(a).edit().putString("game", g[i].key).apply()
                then(g[i])
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    private fun launch(a: Activity, g: Game) {
        try {
            a.getSystemService(LauncherApps::class.java).startMainActivity(g.component, g.user, null, null)
        } catch (e: Exception) {
            val i = a.packageManager.getLaunchIntentForPackage(g.component.packageName)
            if (i != null && g.user == Process.myUserHandle()) a.startActivity(i)
            else Toast.makeText(a, "Couldn't open ${g.label}; open it yourself, the bot plays whatever is on screen", Toast.LENGTH_LONG).show()
        }
    }
}

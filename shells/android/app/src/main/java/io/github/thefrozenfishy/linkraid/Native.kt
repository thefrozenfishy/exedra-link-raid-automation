package io.github.thefrozenfishy.linkraid

/** The Rust kernel (shells/android/rust, liblra_android.so): the bot and the settings form. */
object Native {
    init {
        System.loadLibrary("lra_android")
    }

    /**
     * Runs the bot until [stop] is called; blocks, so call it on a worker thread.
     * Returns JSON: {"ok": bool, "stopped": bool, "error": "..."}.
     */
    @JvmStatic
    external fun run(bridge: Bridge, ini: String, friends: String, hates: String, version: String): String

    /** Stop after the current step. */
    @JvmStatic
    external fun stop()

    @JvmStatic
    external fun setPaused(paused: Boolean)

    /** Whether the tools have been tested on a [width]x[height] screen (either orientation). */
    @JvmStatic
    external fun aspectTested(width: Int, height: Int): Boolean

    /** The settings screen: {"pages": [{title, intro, teams, lists, fields: [...]}], "teams": [...]}. */
    @JvmStatic
    external fun form(): String

    /** The ini with every default filled in (the PC versions write it back like this). */
    @JvmStatic
    external fun complete(ini: String): String

    @JvmStatic
    external fun iniGet(ini: String, section: String, key: String): String

    @JvmStatic
    external fun iniSet(ini: String, section: String, key: String, value: String): String

    /** Why [value] is not valid for this setting, "" if it is. */
    @JvmStatic
    external fun check(section: String, key: String, value: String): String

    /** Why the bot would refuse these settings, "" if it wouldn't. */
    @JvmStatic
    external fun problems(ini: String): String
}

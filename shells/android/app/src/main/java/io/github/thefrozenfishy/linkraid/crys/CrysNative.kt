package io.github.thefrozenfishy.linkraid.crys

/** The crys reader's Rust side (shells/android/rust/src/crys.rs, in liblra_android.so). */
object CrysNative {
    init {
        System.loadLibrary("lra_android")
    }

    /**
     * Runs the crys reader until it finishes or [stop] is called; blocks, so call it on a worker
     * thread. Returns JSON: {"ok": bool, "stopped": bool, "kioku": n, "error": "..."}.
     */
    @JvmStatic
    external fun run(bridge: CrysBridge, optionsJson: String, existingJson: String): String

    /** Stop after the current step. Progress is saved after every kioku. */
    @JvmStatic
    external fun stop()

    @JvmStatic
    external fun setPaused(paused: Boolean)
}

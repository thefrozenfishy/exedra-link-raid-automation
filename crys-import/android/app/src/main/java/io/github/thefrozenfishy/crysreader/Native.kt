package io.github.thefrozenfishy.crysreader

/** The Rust kernel (shells/android/rust, libcrys_android.so). */
object Native {
    init {
        System.loadLibrary("crys_android")
    }

    /**
     * Runs the crys reader until it finishes or [stop] is called; blocks, so call it on a worker
     * thread. Returns JSON: {"ok": bool, "stopped": bool, "kioku": n, "error": "..."}.
     */
    @JvmStatic
    external fun run(bridge: Bridge, optionsJson: String, existingJson: String): String

    /** Stop after the current step. Progress is saved after every kioku. */
    @JvmStatic
    external fun stop()

    @JvmStatic
    external fun setPaused(paused: Boolean)
}

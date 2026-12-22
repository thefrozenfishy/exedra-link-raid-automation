# Android app

`shells/android`: a small Kotlin app plus the same kernel as the PC exe (the bot in
`kernel/src/raid.rs`, built as `liblra_android.so` from `shells/android/rust`). Android 11 or
newer. Built by `.github/workflows/release.yml` (copied from `docs/release-workflow.yml`) together with the exe: released from `main`, a
build artifact only on `dev`.

## For users

1. Install `link_raid_automation.apk` (allow the browser to install apps when Android asks).
2. Open **TFF** (the app's name on your phone), "1. Setup": turn on its accessibility service (it takes the
   screenshots and does the taps). Greyed out ("Restricted setting")? App info → ⋮ →
   **Allow restricted settings**, then turn it on.
3. "2. Settings": the same pages as the PC app (Link raid, Who to join with the friends / hates
   lists, Teams per level, Crys farming, Other), saved as you change them. Settings the bot would
   refuse are shown in red, and Start stays off until they're fixed.
4. "3. Run" → **Start**: the app opens the game and the bot plays from whatever screen it is on
   (it waits until the game is in front). A round bubble on the left edge shows it is running
   (spinner; pause bars when paused; ✓ / ! when it stopped). Tap it for the current screen, the
   last message, **Pause / Stop** and **Open app**. Drag it anywhere: it snaps to the left or right
   edge, out of the heights the bot reads there. Drag it onto **✕** at the bottom to stop and close.
5. Gold drops, EX drops and the daily reward (when turned on) are saved in **Pictures/LinkRaid**.
6. Something wrong: **Share latest log** in the app (the last 5 runs are kept).

Not on Android: reading crys when out of QP (switch the app to the crys reader), the game window name.

The tabs along the bottom (Autoplayer, Crys Reader, Reroller) switch the app between the tools
(README); it opens in the one used last. The crys reader and the reroller share the panel over
the game (crys/CrysOverlay) and the native run (`"tool": "reroll"` in its options).

## How it works

- `ToolService` (the one accessibility service): screenshots with `takeScreenshot`, gestures with
  `dispatchGesture`, back with `GLOBAL_ACTION_BACK` (the PC version's right click). It holds one
  overlay per tool, both `ContextWrapper`s around it so their windows are accessibility overlays:
  `RaidOverlay` (the bot's bubble / panel and its worker thread, 64 MB stack for the Rust image
  work) and `crys/CrysOverlay` (the crys reader's panel). Only the current mode's overlay shows. The overlay is touch-transparent during the bot's own gestures. Screenshots include the
  bubble, so it keeps to edge heights no region reaches (`freeY`; measured with
  `cargo run -p lra-kernel --example edges` for 2340x1080, 2400x1080, 1920x1080, 2960x1440).
- `Bridge`: what the kernel calls (capture, tap, swipe, back, ML Kit OCR, cutout inset, log,
  save image, HTTP for the boss schedule and community list). Swipes are plain slow drags (the
  crys reader's `crys/CrysBridge` holds still at the end instead, which here could press Join).
- `Native`: `run` / `stop` / `setPaused`, and the settings form: `form()` (pages and fields from
  `kernel/src/form.rs`, without the PC-only ones), `iniGet` / `iniSet` / `complete` / `check` /
  `problems`, so both apps show and check exactly the same settings.
- `Store`: `link-raid-automation-settings.ini` (same format as the PC versions), friends.txt,
  hates.txt in the app's storage. `RunLog`: per-run log in `files/logs`.
- `Look`: the Exedra Toolbox look (both tools), dark or light following the phone.
- `crys/`: the crys reader's side: `CrysPage` (its page in MainActivity), `CrysOverlay`,
  `CrysBridge`, `CrysNative` (its JNI in the same `liblra_android.so`), `CrysStore` (my_crys*.json
  in `files/crys`).
- Icon: adaptive from `icon.ico` (flower on the dark background) with a monochrome layer for
  themed icons.

## Unverified on phones

See `docs/PORTING.md` ("Checking on a phone"): every screen's regions, and the swipe length per
wheel notch on the join list (`NOTCH_PX` in `shells/android/rust/src/lib.rs`, same as the PC
tool's `--notch-px`).

## Signing

Same as the crys reader: add the secrets `ANDROID_KEYSTORE_B64`, `ANDROID_KEYSTORE_PASSWORD`,
`ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD` to this repository (the crys reader's keystore can be
reused; the app id differs). Without them the APK is debug-signed: it installs, but a later build
signed differently can't be installed over it (uninstall first).

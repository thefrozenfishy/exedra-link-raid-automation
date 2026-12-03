# Android app

> From exedra-crys-reader, before it was merged into this repo (2026-12): file names here
> (`crys_reader.exe`, `kernel/`, `libcrys_android.so`, `CrysService`) are now
> `link_raid_automation.exe crys`, `crys/`, `liblra_android.so` and `crys/CrysOverlay`. See
> docs/ARCHITECTURE.md for the current layout.

`shells/android`: a small Kotlin app plus the same kernel as the PC exe (built as
`libcrys_android.so` from `shells/android/rust`). Android 11 or newer.

## For users

1. Download `crys_reader.apk` from the releases page on the phone and open it. Allow the browser
   to install apps when Android asks.
2. Open **Crys Reader** and follow "1. Setup": turn on its accessibility service (it takes the
   screenshots and does the taps). If the switch is greyed out ("Restricted setting"): App info →
   ⋮ → **Allow restricted settings**, then turn it on.
3. Pick the output (new file or continue one), optionally "Only read levels", and the speed.
4. **Open the game**, go to any kioku's Crystalis tab (filters off for all kioku, crys sorted gold
   first) and press **Start** on the small panel in the top-left corner. Pause / Stop are there too;
   progress is saved after every kioku, and a stopped run continues the same file next time.
   Start shrinks the panel to a round bubble (spinner + number of kioku read). Drag the bubble
   anywhere; it snaps to the nearest left/right edge. Tap it to open the panel again (the panel
   always opens in the top-left corner); **—** on the panel turns it back into the bubble.
   Keep the bubble at the edges: screenshots include it, and the edge strips are the parts the
   reader doesn't read. It also won't stay in front of the three equipped-crys slots (left edge)
   or the back / SET buttons (right edge): dropped there, it slides to the nearest free spot
   (`CrysService.freeY`). It never blocks the reader's taps (it's touch-transparent during them).
   The open panel can be dragged by its background as well (it stays where you put it).
   To close it, drag the bubble onto the **✕** that appears at the bottom (stops a run too);
   "Open the game" or "Show the panel" in the app brings it back.
5. When it's done: **Open app** on the panel (closes the overlay), then **Send to Toolbox** under the
   file (the Toolbox opens with the reading and shows its import dialog). **Share** / **Save to
   Downloads** still give the file itself.
6. To redo some kioku: in the app, **Remove kioku…** under the file, tick them, then Start again;
   the run continues that file and only reads the ones that are missing.

## How it works

- `CrysService` (accessibility service): screenshots with `takeScreenshot` (no screen-recording
  prompt), taps and swipes with `dispatchGesture`, and the control panel as an accessibility
  overlay (no "display over other apps" permission). The panel sits in the top-left corner, which
  the reader never reads or taps (screenshots include it).
- `Bridge`: what the kernel calls (capture, tap, swipe, ML Kit OCR with line boxes, cutout inset,
  log, save, HTTP for the name lists). `Native`: `run` / `stop` / `setPaused` into the Rust kernel.
- `MainActivity`: setup checklist, settings, open the game, result files, latest log.
- Overlay: one accessibility-overlay window holding either the panel or the bubble; `Bridge`
  sets `FLAG_NOT_TOUCHABLE` on it around each `dispatchGesture` so the gesture reaches the game.
  The bubble's side and height are remembered (`overlay` shared prefs).
- `Look`: the Exedra Toolbox look (dark gray / gold / cream, rounded) for the app and the overlay,
  dark or light following the phone (`Theme.DeviceDefault.DayNight`, so dialogs follow too).
- Icon: adaptive (`mipmap-anydpi-v26/ic_launcher.xml`) with a `<monochrome>` layer, so themed
  icons (Android 13+, Samsung's icon themes) tint it like the other apps; the PNG mipmaps are
  for older launchers.
- `RunLog`: the per-run log file. The reader runs on a thread with a 64 MB stack (Rust image
  work; Java threads default to about 1 MB) and the app asks for a large heap (full-screen
  screenshots are ~10 MB each).
- Results live in the app's storage (`files/crys/my_crys*.json`); Share uses a FileProvider,
  Save to Downloads writes to `Download/CrysReader`.

## Logs

Every run writes `files/logs/run-<date>-<time>.txt` (all levels, debug included: clicks, swipes,
settle timings, OCR/digit reads, screenshot/gesture failures, the final result; flushed per line
so it survives a crash). The last 5 are kept. In the app: **Logs → Share latest log**.
Uncaught Java/Kotlin exceptions are appended as `CRASH in thread ...` before the app dies.

A native crash (Rust abort, signal) doesn't reach that file; get it with adb (use `cmd`, not
PowerShell, so the file isn't re-encoded):

    adb logcat -c
    (reproduce the crash)
    adb logcat -d -v time > crash.txt

Lines tagged `CrysReader` are the app's; a native crash shows as `DEBUG`/`libc` lines with
`crys_android` in the backtrace.

### Known pitfalls

- **Screenshot leak (fixed 2026-11-28):** the first APK died with `OutOfMemoryError` about 18 s
  into a run (heap at 256 MB, ~25 full screenshots alive). `takeScreenshot` callbacks stay
  reachable from system_server over binder until *its* GC runs, so anything the callback holds
  (the 10 MB pixel array) leaks. `Bridge.capture` now takes the array out with `getAndSet(null)`
  and drops screenshots that arrive after their wait timed out. Don't capture big objects in
  binder callbacks.

## Building and releasing

`docs/release-workflow.yml` (copy it over `.github/workflows/release.yml`) builds the APK on every
push next to the exe: cargo-ndk builds the kernel for arm64-v8a, armeabi-v7a and x86_64, then
Gradle 8.9 / AGP 8.5 builds `crys_reader.apk`.

- Push to `main`: both go into a new release for users.
- Push to `dev`: build only. Get the exe and APK from the run's **Artifacts** on the Actions tab
  (a zip per file). Dev APKs are named `dev-<n>`; signed with the same key, they install over a
  released version and back.

### Signing key (one time)

Android only installs an update over an existing install if both are signed with the same key.
Create one key and store it in the repo's secrets (Settings → Secrets and variables → Actions):

```
keytool -genkeypair -v -keystore crys-release.jks -alias crys -keyalg RSA -keysize 2048 -validity 10000
```

(`keytool` comes with any JDK, e.g. the one Android Studio installs.) Then add these secrets:

| secret | value |
|---|---|
| `ANDROID_KEYSTORE_B64` | the file, base64: PowerShell `[Convert]::ToBase64String([IO.File]::ReadAllBytes("crys-release.jks"))` |
| `ANDROID_KEYSTORE_PASSWORD` | the keystore password you chose |
| `ANDROID_KEY_ALIAS` | `crys` |
| `ANDROID_KEY_PASSWORD` | the key password (same as the keystore password if you pressed enter) |

Keep `crys-release.jks` and the password somewhere safe and out of the repo: losing it means users
have to uninstall before they can install the next version. Without the secrets the workflow
still builds, but with a throwaway debug key (a warning shows in the run).

## Status

Written 2026-11-28 without an Android toolchain at hand: the first CI run is its first compile.
If the `apk` job fails, the exe is still released; send the job log.

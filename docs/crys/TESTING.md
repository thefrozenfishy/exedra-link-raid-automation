# Testing the Rust crys reader

`crys_reader.exe` (built from `shells/cli`) replaced the Python reader on 2026-11-28: same usage,
same output file format, plus a phone mode. PC is verified; the phone is next.

## Build

Install Rust once (https://rustup.rs, default options), then in the repo root:

```
cargo build --release -p crys-reader
```

The exe is `target\release\crys_reader.exe`. No Tesseract needed: text is read with Windows' built-in
OCR and numbers with the kernel's digit templates.

## 1. PC

Game in a 16:9 window, open any kioku on the **Crystalis** tab, crys sorted gold first, run
`crys_reader.exe` (in a folder where you want `my_crys*.json`): the overlay opens; Start there.
`crys_reader --auto [--filename x] [--skip-crys]` is the old console flow without questions.

- `--debug` opens a console beside the overlay that prints every step (click, "settled right_panel after N ms", digit scores, OCR text) and
  writes `debug/logs/`. Run the first test with it.
- First lines to check: `OCR: Windows OCR` and `Found "MadokaExedra" (WxH)`.
- Console commands (`check-phone`, `screenshot`, `--phone`, ...) print into the terminal they're
  started from (the exe has no console of its own any more; the prompt may come back before the
  output, use `start /wait crys_reader ...` in cmd to keep them in order).
- Ctrl+Shift+Q stops; progress is saved after every kioku.
- `crys_reader screenshot game.png` saves what the tool sees; `crys_reader overlay` draws the regions
  it reads on the current game screen (green = measured on PC and phone).

Compare the output with a file from the Python exe for the same kioku: they should match.

If it fails to build, send the compiler output: the Windows parts (window capture, clicks, Windows
OCR) were written without a Windows compiler.

## 2. Phone (after PC works)

Phone setup once: Settings > About phone > tap **Build number** 7 times, then Developer options >
**USB debugging**. On the PC install Android **platform-tools** (`adb devices` must list the phone)
and optionally **scrcpy** to watch.

```
crys_reader check-phone          # capture works (not black), safe area, OCR engine
crys_reader --phone --debug      # the real run, same flow as on PC
```

- First phone run (2026-11-28, SM-S942B): capture, taps, safe area (cutout 111 px, matches the
  measured 110), Windows OCR and the 5-column grid all worked. Two fixes after it: screenshots are
  fetched raw instead of as PNG (PNG encoding on the phone took ~4 s per capture), and scrolls that
  only need to reach the top/bottom of the detail panel swipe all the way (5 notches' worth of swipe
  left some names above the rows that are searched).
  Then: swipes started on the tab bar (v1's wheel point is level with the tabs) and were ignored, so
  the start-up "scroll the Crystalis tab to the top" never happened. Swipes now use `input swipe`
  (every Android version; `input motionevent` isn't everywhere), start 6% of the screen height
  below the wheel point inside the list, and end with a short tap so the list doesn't coast on.
  "Scroll to the end" is one swipe over the whole list height; the reader then checks the screen
  and only swipes again if needed (panel not readable yet / list still moving towards the top).
- The scroll between the two Stock grid pages is the one phone setting not measured yet: if the
  second page starts too high/low, adjust `--notch-px` (default 72.6). `crys_reader scroll 10` on the
  Stock screen should move the grid exactly 4 rows.
- In PowerShell, `adb exec-out screencap -p > x.png` corrupts the PNG (UTF-16 re-encoding). Use
  `crys_reader screenshot --phone x.png` or `adb shell screencap -p /sdcard/x.png` + `adb pull`.

## Waiting for the screen instead of fixed sleeps

After every click the reader watches the part of the screen that should react. It first waits for
it to start changing (animations can start late), then until three captures in a row are the same.
If nothing changes at all, the click had no visible effect and it moves on after the minimum wait.

| action | watched region | waits for a change up to | min wait | gives up after |
|---|---|---|---|---|
| click (crys, slot, tab) | right panel | 0.8 s | 0.3 s | 3 s |
| scroll | right panel / Stock grid | 0.8 s (after a fixed 0.2 s for the spring-back) | 0.3 s | 3 s |
| SET / return (screen change) | right panel | 6 s | 0.5 s | 9 s |
| cancel save | right panel | 2.5 s | 0.5 s | 5.5 s |
| next kioku | kioku name, then right panel | polled every 0.15 s | 0.3 s | 3 s |

All of these scale with `--sleep` (`--sleep 2` doubles them). The portrait and background particles
are never watched (they never stop moving).

Clicks on PC are sent exactly like pydirectinput did (absolute mouse-move input event, 0.1 s, one
down+up event, 0.1 s). A bare cursor jump (SetCursorPos) shows the click effect in game but
doesn't press buttons, because the game only updates what is under the pointer on move events.

## Troubleshooting tools

```
crys_reader check-phone                        phone connection, capture speed, safe area, OCR engine
crys_reader screenshot [--phone] [out.png]     save what the tool sees
crys_reader overlay [--phone] [out.png]        draw the regions it reads on the current screen
crys_reader overlay --image shot.png [--pc]    ... or on a saved screenshot
crys_reader scroll <notches> [region]          phone: test the swipe for N wheel notches
cargo test -p crys-kernel                      layout, digits, colours, names (PC + phone captures)
```

## Release

`.github/workflows/release.yml` builds `crys_reader.exe` on every push to `main` that touches
`kernel/`, `shells/`, `Cargo.toml` or `Cargo.lock`: runs the kernel tests, stamps the version
(`v<run number>`, continuing the Python numbering so the in-app update check keeps working),
tags `version-<n>` and publishes the release. `icon.ico` is embedded by `shells/cli/build.rs`.

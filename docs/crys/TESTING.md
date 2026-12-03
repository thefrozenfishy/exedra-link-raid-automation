# Testing the Rust crys reader

> From exedra-crys-reader, before it was merged into this repo (2026-12): file names here
> (`crys_reader.exe`, `kernel/`, `libcrys_android.so`, `CrysService`) are now
> `link_raid_automation.exe crys`, `crys/`, `liblra_android.so` and `crys/CrysOverlay`. See
> docs/ARCHITECTURE.md for the current layout.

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
  below the wheel point inside the list, and hold still at the end so the list doesn't coast on (no tap: a tap there once opened
  an EX crys popup).
  "Scroll to the end" is one swipe over the whole list height; the reader then checks the screen
  and only swipes again if needed (panel not readable yet / list still moving towards the top).
- Stock grid pages (6 notches) are measured by finding the last read row again, so the scroll
  speed doesn't need to match `--notch-px` (default 72.6) exactly; the debug log says
  `grid paged … last row found again` per page, or `estimated` when it fell back.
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
crys_reader layouts [width ...]                phone: screenshots + overlays at 16:9 .. 22:9 (see below)
cargo test -p crys-kernel                      layout, digits, colours, names (PC + phone captures)
```

## Release

`.github/workflows/release.yml` builds `crys_reader.exe` on every push to `main` that touches
`kernel/`, `shells/`, `Cargo.toml` or `Cargo.lock`: runs the kernel tests, stamps the version
(`v<run number>`, continuing the Python numbering so the in-app update check keeps working),
tags `version-<n>` and publishes the release. `icon.ico` is embedded by `shells/cli/build.rs`.

## Phone screen shapes (grid columns)

The Stock grid gets more columns on wider screens and is centred (3 on a 16:9 phone with a
camera cutout, 4 on PC, 5 on 19.5:9, 7 on 22:9). `crys::grid_columns` predicts them from the
layout; the 10 shapes measured on 2026-11-29 (1920..2640 x 1080, 111 px cutout) are pinned by
`crys_grid_columns_match_measured_phone_shapes`.

Sweep the shapes on one phone (it resizes the screen with `adb shell wm size`, the game
re-lays itself out, then the size is restored):

```
crys_reader layouts                 # 16:9, 17:9, 18:9, 18.5:9, 19:9, 19.5:9, 20:9, 20.5:9, 21:9, 22:9
crys_reader layouts 2400 2460      # or exact landscape widths
```

Open the game on the **Stock** screen (crys grid visible, nothing changed so leaving it asks
nothing) first. The game lays the grid out when the Stock screen opens, not on a resize, so after
each resize the command taps back to the kioku screen and SET again. If that misses on some
shape, `crys_reader layouts manual` waits for Enter after each resize so you can re-open the
Stock screen by hand. [MEASURED 2026-11-29] re-opening the Stock screen wasn't enough on the
test phone: the game had to be restarted for the grid to use the new size, so use `manual`. `layouts/` gets
`<W>x<H>_safe<inset>.png`, `..._overlay.png` and `summary.txt`. In each overlay the green
markers of the first grid row must sit on every crys column and nothing else. If the camera
cutout can be switched for the game (Samsung: Settings > Display > Camera cutout / Full screen
apps), sweep once with each setting: the cutout changes the safe area and with it the columns.

To pin a checked shape: copy its plain screenshot to `kernel/tests/assets/layouts/` as
`<W>x<H>_safe<inset>_cols<columns you counted>.png`; `cargo test -p crys-kernel` then checks
the rule against it (`crys_grid_columns_match_every_recorded_layout`).

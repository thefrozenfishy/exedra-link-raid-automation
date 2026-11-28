# Architecture

```
kernel/            crys-kernel: the reader (what to read, where to tap, when the screen is ready)
shells/cli/        crys_reader.exe: PC game window, or a phone over adb (--phone)
shells/android/    the Android app: Kotlin UI + accessibility service, kernel via JNI (rust/)
```

The kernel decides everything; a shell only implements `Platform` (`kernel/src/platform.rs`):
`capture`, `ocr` / `ocr_lines`, `act` (tap / scroll), `sleep`, `log`, `layout`, `http_get`.
The reading loop (`kernel/src/crys.rs`) runs on a worker thread and calls back into the shell.

| | PC (`shells/cli`) | Phone over adb (`--phone`) | Android app |
|---|---|---|---|
| capture | PrintWindow of the game window | `adb exec-out screencap` (raw) | AccessibilityService.takeScreenshot |
| tap | SendInput move + click (like pydirectinput) | `input tap` | dispatchGesture |
| scroll | mouse wheel notches | `input swipe` + stop tap | swipe gesture + stop tap |
| text OCR | Windows.Media.Ocr | Windows.Media.Ocr (on the PC) | ML Kit, bundled Latin model |

Numbers never use OCR: `kernel/src/digits.rs` matches each glyph against templates of the
game's digit font (embedded). Names are fuzzy-matched against the kioku / crys / sub-stat lists,
downloaded from exedra-dmg-calc at start with a bundled copy as fallback (`kernel/data/names.json`).

## Screen layout

Region coordinates are the v1 tool's fractions of a 16:9 client. The game places UI with Unity
anchors inside a safe area, so on wider screens (phones) elements shift by their anchor:

`x = safe_left + ax * safe_width + (x_ref - ax * 1920) * scale`, `scale = height / 1080`

`ax` is per region in `kernel/src/regions_crys.toml` (0 = left safe edge, 0.5 = centred, 1 = right).
Measured 2026-11-28 on a 2340x1080 phone (safe area 110-111 px each side = the display cutout)
against PC captures of the same kioku:

| screen | element | anchor |
|---|---|---|
| kioku (Details / Skills / Crystalis) | name, tabs, levels, ascension, SET, → arrow | right (`ax = 1`, +309 px) |
| Stock | header, equipped-slot column, crys grid | left (`ax = 0`) |
| Stock | detail panel, close X | right |
| Stock | grid width | wider screens get extra columns on the right (4 on PC, 5 on that phone), see `crys::grid_columns` |

On a 16:9 PC window the mapping is exactly v1's `client_left + f * client_width` (tested).

## Reading the Stock detail panel by position

The panel shows the selected slot's crys on top and the crys clicked in the grid below it (or
"Select a Crystalis ability." when the clicked crys is the slot's own). Each section is name,
description, "Boost Effect", then up to three sub-stat boxes 68 and 130 ref px below that label
(two columns; identical on phone and PC). The reader OCRs the panel once with line boxes, takes the
last crys name (clicked crys) or the first (slot's crys), finds its "Boost Effect" and reads the
three boxes. It scrolls only if they are below the visible area, and falls back to v1's fixed
rows if the layout isn't recognised.

## Waiting

After every action the reader watches the part of the screen that should react (never the
animated portrait) and continues once it has changed and then stopped changing; see the table in
docs/TESTING.md. Slow captures (adb) need fewer still frames.

## Phone swipes

v1's wheel point is level with the kioku screen's tab bar, where a swipe is ignored, and the
Stock screen's Save button row starts at ~0.86 h. Swipes therefore stay between 6 % of the height
below the wheel point and 0.84 h (`layout::phone_swipes`, shared by adb and the app), end with a
short tap so the list doesn't coast, and "scroll to the end" is one swipe after which the reader
checks the screen and asks again if needed.

## Status

- PC: done (2026-11-28), replaced the Python reader; released by `.github/workflows/release.yml`.
- Phone over adb: works (2026-11-28, SM-S942B).
- Android app: written, first build in CI (docs/ANDROID.md).

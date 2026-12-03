# Architecture

> From exedra-crys-reader, before it was merged into this repo (2026-12): file names here
> (`crys_reader.exe`, `kernel/`, `libcrys_android.so`, `CrysService`) are now
> `link_raid_automation.exe crys`, `crys/`, `liblra_android.so` and `crys/CrysOverlay`. See
> docs/ARCHITECTURE.md for the current layout.

```
kernel/            crys-kernel: the reader (what to read, where to tap, when the screen is ready)
shells/cli/        crys_reader.exe: the overlay (gui.rs, egui) on the PC game window; console modes
                   (--auto, --phone over adb, troubleshooting commands)
shells/android/    the Android app: Kotlin UI + accessibility service, kernel via JNI (rust/)
```

The kernel decides everything; a shell only implements `Platform` (`kernel/src/platform.rs`):
`capture`, `ocr` / `ocr_lines`, `act` (tap / scroll), `sleep`, `log`, `layout`, `http_get`.
The reading loop (`kernel/src/crys.rs`) runs on a worker thread and calls back into the shell.

## Controls (both apps)

Both shells show the same two-form overlay in the Exedra Toolbox look (dmg-calc `style.css`:
`#1f1f1f`/`rgb(28,28,28)` panels, gold `#f6d485` accent, cream `#f8eed7` text, 12-24 px radii):
a panel (settings / status / Pause, Stop) and a round bubble (spinner + kioku count).

- PC (`shells/cli/src/gui.rs`): eframe/egui, transparent undecorated always-on-top window. The exe
  is a Windows GUI program (`windows_subsystem = "windows"`); console modes attach to the parent
  terminal or open a console (`main::console`), `--debug` adds a console beside the overlay.
  It opens on the game window's top-left corner (or where it was last, if the game isn't open);
  panel and bubble can both be dragged (`ViewportCommand::StartDrag`; the panel background is a
  drag handle under its widgets). Settings live in `crys_reader_settings.json`. Links open via
  `rundll32 url.dll` (eframe is built without its link feature). The overlay is not in
  the captures (PrintWindow), it is made mouse-transparent (`ViewportCommand::MousePassthrough`)
  around every click/scroll via `Hooks::input`. After every click/scroll the pointer gets a real
  move event to a spot just outside the game (`window::park_point`), so the game stops hovering
  the clicked element; the cursor then goes back to where the user had it, unless that was on
  the game. Pause = `Shell::stopped` waits while paused.
- Android (`CrysService`, `Look`): accessibility overlay; follows the phone's dark/light mode
  (light = the same look on cream). Dragging the bubble shows a ✕ target at the bottom; dropping
  it there stops a run and removes the overlay until the app shows it again.

| | PC (`shells/cli`) | Phone over adb (`--phone`) | Android app |
|---|---|---|---|
| capture | PrintWindow of the game window | `adb exec-out screencap` (raw) | AccessibilityService.takeScreenshot |
| tap | SendInput move + click (like pydirectinput) | `input tap` | dispatchGesture |
| scroll | mouse wheel notches | `input swipe` + stop tap | swipe gesture + stop tap |
| text OCR | Windows.Media.Ocr | Windows.Media.Ocr (on the PC) | ML Kit, bundled Latin model |

Numbers never use OCR: `kernel/src/digits.rs` matches each glyph against templates of the
game's digit font (embedded). Names are fuzzy-matched against the kioku / crys / sub-stat lists,
downloaded from exedra-dmg-calc at start with a bundled copy as fallback (`kernel/data/names.json`).

## Send to Toolbox

The reading goes to the Exedra Toolbox inside the link: `#/character-crys?crys=` +
base64url(raw deflate(json)) (`crys::toolbox_link`; Android `Store.toolboxLink`, same format).
The part after `#` stays in the browser. A big account (130 kioku x 20 crys) is ~350 KB of JSON,
~46 KB of link. The Toolbox's `CrysDataImport.vue` unpacks it on load (`utils/crysLink.ts`,
`DecompressionStream('deflate-raw')`), removes it from the address bar and shows the same import
dialog as a file. On Windows the link is too long for a command line, so the exe opens a small
local page (`%TEMP%\crys_reader_send_to_toolbox.html`) that forwards to it.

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
| Stock | crys grid | centred in its area (middle 375 ref px left of the safe-area centre), columns 180 ref px apart, one more per 180 ref px of safe width: 3 on a 16:9 phone with a cutout, 4 on PC, 5 on 19.5:9, 7 on 22:9 (`crys::grid_columns`, measured with `crys_reader layouts`) |

On a 16:9 PC window the mapping is exactly v1's `client_left + f * client_width` (tested).

## Reading the Stock detail panel by position

The panel shows the selected slot's crys on top and the crys clicked in the grid below it (or
"Select a Crystalis ability." when the clicked crys is the slot's own). Each section is name,
description, "Boost Effect", then up to three sub-stat boxes 68 and 130 ref px below that label
(two columns; identical on phone and PC). The reader OCRs the panel once with line boxes, takes the
last crys name (clicked crys) or the first (slot's crys), finds its "Boost Effect" and reads the
three boxes. It scrolls only if they are below the visible area, and falls back to v1's fixed
rows if the layout isn't recognised.

### Short sub-stat lines

Windows OCR misreads short lines like "ATK +10" ("ATK +1O", "+ ATK + IO"), and a wrong digit
used to tie with the other "ATK +N" names. `crys::clean_stat_text` drops the leading bullet and
fixes look-alike characters in the number after a "+" before matching; an exact name match wins
outright. Each sub-stat box is read twice (bw and gray variants) and the read with the most
matched characters wins (`crys::best_match`; first-match let a garbled "Increases by 2-" win
as "SPD by 2"). With `--debug` the raw texts are logged (`panel sub k: ocr [...] -> ...`).

Long sub-stats are cut off by the game ("…amount by 3. …", "…amount by 2…"): it keeps as many
characters as fit, then "…". A visible "." after the number means a decimal follows (3.5%); no
"." means the next character was the wider "%" (2%), because a "." would have fit
(`crys::match_truncated`). When that still leaves several values (HP recovery 1.2% / 1.5% if the game cuts after "1."),
the highest is taken, so the result is consistent.
Empty sub-stat boxes (only the ✦ bullet) are crys with nothing rolled: `[]` is correct.

Guesses are recorded: every kioku's `meta.guessed` maps crys -> sub-stat slots whose text was cut
off and no read showed it whole (`crys::looks_cut_off`), `{}` when there were none (always
written, so the Toolbox can tell new files from old ones). The Toolbox's import
(`exedra-dmg-calc/src/utils/crysImport.ts`, `keepOverGuess`) keeps the value it already has when
the import guessed *the same stat* (HP recovery 2% stays, a guessed 8% is ignored); a guess still
fills an empty slot or replaces a different stat. For files without `guessed` it treats changes
within "Increases HP recovery amount by …" (the only text long enough to be cut off) as guesses.

## Paging the Stock grid

v1 read 4 rows, paged with 10 wheel notches (= exactly 4 rows on PC) and assumed the grid moved
4 rows. A phone swipe of the same length falls short (~3.7 rows: touch slop + springs), so every
row after the first page sat a third of a row low: the "In Use" check looked at the wrong spot,
an In-Use crys got tapped ("Currently set to another slot." swallows the next tap) and crys were
skipped. Now (`scan_all_unequipped_crys`):

- list row j is at `row0 + j*step - scrolled`; when the next row is below the 4th row's spot the
  grid is paged and `scrolled` grows by what it really moved (`page_grid` / `grid_shift`);
- a page is 4 notches (~1.6 rows on PC, ~1.4 as a phone swipe, ~2.1 on a PC that scrolls fast),
  so the row just read stays in view; it is found again by its icons (`find_row`: high-passed
  rows, as plain grey rows of gold crys correlate ~0.86 with each other), which gives the real
  distance whatever the scroll speed. A clear find sets the distance expected for the next page.
  Close calls between rows go to the one nearest the expected distance, leaning long, and so
  does the fallback (`grid_shift`: the shift within a row from before/after images, whole rows
  from the expected distance): taking the grid to have moved further makes the next clicks land
  a row higher, so a row is read twice (harmless: first sighting wins) rather than skipped.
  No movement = end of list. [MEASURED 2026-12-03] one PC moved 4.5 rows for v1's 10 notches
  and 3.1 for 6; leaning short there skipped a row;
- the swipe (and its stop tap) runs through the gap between the first two columns, so the tap
  never lands on a crys;
- In-Use cells are skipped before the v1 "dimmed crys: select another slot" step, so they no
  longer make it cycle through the slots.

## Ascension

Lit ascension icons are bright gold (mean v 0.96), unlit ones dark gray (v 0.20, saturation ~0,
so their hue is noise). v1 counted every icon that wasn't "purple", which read A0 as A5 when the
blurred art behind the panel was light; `crys::ascension_lit` uses brightness (v > 0.5).

## "In Use" crys in the grid

Crys equipped on the current kioku carry an "In Use" badge on the top-left of their grid cell:
red = the selected slot's own crys, blue = one in another slot. Clicking a blue one only pops up
"Currently set to another slot." and the game ignores taps until it fades, so the next cell got
skipped. The scan skips every badged cell (`crys::in_use_badge`); those crys are read from the
equipped slots afterwards anyway. Only the badge's lower half is sampled (after a page the top
row's badge can be half under the grid's top edge) and it must be blue or red: the gold ring of
the selected crys reaches the same spot with similar saturation. A badge that is still missed
is harmless on its own: those crys are dimmed, so the v1 slot switch selects their slot and the
click reads as the slot's own crys.

## Waiting

After every action the reader watches the part of the screen that should react (never the
animated portrait) and continues once it has changed and then stopped changing; see the table in
docs/TESTING.md. Slow captures (adb) need fewer still frames.

## Phone swipes

v1's wheel point is level with the kioku screen's tab bar, where a swipe is ignored, and the
Stock screen's Save button row starts at ~0.86 h. Swipes therefore stay between 6 % of the height
below the wheel point and 0.84 h (`layout::phone_swipes`, shared by adb and the app), end with a
short hold (the finger stays still 250 ms before lifting) so the list doesn't coast; it used to be a
tap, which on Bebe-O'-Lantern opened her EX crys popup and ended the run, and "scroll to the end" is one swipe after which the reader
checks the screen and asks again if needed.

## Status

- PC: done (2026-11-28), replaced the Python reader; released by `.github/workflows/release.yml`.
- Phone over adb: works (2026-11-28, SM-S942B).
- Android app: written, first build in CI (docs/ANDROID.md).

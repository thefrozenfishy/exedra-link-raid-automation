# Link raid automation: architecture

One repo, one exe and one APK for two tools: the link raid bot and the crys reader (which used to
be exedra-crys-reader; its history was merged in).

```
core/            exedra-core: what both tools share. Screen layout (Unity safe-area anchors),
                 named regions, frames and colours, image ops, digit templates, the Platform
                 interface a shell implements, phone swipes (list_swipes, phone_swipes).
kernel/          lra-kernel: the link raid bot (raid.rs), its regions.toml, settings, form,
                 colour rules and name matching. Re-exports core under its old paths.
crys/            crys-kernel: the crys reader (crys.rs), regions_crys.toml, crys names.
shells/cli/      link_raid_automation.exe: app.rs opens the bot's settings app (gui.rs) or the
                 crys reader's overlay (crys_reader/gui.rs) in one window, whichever was used last;
                 `link_raid_automation crys ...` is the crys reader's command line. window.rs,
                 winocr.rs and adb.rs serve both.
shells/android/  one app: MainActivity draws the chosen tool's page (bottom tabs: link raid, crys reader, reroller), one accessibility
                 service (ToolService) with an overlay per tool (RaidOverlay, crys/CrysOverlay),
                 and liblra_android.so (rust/: the bot's JNI in lib.rs, the reader's in crys.rs).
```

Each tool keeps its own settings: `link-raid-automation-settings.ini` (+ friends.txt, hates.txt)
and `crys_reader_settings.json`. The crys reader's own docs from before the merge are in
`docs/crys/` (TESTING.md, ARCHITECTURE.md, ANDROID.md).

## The link raid kernel

What's here so far (`cargo test` green):

- `layout.rs`: maps v1's 16:9 coordinates onto any screen with Unity safe-area anchors.
- `regions.toml`: the 84 v1 regions still in use (crisis ones removed) with their anchor, measured on a 2340x1080 phone against
  the PC Backup Requests screen:

  | shift on that phone | anchor `ax` | elements |
  |---|---|---|
  | +110 | 0 (left) | header, Refresh, Joined Battles counter, sidebar tabs, raid list |
  | +210 | 0.5 (centre) | search box, main Link Raid screen, team dialog |
  | +250 | 0.7 | right info panel (Lvl, Round, Players, player rows) |
  | +279, +29 down | 0.845 | Join button (sits above the PC-only key-hint bar) |
  | +309 | 1 (right) | LP counter, menu grid |

  `verified = true` marks the ones checked on the phone; the rest default to centred.
- `settings.rs`: the settings schema both shells will share, with import of the v1 `.ini`.
- `vision.rs`: v1's colour rules (difficulty badge, boss dead, gold crys).
- `names.rs`: friend/community name normalisation and v1's fuzzy matching (difflib ported exactly).
- `digits.rs`: digit-template reading (the templates from `digit_templates/`, embedded).
- `platform.rs`: what a shell must provide (capture, OCR, tap/scroll, sleep, log, layout).

- `raid.rs`: the bot. `current_state()` and `handle()` are v1 `current_state()` and the `main()`
  match, same checks in the same order, same clicks and waits; `run()` is the v1 loop (1 s tick,
  screen size re-read every 10 ticks, a boss change stops the bot). Also the boss schedule,
  the v1 helpers (joins, claims, hosting, EX, team select, crys farming swap, gold drops). Crisis
  (its screens, spam mode, cycle stats and settings) is left out: the game removed it. Map: `docs/PORTING.md`.

`shells/cli` (`link_raid_automation.exe`): the Windows exe, built from the crys reader's PC shell.
It opens an app (`gui.rs`, crys reader styling) with every setting on five pages, drawn from
`kernel/src/form.rs` (labels, help, input kinds; the Android app will use the same list) and saved
straight into the ini, plus the friends/hates lists. Start shrinks it to a bubble on top of the
game (spinner while running, pause bars when paused); click it for the current screen, the log,
Pause / Stop. `--console` runs without the app. Under the hood: PrintWindow capture, SendInput clicks/wheel/right click with the pointer parked off the
game after each click and before each capture (v1 `move_cursor_off_game`), Windows OCR, the same
`link-raid-automation-settings.ini` (completed with defaults and written back, like v1),
`friends.txt` / `hates.txt`, the online community list and boss schedule, hotkeys
Ctrl+Shift+Q / E / P, and the crys reader started as before (`crys_reader.exe --auto --filename`).
`--phone` drives a phone over adb instead (for testing the phone layout before the Android app).

Test commands that never click: `state [--loop]` prints the screen the bot thinks it is on,
`overlay` draws every region on a screenshot, `screenshot`, `check-phone`.

What changed on purpose from v1: text is read with Windows OCR (ML Kit on Android) instead of
Tesseract; crops are made grayscale and twice the size first, and v1's whitelists filter the result.
One capture per screen check instead of one per region. Positions come from `regions.toml` (safe-area
anchors), so the same code fits phones.

`shells/android`: the Android app (settings from the same form, the bot via JNI, a bubble over
the game). See `docs/ANDROID.md`.

Status: the Rust version replaced the Python one (v1, removed; see `docs/PORTING.md`) after
working on PC. Next: the phone screens in `docs/PORTING.md`, checked with the Android app.
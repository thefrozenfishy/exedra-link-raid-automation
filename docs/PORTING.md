# v1 (link_raid_automation.py) to Rust

The Python version was removed once the Rust one worked on PC (it is in the git history, last
released as version-<N> before the switch). This map is kept for tracing where its logic went.

Every v1 function and where it went. "Same" means the same checks, order, clicks and waits.

| v1 | Rust | notes |
|---|---|---|
| `CurrentState` | `raid::State` | names kept for logs (`state_name`, incl. `CRIRIS_SCORE_SCREEN`) |
| `current_state()` | `RaidBot::current_state` | same order, minus the crisis checks (crisis was removed from the game) |
| `main()` loop | `RaidBot::run` | 1 s tick, `setup` every 10 ticks, errors logged and the loop goes on |
| `main()` match | `RaidBot::handle` (+ `refill_qp`) | same |
| `setup_text_locations` | `RaidBot::setup` + `Platform::layout` | boss change: stops with the same message (v1 waited for Enter) |
| `text_locations` | `regions.toml` + `Regions` | fractions of 1920x1080 with anchors |
| `get_text_in_img` | `text_ex` / `text` / `text_bw` / `text01` | platform OCR, lowercase alnum, whitelist as filter |
| `get_play_mode_text` | `play_mode_text` | blur, >180 -> 235, 2x |
| `get_nrs_in_img` (+ `bright_range`) | `nrs` / `nrs_rect` / `nrs_bright` | kernel digit templates (same ones) |
| `get_color_diff_range` | `colour` | `vision::difficulty_sample_rect` |
| `translate_hsv_to_difficulty_range` | `diff_range` | `vision::difficulty_band` |
| `find_coords_for_eligable_difficulty` | `eligible_join` | union / friends / community / hates rows |
| `is_close_name`, `normalize_*` | `names.rs` | difflib ported exactly |
| `start_join`, `refresh_join`, `claim_battles`, `is_scroll_at_bottom` | same names | |
| `start_play`, `current_difficulty(_single_digit)` | `start_play`, `current_difficulty_rects` | boss offset from the schedule |
| `select_correct_team` | `select_team` | 30 tries, then an error |
| `set_correct_host_difficulty`, `is/enter_host_ex_mode` | `set_host_difficulty`, `is_host_ex_mode`, `enter_host_ex_mode` | |
| `has_gold_crys_drop` | same | `vision::is_gold_crys` |
| `swap_to_crys_farming` | same | |
| `CrisisCycleStats`, crisis states, `[crisis]` settings | removed | the game removed crisis; an old `[crisis]` ini section is dropped |
| `fetch_boss_schedule`, `get_current_boss_offset` | shell `load_schedule`, `raid::current_boss` | |
| `check_git_version_match` | shell `check_version` | |
| `click`, `click_name`, `click_name_box`, `scroll` | `click_name`, `click_box`, `click_corner`, `scroll` -> `Platform::act` | PC: `window.rs` (pydirectinput-style input) |
| right click | `Action::Back { x, y }` | was only used by crisis spam mode; kept in the platform for later |
| `move_cursor_off_game` | `GameWindow::park_if_over` | before every PC capture |
| `toggle_running`, `quit_program`, `take_debug_screencap` | shell hotkeys | P saves `debug/screencap_*.png` with the regions drawn |
| ini read + write back | `settings::complete_legacy_ini` + `Settings::from_legacy_ini` | extra keys and sections kept |
| crys reader subprocess | `Platform::run_crys_reader` | PC only |

## Checking on a phone

Positions marked `verified = true` in `regions.toml` were measured on a 2340x1080 phone against the
Backup Requests screen. Everything else is placed by its anchor and needs a look. Easiest: run
`link_raid_automation state --phone --loop` (prints the detected screen once a second, never clicks)
while going through the screens by hand, or `overlay --phone` on each screen and check the boxes
sit on the text. A screen recording of one full cycle at a couple of aspect ratios (e.g. 20:9 and
16:9 via `adb shell wm size`) covers the same ground.

Easiest comparison: turn on debug mode and do a run on PC and one on the phone. Both save one
screenshot per screen and resolution, `debug/steps/<w>x<h>/<STATE>.png` (phone:
Pictures/LinkRaid/debug/steps), the first time a run sees that screen, replacing the last run's;
`NO_ACTION.png` is the latest screen it got stuck on (3 unrecognised ticks in a row). Put the PC and phone resolution folders side by side.

Other screen shapes: set one (`adb shell wm size 1080x2400`, then restart the game, which only
lays itself out again on a fresh start), run `link_raid_automation recon --phone` and go through
the screens by hand. It never clicks; each new screen that has stopped moving is read and saved
once to `recon/<w>x<h>/`: `<STATE>.png` for recognised screens, `unknown_<n>.png` for each
different unrecognised one, `manual_<n>.png` on Ctrl+Shift+P, each with a `.log` of every OCR read.
`adb shell wm size reset` afterwards. The second pass labels them against the native
`debug/steps/` screenshots and makes them test fixtures, so a region change is checked at every
resolution at once.

The screen test: `link_raid_automation check-screens recon --phone --safe 110` reads every
screenshot in the folders (and sub-folders) and fails on any that doesn't read as the screen it is:
the file name (`HOST_SCREEN.png`, `HOST_SCREEN__2.png`) or a `labels.txt` line `<file> <STATE>` in
its folder for the `unknown_`/`manual_` ones. Run it after every region change. On Linux the same
check runs with `state_image` (Tesseract).

What the 20:9 / 22:9 recon (2026-12-02) showed: the host screen's right panel is anchored at 3/4
of the width, not the middle (round_box and the other host-screen regions: `ax = 0.75`, with a
`mobile_dx` that keeps their 2340x1080 position); the hub was never recognised on phones (v1 read
"Quests" in crys_retry_box, which now sits on the result panel), so `home_quests_box` reads the
hub's "Party Quests" labels as the last check; a full lobby needs a confident "10" (flower art and
battle screens read as 1 / 0 at ~0.55). Still open: PLAY_HOST_SCREEN's Skip at 22:9 (needs a
2340x1080 PLAY_HOST_SCREEN shot to compare).

Without a phone at hand: `link_raid_automation state --phone --image shot.png --debug` runs the
screen check on a saved screenshot (from `link_raid_automation screenshot --phone`) with Windows OCR
and prints every read. On Linux, where there is no Windows OCR,
`cargo run -p lra-kernel --example state_image -- shot.png --phone` does the same with Tesseract
standing in (a dev helper only; the apps don't use Tesseract). `--example rect -- 2340 1080 0
<region>...` prints where regions land.

Screens to check (state, the regions it reads or clicks):

- Home: `HOME_SCREEN_CAN_HOST` / `CANNOT_HOST` / `WAITING...`: can_host_box, ongoing_hosts_box, in_progress_box, battles_ended/joined, host_screen_button, join_screen_button
- Host screen: round_box, host_button_colour, host_difficulty (+ increment/decrement), host_ex_label/enter/exit, games_until_daily_bonus, host_button, hosting_back_button
- Join list: join_button_box, join_lvl, union/player rows, current_player_count, joined_battles, scroll_location, scroll_bar, refresh_button, join_battles_tab / joined_battles_tab (only this one is measured)
- Joined list: join_button ("end"), scroll to bottom
- Team select (party): party_box, skip_box, skip_box2, team_name, next_team, play_button, host_battle_button, current_difficulty (boss offset)
- Battle: upper_current_play_mode, current_play_mode
- Results / continue / daily bonus: crys_result_box2 (fixed: the whole "Result" title, right-anchored; read the same on PC and phone instead of PC's Next key hint), crys_retry_box (fixed: right-anchored, mobile_dy 29), result_box, next_box, join_back_box, tap_to_continue, reward_orb_box, daily_bonus_box, daily_reward_pic_box
- Popups: battle_already_ended (+ ok), no_join_available, follow_box, retreat_box, party_suggest_box
- Refills: daily_bonus_box, lp/qp_refills_remaining, host_back_box
- Crys farming: crys_quest_team_select, crys_diff, crys_crystalis_title + crys_kioku_tab (Upgrade Quests; mobile_dy 24, "Kioku" alone was sometimes read as "Koku"), crys_*_button, crys_team_name, crys_next_team, crys_result_box(2), crys_retry_box, crys_obtain_box rows, crys_ex_continue_box, crys_multi_ticket_confirm
- Menu path: menu_button, quests_button, raid_button, upgrade_button

Phone-only unknown: the swipe length per wheel notch on the join list (`--notch-px`, default 60
ref px, `layout::list_swipes`).

## Rule: one way of reading per screen

PC and phone read every screen the same way (same regions, same text). Keyboard hints like
"Next" / "Skip" / "Close" in the bottom-right corner (`next_box`) only exist on PC; a screen that
can only be told apart by them needs a cue both have (a title, "Tap to continue", ...), used on
both, rather than a phone-only check.

//! The bot (`raid.rs`) against a scripted platform: OCR answers come from a queue in the order
//! v1 reads the regions, so these pin down the check order of `current_state` and the actions
//! of `handle`.

use lra_kernel::layout::{Layout, Platform as Os};
use lra_kernel::platform::{Action, LogLevel, OcrRequest, PResult, Platform};
use lra_kernel::raid::{current_boss, parse_boss_schedule, parse_iso_ms, stamp, Lists, RaidBot, State};
use lra_kernel::settings::Settings;
use lra_kernel::vision::Frame;
use std::collections::VecDeque;

struct Mock {
    layout: Layout,
    ocr: VecDeque<String>,
    acts: Vec<Action>,
    slept: u64,
    shots: Vec<String>,
    /// size of the last OCR image, to tell the bot's margin retry (+48 px) from a new read
    last_ocr: (u32, u32),
    captures: u32,
    stop_after: Option<u32>,
    now: i64,
    logs: Vec<String>,
    /// a real screenshot to capture instead of a black frame
    shot: Option<Frame>,
}

impl Mock {
    fn new(answers: &[&str]) -> Self {
        Mock {
            layout: Layout::new(1024, 576, Os::Pc),
            ocr: answers.iter().map(|s| s.to_string()).collect(),
            acts: vec![],
            slept: 0,
            shots: vec![],
            last_ocr: (0, 0),
            captures: 0,
            stop_after: None,
            now: 1_764_000_000_000,
            logs: vec![],
            shot: None,
        }
    }
}

impl Platform for Mock {
    fn capture(&mut self) -> PResult<Frame> {
        self.captures += 1;
        if self.stop_after.is_some_and(|n| self.captures > n) {
            return Err(lra_kernel::platform::PlatformError::Stopped);
        }
        if let Some(f) = &self.shot {
            return Ok(f.clone());
        }
        Ok(Frame::new(self.layout.width, self.layout.height, vec![0; (self.layout.width * self.layout.height * 4) as usize]))
    }
    fn ocr(&mut self, img: &Frame, _req: &OcrRequest) -> PResult<String> {
        // the bot retries an empty read with a 24 px margin: same answer (empty), nothing consumed
        let retry = (img.width, img.height) == (self.last_ocr.0 + 48, self.last_ocr.1 + 48);
        self.last_ocr = (img.width, img.height);
        if retry {
            return Ok(String::new());
        }
        Ok(self.ocr.pop_front().unwrap_or_default())
    }
    fn act(&mut self, a: Action) -> PResult<()> {
        self.acts.push(a);
        Ok(())
    }
    fn sleep(&mut self, ms: u64) -> PResult<()> {
        self.slept += ms;
        self.now += ms as i64;
        Ok(())
    }
    fn now_ms(&self) -> i64 {
        self.now
    }
    fn log(&mut self, _l: LogLevel, m: &str) {
        self.logs.push(m.to_string());
    }
    fn save_screenshot(&mut self, f: &Frame, t: &str) -> PResult<()> {
        assert_eq!((f.width, f.height), (1024, 576), "a full screenshot");
        self.shots.push(t.to_string());
        Ok(())
    }
    fn layout(&mut self) -> PResult<Layout> {
        Ok(self.layout)
    }
    fn http_get(&mut self, _u: &str) -> Option<String> {
        None
    }
}

fn settings() -> Settings {
    Settings::from_legacy_ini(include_str!("assets/settings_example.ini")).unwrap()
}

fn state_for(answers: &[&str]) -> State {
    let mut m = Mock::new(answers);
    let mut bot = RaidBot::new(&mut m, lra_kernel::regions::builtin(), settings(), Lists::default(), vec![], "test").unwrap();
    bot.current_state().unwrap()
}

#[test]
fn state_order_follows_v1() {
    // reads: follow_box, party_box, skip_box, ...
    assert_eq!(state_for(&["Follow"]), State::FollowScreen);
    assert_eq!(state_for(&["", "Party", "SKIP"]), State::PlayHostScreen);
    assert_eq!(state_for(&["", "Party", "", "Skip"]), State::PlayHostScreen);
    assert_eq!(state_for(&["", "Party", "", ""]), State::PlayJoinScreen);
    assert_eq!(state_for(&["", "", "Lv.1"]), State::ResultsScreen);
    assert_eq!(state_for(&["", "", "", "Back"]), State::JoinBackScreen);
    assert_eq!(state_for(&["", "", "", "Next"]), State::MultiBackScreen);
    // crys_retry_box "Retry" -> "et"
    assert_eq!(state_for(&["", "", "", "", "Retry"]), State::CrysRetryScreen);
    // crys_result_box, crys_result_box2, battle_already_ended, join_button_box
    assert_eq!(state_for(&["", "", "", "", "", "", "", "", "Join"]), State::JoinScreen);
    assert_eq!(state_for(&["", "", "", "", "", "", "", "The battle has ended"]), State::BattleAlreadyEnded);
    assert_eq!(state_for(&["", "", "", "", "", "", "", "Returning to Title screen."]), State::ReturningToTitle);
    assert_eq!(state_for(&["", "", "", "", "", "", "", "The battle in progress ended. The valid battle time expired."]), State::BattleTimeExpired);
    assert_eq!(state_for(&["", "", "", "", "", "", "", "Begin download?"]), State::AssetDownload);
    assert_eq!(state_for(&["", "", "", "", "", "", "", "equests or join other bi\noceed to play this battl"]), State::SeasonEnding);
    assert_eq!(state_for(&["", "", "", "", "", "", "", "", "Retreat"]), State::JoinedBattlesScreen);
    assert_eq!(state_for(&["", "", "", "", "", "", "", "", "Retry"]), State::SaRetry);
    // nothing anywhere: down to the play mode checks
    assert_eq!(state_for(&[]), State::NoAction);
}

#[test]
fn handle_results_clicks_both_corners() {
    let mut s = settings();
    s.crystalis.document_gold_drops = false;
    let mut m = Mock::new(&[]);
    {
        let mut bot = RaidBot::new(&mut m, lra_kernel::regions::builtin(), s, Lists::default(), vec![], "test").unwrap();
        bot.handle(State::ResultsScreen).unwrap();
    }
    assert_eq!(m.acts.len(), 2);
    let (Action::Tap { x: x1, y: y1 }, Action::Tap { x: x0, y: y0 }) = (&m.acts[0], &m.acts[1]) else { panic!() };
    assert!(x1 > x0 && y1 > y0, "bottom-right first, then top-left");
}

#[test]
fn no_action_waits_5s_times_multiplier() {
    let mut s = settings();
    s.general.sleep_multiplier = 2.0;
    let mut m = Mock::new(&[]);
    {
        let mut bot = RaidBot::new(&mut m, lra_kernel::regions::builtin(), s, Lists::default(), vec![], "test").unwrap();
        bot.handle(State::NoAction).unwrap();
    }
    assert_eq!(m.slept, 10_000);
}

#[test]
fn iso_times_and_stamps() {
    assert_eq!(parse_iso_ms("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(parse_iso_ms("1970-01-01T09:00:00+09:00"), Some(0));
    assert_eq!(parse_iso_ms("2026-11-29T12:00:00+00:00"), Some(1_795_953_600_000));
    assert_eq!(stamp(1_795_953_600_000), "2026-11-29T12-00-00");
    assert_eq!(stamp(parse_iso_ms("2024-02-29T23:59:59Z").unwrap()), "2024-02-29T23-59-59");
}

#[test]
fn boss_schedule_picks_last_started() {
    let s = parse_boss_schedule(
        r#"[{"boss":"ai","offset":0.5,"start":"2026-11-01T12:00:00+09:00"},
            {"boss":"walpurgis","offset":0.7,"start":"2026-11-15T12:00:00+09:00"}]"#,
    );
    assert_eq!(s.len(), 2);
    let mid = parse_iso_ms("2026-11-10T00:00:00Z").unwrap();
    assert_eq!(current_boss(&s, mid).unwrap().boss, "ai");
    let late = parse_iso_ms("2026-11-20T00:00:00Z").unwrap();
    assert_eq!(current_boss(&s, late).unwrap().boss, "walpurgis");
    assert!(current_boss(&s, 0).is_none());
}

#[test]
fn list_swipes_stay_on_screen() {
    use lra_kernel::layout::list_swipes;
    let l = Layout::new(2340, 1080, Os::Mobile).with_safe_area(110.0, 110.0);
    let y = 0.75 * 1080.0;
    for (n, to_end) in [(3, false), (-3, false), (60, true), (-60, true), (40, false)] {
        let s = list_swipes(&l, 1500.0, y, n, to_end, 60.0);
        assert!(!s.is_empty());
        for sw in &s {
            assert!(sw.y0.min(sw.y1) >= 0.18 * 1080.0 - 0.1 && sw.y0.max(sw.y1) <= 0.92 * 1080.0 + 0.1, "{sw:?}");
            assert_eq!(sw.y0 > sw.y1, n > 0, "wheel down = finger up");
        }
    }
    let d: f32 = list_swipes(&l, 1500.0, y, 3, false, 60.0).iter().map(|s| (s.y0 - s.y1).abs()).sum();
    assert!((d - 180.0).abs() < 1.0, "{d}");
}

#[test]
fn ini_is_completed_like_v1() {
    use lra_kernel::settings::complete_legacy_ini;
    // a fresh file is every default
    let fresh = complete_legacy_ini("");
    assert!(fresh.starts_with("[general]\ndefault_team = LR Auto\njoin_diff = 4-8\n"));
    assert!(fresh.contains("[team_overrides]\n1 = \n"));
    assert!(!fresh.contains("[crisis]"));
    // crisis was removed from the game: an old [crisis] section is dropped
    assert!(!complete_legacy_ini(include_str!("assets/settings_example.ini")).contains("[crisis]"));
    Settings::from_legacy_ini(&fresh).unwrap().resolve().unwrap();
    // an existing one keeps its values, extra keys and the [tff] section
    let src = include_str!("assets/settings_example.ini");
    let done = complete_legacy_ini(src);
    assert_eq!(Settings::from_legacy_ini(&done).unwrap(), Settings::from_legacy_ini(src).unwrap());
    assert!(done.contains("love_everyone = true"));
    assert!(done.contains("[tff]\nhalt = false\n"));
    assert_eq!(complete_legacy_ini(&done), done, "stable");
}

#[test]
fn form_covers_every_setting_and_edits_the_ini() {
    use lra_kernel::form::{check, ini_get, ini_set, team_fields, Kind, FIELDS};
    use lra_kernel::settings::complete_legacy_ini;
    let src = include_str!("assets/settings_example.ini");
    // every key v1 writes is on the form (or is a team override)
    let full = complete_legacy_ini("");
    let mut sec = String::new();
    for l in full.lines() {
        if l.starts_with('[') {
            sec = l.trim_matches(['[', ']']).to_string();
        } else if let Some((k, _)) = l.split_once('=') {
            let k = k.trim();
            // crys_reader_exe_name: still read from old ini files, but the crys reader is built in now
            let on_form = FIELDS.iter().any(|f| f.section == sec && f.key == k)
                || (sec == "team_overrides" && team_fields().iter().any(|(t, _)| *t == k))
                || k == "crys_reader_exe_name";
            assert!(on_form, "[{sec}] {k} missing from the form");
        }
    }
    // the defaults all pass their own checks
    for f in FIELDS {
        assert!(check(f.kind, &ini_get("", f.section, f.key)).is_ok(), "{} default", f.key);
    }
    assert_eq!(ini_get(src, "crystalis", "team"), "FOREST");
    let changed = ini_set(src, "crystalis", "team", "Big Team");
    assert_eq!(ini_get(&changed, "crystalis", "team"), "Big Team");
    assert_eq!(ini_get(&changed, "general", "default_team"), "LR");
    assert!(changed.contains("[tff]") && changed.contains("love_everyone = true"));
    let t = ini_set(src, "team_overrides", "ex", "EX Team");
    assert_eq!(Settings::from_legacy_ini(&t).unwrap().team_overrides.get("ex").map(String::as_str), Some("EX Team"));
    assert!(check(Kind::DiffList, "4,8-12,ex").is_ok());
    assert!(check(Kind::DiffList, "4-x").is_err());
    assert!(check(Kind::Diff, "21").is_err());
    assert!(check(Kind::Choice(lra_kernel::form::ELEMENTS), "Forest").is_ok());
}

/// A busy screen once gave the digit reader overlapping blobs, the glyph box came out reversed and
/// the release build asked for ~370 GB, closing the app. Noise and off-screen rects must just read.
#[test]
fn digit_reader_survives_noise_and_odd_rects() {
    use image::{Rgb, RgbImage};
    use lra_kernel::layout::PxRect;
    let mut seed = 7u64;
    for _ in 0..200 {
        let (w, h) = (1 + (seed % 50) as u32, 1 + (seed % 30) as u32);
        let mut img = RgbImage::new(w, h);
        for p in img.pixels_mut() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let v = if seed % 2 == 0 { 0 } else { 255 };
            *p = Rgb([v, v, v]);
        }
        let _ = lra_kernel::digits::read_digits(&img);
    }
    let frame = Frame::new(1024, 576, vec![90; 1024 * 576 * 4]);
    let l = Layout::new(1024, 576, Os::Pc);
    for r in [
        PxRect { x0: 1424.0, y0: 985.0, x1: 785.0, y1: 591.0 },
        PxRect { x0: -50.0, y0: -50.0, x1: -10.0, y1: -10.0 },
        PxRect { x0: 1000.0, y0: 500.0, x1: 1100.0, y1: 700.0 },
    ] {
        let c = lra_kernel::imgops::crop_v1(&frame, &l, r);
        let _ = lra_kernel::digits::read_digits(&c);
    }
}


/// Debug mode saves each screen once per run, as one file per screen and resolution.
#[test]
fn debug_mode_saves_a_screenshot_per_step() {
    let mut s = settings();
    s.general.debug_mode = true;
    let mut m = Mock::new(&[]); // nothing readable: NO_ACTION every tick
    m.stop_after = Some(12);
    {
        let mut bot = RaidBot::new(&mut m, lra_kernel::regions::builtin(), s, Lists::default(), vec![], "test").unwrap();
        assert!(bot.run().is_err());
    }
    // one file per screen and resolution, however many ticks it stays there (NO_ACTION: once it
    // has been stuck for STUCK_TICKS ticks)
    assert_eq!(m.shots, vec!["debug/steps/1024x576/NO_ACTION.png".to_string()]);
    let mut off = settings();
    off.general.debug_mode = false;
    let mut m = Mock::new(&[]);
    m.stop_after = Some(12);
    {
        let mut bot = RaidBot::new(&mut m, lra_kernel::regions::builtin(), off, Lists::default(), vec![], "test").unwrap();
        let _ = bot.run();
    }
    assert!(m.shots.is_empty(), "only in debug mode");
}

/// Windows OCR read the home screen's "Playable 0/6" as "Plavable 0/6" on a phone.
#[test]
fn home_screen_survives_playable_misread() {
    // follow, party, result, join_back, crys_retry, crys_result, crys_result2, battle_already_ended,
    // join_button_box, (digits), daily_bonus, round, host_back, party_suggest, in_progress, can_host,
    // ongoing_hosts
    let a = ["", "", "", "", "", "", "", "", "", "", "", "", "", "Play", "Plavable 0/6", ""];
    assert_eq!(state_for(&a), State::HomeScreenCannotHost);
}

/// Windows OCR on a phone reads this font's small "y" as "v" or "u": "Partv", "partu".
#[test]
fn y_misreads_still_match() {
    use lra_kernel::raid::has;
    assert!(has("party", "arty") && has("partv", "arty") && has("partu", "arty"));
    assert!(has("plavable06", "p1ay".replace('1', "l").as_str()));
    assert!(!has("part", "arty"));
    assert_eq!(state_for(&["", "Partu", "", ""]), State::PlayJoinScreen);
    assert_eq!(state_for(&["", "Partv", "SKIP"]), State::PlayHostScreen);
}

/// A boss change mid-run no longer stops the bot on the spot (crystalis farming went down with
/// it): only on a screen where it would host or join.
#[test]
fn boss_change_stops_only_at_link_raid_screens() {
    use lra_kernel::platform::PlatformError;
    use lra_kernel::raid::{is_link_raid_screen, BossEntry};
    let m0 = Mock::new(&[]).now;
    let schedule = vec![
        BossEntry { start_ms: m0 - 60_000, boss: "ai".into(), offset: 0.1 },
        BossEntry { start_ms: m0 + 5_000, boss: "other".into(), offset: 0.2 },
    ];
    // nothing on screen but unknown ones: runs on past the change until stopped
    let mut m = Mock::new(&[]);
    m.stop_after = Some(60);
    let r = RaidBot::new(&mut m, lra_kernel::regions::builtin(), settings(), Lists::default(), schedule, "test").unwrap().run();
    assert!(matches!(r, Err(PlatformError::Stopped)), "{r:?}");
    assert!(m.now > m0 + 15_000, "ran past the change (and a boss check)");
    assert!(m.logs.iter().any(|l| l.contains("The boss has changed")));

    assert!(is_link_raid_screen(State::JoinScreen) && is_link_raid_screen(State::HomeScreenCanHost));
    assert!(!is_link_raid_screen(State::CrysRetryScreen) && !is_link_raid_screen(State::ResultsScreen));
}

/// "Playable x/y" as read, slash dropped: the Great Hunt (2026-12) made it x/10, where v1's "any
/// 0 means none left" would never host again.
#[test]
fn playable_counts_read() {
    use lra_kernel::raid::playable_counts;
    assert_eq!(playable_counts("p1ayab1e66"), Some((6, 6)));
    assert_eq!(playable_counts("p1ayab1e56"), Some((5, 6)));
    assert_eq!(playable_counts("p1ayab1e06"), Some((0, 6)));
    assert_eq!(playable_counts("p1ayab1e010"), Some((0, 10)));
    assert_eq!(playable_counts("p1ayab1e910"), Some((9, 10)));
    assert_eq!(playable_counts("p1ayab1e1010"), Some((10, 10)));
    assert_eq!(playable_counts("p1ayab1e"), None);
}

/// The host level from the "Lvl. N" label, for when the number alone doesn't read.
#[test]
fn host_level_from_label() {
    use lra_kernel::raid::level_after_lvl;
    assert_eq!(level_after_lvl("lvl4"), Some(4));
    assert_eq!(level_after_lvl("lvl20"), Some(20));
    assert_eq!(level_after_lvl("1v1i2"), Some(12));
    assert_eq!(level_after_lvl("lvl"), None);
    assert_eq!(level_after_lvl("round5"), None);
}

/// The join level from the digit templates when OCR reads nothing (Windows OCR missed the lone
/// "8" of a level 8 battle in a 1014x576 window, 2026-12-21).
#[test]
fn join_level_reads_without_ocr() {
    for (path, want) in [
        ("tests/assets/pc_1014x576_join_lvl8.png", 8),
        ("tests/assets/pc_1024x576_join_lvl20.png", 20),
        ("tests/assets/pc_1024x576_join_lvl9.png", 9),
    ] {
        let img = image::open(path).unwrap().to_rgba8();
        let (w, h) = img.dimensions();
        let mut m = Mock::new(&[]);
        m.layout = Layout::new(w, h, Os::Pc);
        m.shot = Some(Frame::new(w, h, img.into_raw()));
        let mut bot = RaidBot::new(&mut m, lra_kernel::regions::builtin(), settings(), Lists::default(), vec![], "test").unwrap();
        assert_eq!(bot.join_level().unwrap(), Some(want), "{path}");
    }
}

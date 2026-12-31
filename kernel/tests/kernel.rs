use lra_kernel::layout::{Layout, Platform};
use lra_kernel::names::{is_close_name, normalize_list_name, parse_name_list, sequence_ratio};
use lra_kernel::settings::{parse_diff_list, Element, Settings, EX_DIFF};
use lra_kernel::vision::{difficulty_band, difficulty_sample_rect, Frame};

fn phone() -> Layout {
    Layout::new(2340, 1080, Platform::Mobile).with_safe_area(110.0, 110.0)
}

fn close(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

/// Template-matched positions: PC capture scaled to 1080p (= reference px) -> 2340x1080 phone.
#[test]
fn layout_matches_measured_phone_positions() {
    let l = phone();
    // (name, ref_x, anchor, phone_x)
    let cases = [
        ("back_icon", 34.0, 0.0, 144.0),
        ("refresh_icon", 559.0, 0.0, 669.0),
        ("refresh_text", 638.0, 0.0, 748.0),
        ("joined_battles_label", 821.0, 0.0, 933.0),
        ("sidebar_joined", 98.0, 0.0, 208.0),
        ("filter_icon", 409.0, 0.0, 519.0),
        ("search_icon", 986.0, 0.5, 1196.0),
        ("search_text", 1076.0, 0.5, 1286.0),
        ("panel_title", 1350.0, 0.7, 1600.0),
        ("round_label", 1354.0, 0.7, 1603.0),
        ("players_label", 1335.0, 0.7, 1585.0),
        ("join_btn", 1406.0, 0.845, 1685.0),
        ("strategy_hints", 1575.0, 1.0, 1881.0),
        ("lp_icon", 1380.0, 1.0, 1689.0),
        ("menu_grid", 1800.0, 1.0, 2109.0),
    ];
    for (name, rx, ax, px) in cases {
        let got = l.map_x(rx, ax);
        assert!(close(got, px, 4.0), "{name}: expected {px}, got {got}");
    }
    // Join is bottom-anchored above the PC-only key-hint bar: +29 px on mobile.
    assert!(close(l.map_y(904.0, 29.0), 933.0, 2.0));
    assert!(close(l.map_y(450.0, 0.0), 450.0, 2.0));
}

#[test]
fn calibration_recovers_safe_area() {
    let l = Layout::new(2340, 1080, Platform::Mobile).calibrate_from_landmarks(144.0, 2109.0);
    assert!(close(l.safe_left, 110.0, 2.0), "{}", l.safe_left);
    assert!(close(l.safe_right, 110.0, 2.0), "{}", l.safe_right);
}

/// On a 16:9 PC window the mapping must equal v1's `client_left + f * client_width`.
#[test]
fn pc_layout_is_v1_identity() {
    let l = Layout::new(1024, 576, Platform::Pc);
    let r = lra_kernel::regions::builtin();
    for name in r.names() {
        let d = r.def(name).unwrap();
        let rect = r.rect(&l, name).unwrap();
        if let Some(f) = d.rect {
            assert!(close(rect.x0, f[0] * 1024.0, 0.01) && close(rect.y1, f[3] * 576.0, 0.01), "{name}");
        }
    }
}

#[test]
fn regions_cover_the_v1_set() {
    let r = lra_kernel::regions::builtin();
    // v1 had 88; the 4 crisis ones are gone with crisis, crys_crystalis_title, login_bonus_title, news_hide_today, news_close, notice_tabs, item_validity_ok, returning_to_title_ok, title_support, title_tap_to_start and asset_download_ok are new
    assert_eq!(r.names().count(), 189);
    assert!(r.def("crisis_team_name").is_none());
    for must in ["join_button", "join_button_box", "refresh_button", "current_player_count", "boss_hp", "menu_button"] {
        assert!(r.def(must).is_some(), "{must}");
    }
}

#[test]
fn phone_regions_land_on_the_right_ui() {
    let (l, r) = (phone(), lra_kernel::regions::builtin());
    // Join button centre on the phone screenshot is ~(1890, 977).
    let (x, y) = r.tap_point(&l, "join_button").unwrap();
    assert!(close(x, 1890.0, 40.0) && close(y, 977.0, 25.0), "join tap {x},{y}");
    assert!(r.rect(&l, "join_button_box").unwrap().contains(1888.0, 977.0));
    // "Lvl. 4" in the right panel sits around (1655, 218).
    assert!(r.rect(&l, "join_lvl").unwrap().contains(1655.0, 218.0));
    // Refresh button text ~(805, 50).
    let (x, y) = r.tap_point(&l, "refresh_button").unwrap();
    assert!(close(x, 705.0, 60.0) && close(y, 50.0, 25.0), "refresh {x},{y}");
}

fn load(path: &str) -> Frame {
    let img = image::open(path).expect(path).to_rgba8();
    Frame::new(img.width(), img.height(), img.into_raw())
}

/// Same rule, two platforms: the selected raid is Lvl. 4, whose badge colour must map to 1..=4.
#[test]
fn difficulty_colour_reads_the_same_on_pc_and_phone() {
    let r = lra_kernel::regions::builtin();
    for (path, layout) in [
        ("tests/assets/pc_1024x576_backup_requests.png", Layout::new(1024, 576, Platform::Pc)),
        ("tests/assets/phone_2340x1080_backup_requests.jpg", phone()),
    ] {
        let f = load(path);
        assert_eq!((f.width, f.height), (layout.width, layout.height));
        let sample = difficulty_sample_rect(&layout, r.rect(&layout, "join_lvl").unwrap());
        let hsv = f.mean_rgb(sample).hsv();
        assert_eq!(difficulty_band(hsv), Some(1..=4), "{path}: {hsv:?}");
    }
}

#[test]
fn sequence_ratio_matches_python_difflib() {
    let cases = [
        ("thefrozenfish", "thefrozenfishy", 0.9629629629629629),
        ("giwaku", "giwaku", 1.0),
        ("liquidag", "1iquidag", 0.875),
        ("abcd", "bcda", 0.75),
        ("sarlon", "sar1on", 0.8333333333333334),
        ("hotmurarising", "hotmurarisng", 0.96),
        ("tovi", "tovl", 0.75),
    ];
    for (a, b, want) in cases {
        assert!((sequence_ratio(a, b) - want).abs() < 1e-12, "{a} {b}");
    }
}

#[test]
fn name_matching_like_v1() {
    assert_eq!(normalize_list_name("<#0FA>Aoi_Chan!"), "aoichan");
    assert_eq!(normalize_list_name("a<b"), "ab");
    let friends = parse_name_list("TheFrozenFishy\nab\n<#F00>LiquidAg\n");
    assert_eq!(friends, vec!["liquidag", "thefrozenfishy"]);
    assert!(is_close_name("thefrozenfish", &friends)); // 1 edit, ratio .96
    assert!(is_close_name("1iquidag", &friends)); // OCR l->1
    assert!(!is_close_name("tovi", &friends));
    assert!(!is_close_name("ab", &friends));
}

#[test]
fn settings_import_v1_ini_and_resolve() {
    let ini = "[general]\ndefault_team = LR Auto\njoin_diff = 4,8-12,ex\nhost_diff = ex\nauto_host = true\n\
               first_host_of_the_day_diff = \njoin_friends = True\nsleep_multiplier = 1.5\n\
               [team_overrides]\n1 = \n12 = Kill Team\nex = Ex Team\n\
               [crystalis]\nelement = Forest\n[crisis]\ndiff = very hard\n[tff]\nhalt = false\n";
    let s = Settings::from_legacy_ini(ini).unwrap();
    assert_eq!(s.general.sleep_multiplier, 1.5);
    assert_eq!(s.crystalis.element, Element::Forest);
    let r = s.resolve().unwrap();
    assert_eq!(r.levels_to_find, vec![4, 8, 9, 10, 11, 12, EX_DIFF]);
    assert_eq!(r.host_diff, EX_DIFF);
    assert_eq!(r.first_host_diff, EX_DIFF); // empty -> host_diff
    assert_eq!(r.join_max_difficulty, EX_DIFF);
    assert_eq!(r.teams[&12], "killteam");
    assert_eq!(r.teams[&EX_DIFF], "exteam");
    assert_eq!(r.other_team, "exteam"); // highest non-default
    assert_eq!(r.kill_team, "exteam"); // default team runs lvl 4 -> other team kills
    // JSON round trip, the format both shells store.
    assert_eq!(Settings::from_json(&s.to_json()).unwrap(), s);
}

#[test]
fn bad_settings_are_reported() {
    assert!(parse_diff_list("4,x").is_err());
    assert!(parse_diff_list("9-3").is_err());
    assert!(Settings::from_legacy_ini("[crystalis]\nelement = wind\n").is_err());
    let mut s = Settings::default();
    s.general.host_diff = "0".into();
    assert!(s.resolve().is_err());
}

/// "Joined Battles 4 / 20" at 1366x768: the "/" reads as a weak 6, which must not make it 46.
#[test]
fn joined_count_digits_at_1366() {
    let r = lra_kernel::regions::builtin();
    let l = Layout::new(1366, 768, Platform::Pc);
    for (path, l, want) in [
        ("tests/assets/pc_1366x768_joined_battles.png", l, vec![4]),
        ("tests/assets/pc_1024x576_join_9of20.png", Layout::new(1024, 576, Platform::Pc), vec![9]),
    ] {
        let f = load(path);
        let img = lra_kernel::imgops::crop_v1(&f, &l, r.rect(&l, "joined_battles").unwrap());
        let d = lra_kernel::digits::read_digits(&img);
        let confident: Vec<u8> = d.glyphs.iter().take_while(|(g, s)| g.is_some() && *s >= 0.75).map(|(g, _)| g.unwrap()).collect();
        assert_eq!(confident, want, "{path}: {:?}", d.glyphs);
    }
}

/// "Available Free Plays: 1 / 5": the teal "1" by the digit templates (Windows OCR read nothing).
#[test]
fn pvp_free_plays_digit() {
    let r = lra_kernel::regions::builtin();
    let l = Layout::new(1024, 576, Platform::Pc);
    let f = load("tests/assets/pc_1024x576_pvp_1_free_play.png");
    let img = lra_kernel::imgops::crop_v1(&f, &l, r.rect(&l, "pvp_free_plays_n").unwrap());
    let d = lra_kernel::digits::read_digits(&img);
    assert!(matches!(d.glyphs.first(), Some((Some(1), s)) if *s >= 0.8), "{:?}", d.glyphs);
}

/// The join screen's "00:23:29" time left, by the digit templates (for the under-an-hour kill).
#[test]
fn join_time_digits() {
    let r = lra_kernel::regions::builtin();
    let l = Layout::new(1024, 576, Platform::Pc);
    let f = load("tests/assets/pc_1024x576_join_23min_left.png");
    let img = lra_kernel::imgops::crop_v1(&f, &l, r.rect(&l, "join_time").unwrap());
    let d = lra_kernel::digits::read_digits(&img);
    let s: String = d.glyphs.iter().filter(|(g, s)| g.is_some() && *s >= 0.8).map(|(g, _)| char::from(b'0' + g.unwrap())).collect();
    assert_eq!(s, "002329", "{:?}", d.glyphs);
}

#[test]
fn rn_and_m_read_the_same() {
    use lra_kernel::names::normalize_1_and_0 as n;
    assert_eq!(n("inreturningtothe"), n("inretumingtothe"));
    assert!(n("inreturningtothe").contains("retum"));
    assert_eq!(n("ok"), "0k");
}

use crys_kernel::layout::{Layout, Platform};
use crys_kernel::crys::sequence_ratio;
use crys_kernel::vision::Frame;

fn phone() -> Layout {
    Layout::new(2340, 1080, Platform::Mobile).with_safe_area(110.0, 110.0)
}

fn close(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

/// The anchor model, from template-matching a PC capture (scaled to 1080p = reference px) against
/// a 2340x1080 phone capture of the same screen (the link raid Backup Requests screen, which has
/// all five anchor kinds). The crys screens use anchors 0 and 1, checked in the crys tests below.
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
    assert!(close(l.map_y(450.0, 0.0), 450.0, 2.0));
}





fn load(path: &str) -> Frame {
    let img = image::open(path).expect(path).to_rgba8();
    Frame::new(img.width(), img.height(), img.into_raw())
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




// ---------------------------------------------------------------- crys reader

use crys_kernel::crys::{fuzzy_match, load_result, result_to_json, CrysNames};

#[test]
fn bundled_names_load_like_v1_filters() {
    let n = CrysNames::bundled();
    assert!(n.styles.iter().any(|s| s == "Glitterjoy Snow Globe"));
    assert!(n.crys.iter().any(|s| s == "Quickstep++"));
    assert!(n.subcrys.iter().any(|s| s == "DEF +6"));
    // sorted longest first so substring hits prefer the most specific name
    assert!(n.crys.windows(2).all(|w| w[0].chars().count() >= w[1].chars().count()));
}

#[test]
fn fuzzy_match_like_v1() {
    let n = CrysNames::bundled();
    // real Tesseract output from the PC captures
    assert_eq!(fuzzy_match("a\nQuickstep++ (", &n.crys).as_deref(), Some("Quickstep++"));
    assert_eq!(
        fuzzy_match("> Increases HP recovery amount by 4_", &n.subcrys).as_deref(),
        Some("Increases HP recovery amount by 4%.")
    );
    assert_eq!(fuzzy_match("» Increases SPD by 4.", &n.subcrys).as_deref(), Some("Increases SPD by 4."));
    assert_eq!(fuzzy_match("Glitterjoy Snow Globe", &n.styles).as_deref(), Some("Glitterjoy Snow Globe"));
    assert_eq!(fuzzy_match("VION OY Snow UIi0ove\nDika Avann", &n.crys), None);
}

#[test]
fn result_file_round_trips_sorted() {
    let m = load_result(r#"{"b": {"meta": {"ascension": 5}}, "a": {"X++": ["DEF +6"]}}"#);
    let s = result_to_json(&m);
    assert!(s.find("\"a\"").unwrap() < s.find("\"b\"").unwrap());
    assert_eq!(load_result(&s), m);
    assert!(load_result("not json").is_empty());
}

// Matched captures of the same kioku on PC (1024x576 client) and phone (lossless scrcpy capture
// of a 2340x1080 SM-S942B at 1302x601). Values: Lvl 147, Magic 120, Ascension 1.
// (JPEG is not good enough here: the unlit ascension icons are near-grey and v1 decides on hue.)
use crys_kernel::crys::{colour_around, grid_columns};

fn phone_crys() -> Layout {
    Layout::new(2340, 1080, Platform::Mobile).with_safe_area(110.0, 110.0)
}

/// The same phone seen through scrcpy at 1302x601 (safe area scales with it).
fn phone_scrcpy() -> Layout {
    let k = 601.0 / 1080.0;
    Layout::new(1302, 601, Platform::Mobile).with_safe_area(110.0 * k, 110.0 * k)
}

#[test]
fn crys_ascension_reads_the_same_on_pc_and_phone() {
    let r = crys_kernel::regions::crys();
    for (path, l) in [
        ("tests/assets/crys_details_pc_1024x576.png", Layout::new(1024, 576, Platform::Pc)),
        ("tests/assets/crys_details_phone_1302x601.png", phone_scrcpy()),
    ] {
        let f = load(path);
        let lit: Vec<bool> = (0..5)
            .map(|i| {
                let (x, y) = r.tap_point(&l, &format!("ascension_nr_{i}")).unwrap();
                crys_kernel::crys::ascension_lit(&f, &l, x, y).0
            })
            .collect();
        assert_eq!(lit, vec![true, false, false, false, false], "{path}");
    }
    // phone captures, light art behind the panel: A0 (read as A5 by the old "not purple" test), A2
    let l = Layout::new(2340, 1080, Platform::Mobile).with_safe_area(111.0, 111.0);
    for (path, want) in [
        ("tests/assets/crys_details_a0_phone_2340x1080.png", [false, false, false, false, false]),
        ("tests/assets/crys_details_a2_phone_2340x1080.png", [true, true, false, false, false]),
    ] {
        let f = load(path);
        let lit: Vec<bool> = (0..5)
            .map(|i| {
                let (x, y) = r.tap_point(&l, &format!("ascension_nr_{i}")).unwrap();
                crys_kernel::crys::ascension_lit(&f, &l, x, y).0
            })
            .collect();
        assert_eq!(lit, want, "{path}");
    }
}

#[test]
fn crys_stock_grid_has_more_columns_on_wide_phones() {
    let r = crys_kernel::regions::crys();
    assert_eq!(grid_columns(&Layout::new(1024, 576, Platform::Pc), &r).len(), 4);
    let cols = grid_columns(&phone_crys(), &r);
    assert_eq!(cols.len(), 5);
    // measured column centres on the phone capture
    for (got, want) in cols.iter().zip([437.0, 616.0, 796.0, 976.0, 1155.0]) {
        assert!(close(*got, want, 15.0), "{cols:?}");
    }
    // first slot of the Stock grid is a crys (not purple = not the empty-slot colour)
    let (f, l) = (load("tests/assets/crys_stock_phone_1302x601.png"), phone_scrcpy());
    let small = grid_columns(&l, &r);
    assert_eq!(small.len(), 5);
    let (_, y) = r.tap_point(&l, "crys_nr_0_0").unwrap();
    // the 5th column holds a crys: a gold star, not an empty (purple) slot
    assert!(!colour_around(&f, &l, small[4], y, 1.0).0);
}

#[test]
fn crys_regions_land_on_phone_ui() {
    let (r, l) = (crys_kernel::regions::crys(), phone_crys());
    // kioku name "Désintégration" text ~x 1490..1765, y ~200 on the phone
    assert!(r.rect(&l, "kioku_name").unwrap().contains(1600.0, 200.0));
    // "147" of Lvl. 147 ~ (1620, 385); "120" of Magic Lvl ~ (1975, 520)
    assert!(r.rect(&l, "kioku_level").unwrap().contains(1620.0, 385.0));
    assert!(r.rect(&l, "magic_level").unwrap().contains(1975.0, 520.0));
    // next kioku arrow ~ (1375, 545)
    let (x, y) = r.tap_point(&l, "next_kioku_button").unwrap();
    assert!(close(x, 1375.0, 40.0) && close(y, 545.0, 40.0), "{x},{y}");
}

// ---------------------------------------------------------------- numbers without OCR

use crys_kernel::crys::{CrysOptions, CrysReader};
use crys_kernel::platform::{Action, LogLevel, OcrRequest, PResult, Platform as Shell};

/// A still screenshot, no OCR engine at all: numbers must come from the digit templates.
struct Still {
    frame: Frame,
    layout: Layout,
}

impl Shell for Still {
    fn capture(&mut self) -> PResult<Frame> {
        Ok(self.frame.clone())
    }
    fn ocr(&mut self, _: &Frame, _: &OcrRequest) -> PResult<String> {
        Ok(String::new())
    }
    fn act(&mut self, _: Action) -> PResult<()> {
        Ok(())
    }
    fn sleep(&mut self, _: u64) -> PResult<()> {
        Ok(())
    }
    fn now_ms(&self) -> i64 {
        0
    }
    fn log(&mut self, _: LogLevel, _: &str) {}
    fn save_screenshot(&mut self, _: &Frame, _: &str) -> PResult<()> {
        Ok(())
    }
    fn layout(&mut self) -> PResult<Layout> {
        Ok(self.layout)
    }
    fn http_get(&mut self, _: &str) -> Option<String> {
        None
    }
}

fn read_numbers(path: &str, layout: Layout) -> (Option<u32>, Option<u32>, Option<u32>) {
    let mut p = Still { frame: load(path), layout };
    let mut r = CrysReader::new(&mut p, crys_kernel::regions::crys(), CrysNames::bundled(), CrysOptions::default(), Default::default(), |_| {}).unwrap();
    (r.ocr_level("kioku_level").unwrap(), r.ocr_level("magic_level").unwrap(), r.ocr_current_stat("special_level").unwrap())
}

#[test]
fn levels_read_from_digit_templates_on_pc_and_phone() {
    for (path, l) in [
        ("tests/assets/crys_details_pc_1024x576.png", Layout::new(1024, 576, Platform::Pc)),
        ("tests/assets/crys_details_phone_1302x601.png", phone_scrcpy()),
    ] {
        let (k, m, _) = read_numbers(path, l);
        assert_eq!((k, m), (Some(147), Some(120)), "{path}");
    }
    for (path, l) in [
        ("tests/assets/crys_skills_pc_1024x576.png", Layout::new(1024, 576, Platform::Pc)),
        ("tests/assets/crys_skills_phone_1302x601.png", phone_scrcpy()),
    ] {
        assert_eq!(read_numbers(path, l).2, Some(4), "{path}");
    }
}

#[test]
fn phone_swipes_stay_inside_the_list() {
    use crys_kernel::layout::phone_swipes;
    let l = phone_crys();
    let y = 0.33 * 1080.0; // v1 wheel point, level with the tab bar
    for (notches, to_end) in [(5, true), (-20, true), (10, false), (-3, false)] {
        let s = phone_swipes(&l, 1845.0, y, notches, to_end, 72.6);
        assert!(!s.is_empty());
        for sw in &s {
            let (lo, hi) = (sw.y0.min(sw.y1), sw.y0.max(sw.y1));
            assert!(lo >= y + 0.06 * 1080.0 - 0.5 && hi <= 0.84 * 1080.0 + 0.5, "{notches} {to_end}: {sw:?}");
            // finger moves up for wheel-down (positive notches)
            assert_eq!(sw.y1 < sw.y0, notches > 0);
        }
        if to_end {
            assert_eq!(s.len(), 1, "to_end is one swipe");
        }
    }
    // 10 notches of the grid page = 726 px in at most 0.35 h steps
    let total: f32 = phone_swipes(&l, 600.0, y, 10, false, 72.6).iter().map(|s| (s.y0 - s.y1).abs()).sum();
    assert!((total - 726.0).abs() < 2.0, "{total}");
}

/// On a 16:9 PC window the mapping must equal v1's `client_left + f * client_width`.
#[test]
fn pc_layout_is_v1_identity() {
    let l = Layout::new(1024, 576, Platform::Pc);
    let r = crys_kernel::regions::crys();
    for name in r.names() {
        if let Some(f) = r.def(name).unwrap().rect {
            let rect = r.rect(&l, name).unwrap();
            assert!(close(rect.x0, f[0] * 1024.0, 0.01) && close(rect.y1, f[3] * 576.0, 0.01), "{name}");
        }
    }
}

/// Screenshots from `crys_reader layouts` (the Stock screen at different phone shapes), checked by
/// eye and named `<W>x<H>_safe<inset>_cols<columns>.png`: the column rule must give that count.
/// Add a file here for every new shape a user reports.
#[test]
fn crys_grid_columns_match_every_recorded_layout() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/assets/layouts");
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let r = crys_kernel::regions::crys();
    let mut checked = 0;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(".png") else { continue };
        let parts: Vec<&str> = stem.split('_').collect();
        let [size, safe, cols] = parts[..] else { panic!("bad layout asset name {name}") };
        let (w, h) = size.split_once('x').unwrap();
        let (w, h): (u32, u32) = (w.parse().unwrap(), h.parse().unwrap());
        let inset: f32 = safe.trim_start_matches("safe").parse().unwrap();
        let want: usize = cols.trim_start_matches("cols").parse().unwrap();
        let l = Layout::new(w, h, Platform::Mobile).with_safe_area(inset, inset);
        assert_eq!(grid_columns(&l, &r).len(), want, "{name}");
        checked += 1;
    }
    println!("{checked} recorded layouts checked");
}

#[test]
fn crys_in_use_badges_are_seen() {
    use crys_kernel::crys::in_use_badge;
    // PC, slot 1 selected: EX crys (blue badge, in slot 2) at column 0, the slot's own crys (red) at column 2
    let f = load("tests/assets/crys_stock_inuse_pc_1024x576.png");
    let l = Layout::new(1024, 576, Platform::Pc);
    let r = crys_kernel::regions::crys();
    let cols = grid_columns(&l, &r);
    let y = r.tap_point(&l, "crys_nr_0_0").unwrap().1;
    let seen: Vec<bool> = cols.iter().map(|&x| in_use_badge(&f, &l, x, y).0).collect();
    assert_eq!(seen, vec![true, false, true, false]);
    // the other Stock captures: red at column 0 (the selected slot's EX), blue at column 2
    for (path, l, want) in [
        ("tests/assets/crys_stock_pc_1024x576.png", Layout::new(1024, 576, Platform::Pc), vec![true, false, true, false]),
        ("tests/assets/crys_stock_phone_1302x601.png", phone_scrcpy(), vec![true, false, true, false, false]),
    ] {
        let f = load(path);
        let y = r.tap_point(&l, "crys_nr_0_0").unwrap().1;
        let seen: Vec<bool> = grid_columns(&l, &r).iter().map(|&x| in_use_badge(&f, &l, x, y).0).collect();
        assert_eq!(seen, want, "{path}");
    }
    // PC after paging (overshot ~0.15 row): the top row's blue badge is half under the grid's top
    // edge, and the selected crys next to it has the gold ring (not a badge)
    let l = Layout::new(1024, 576, Platform::Pc);
    let f = load("tests/assets/crys_stock_paged_pc_1024x576.png");
    let cols = grid_columns(&l, &r);
    let step = 0.168 * 576.0;
    for (y, want) in [(152.0, vec![false, true, false, false]), (152.0 + step, vec![true, false, false, false])] {
        let seen: Vec<bool> = cols.iter().map(|&x| in_use_badge(&f, &l, x, y).0).collect();
        assert_eq!(seen, want, "paged PC row at {y}");
    }
}

#[test]
fn short_stat_lines_survive_ocr_misreads() {
    let n = CrysNames::bundled();
    for (ocr, want) in [
        ("ATK +10", "ATK +10"),
        ("ATK +1O", "ATK +10"),
        ("+ ATK + IO", "ATK +10"),
        ("* ATK+10", "ATK +10"),
        ("ATK +l2", "ATK +12"),
        ("DEF +6", "DEF +6"),
        ("Max HP +4O", "Max HP +40"),
        ("Increases SPD by 4.", "Increases SPD by 4."),
    ] {
        assert_eq!(fuzzy_match(ocr, &n.subcrys).as_deref(), Some(want), "{ocr}");
    }
}

#[test]
fn stat_clean_up_leaves_every_name_intact() {
    use crys_kernel::crys::clean_stat_text;
    let n = CrysNames::bundled();
    for name in n.styles.iter().chain(&n.crys).chain(&n.subcrys) {
        assert_eq!(&clean_stat_text(name), name);
        assert_eq!(fuzzy_match(name, &n.styles.iter().chain(&n.crys).chain(&n.subcrys).cloned().collect::<Vec<_>>()).as_deref(), Some(name.as_str()));
    }
}

/// Real OCR reads from a PC debug log (2026-11-29), Focused Guard++ and others.
#[test]
fn sub_stats_from_real_ocr_reads() {
    use crys_kernel::crys::best_match;
    let n = CrysNames::bundled();
    let v = |a: &str, b: &str| vec![a.to_string(), b.to_string()];
    for (reads, want) in [
        (v("• Increases by 2-", "+ Increases HPrecovery by 2—"), "Increases HP recovery amount by 2%."),
        (v("Irrreue•wtecwery mwmtby3.-", "Increases HPrecoveryamountby3.—"), "Increases HP recovery amount by 3.5%."),
        (v("• ATK+IO", "+ ATK+IO"), "ATK +10"),
        (v("• +208", "• MaxHP+208"), "Max HP +208"),
        (v("• 'ncreases break effect by 5.4%.", "+ Increases break effect by 5.4%."), "Increases break effect by 5.4%."),
        (v("• Irrreases debuff Nt rate by 1%.", "+ Increases debuff hit rate by 1%."), "Increases debuff hit rate by 1%."),
        (v("• ±buff M rate by 2.5%.", "• Increases debuff hit rate by 2.5%."), "Increases debuff hit rate by 2.5%."),
        (v("• RES by 1.2%.", "+ Increases debuff RES by 1.2%."), "Increases debuff RES by 1.2%."),
        (v("Increases SPD by 4.", "e Increases SPD by 4."), "Increases SPD by 4."),
        (v("Increases HP recovery amount by 1...", ""), "Increases HP recovery amount by 1%."),
    ] {
        assert_eq!(best_match(&reads, &n.subcrys).as_deref(), Some(want), "{reads:?}");
    }
    assert_eq!(best_match(&v("", ""), &n.subcrys), None);
    // cut-off texts are flagged as guesses (meta.guessed), whole ones aren't
    use crys_kernel::crys::looks_cut_off;
    for t in ["+ Increases HPrecovery by 2—", "Increases HPrecoveryamountby3.—", "Increases HP recovery amount by 1. ...", "Increases HP recovery amount b…"] {
        assert!(looks_cut_off(t), "{t}");
    }
    for t in ["Increases SPD by 4.", "• ATK+IO", "Increases debuff hit rate by 2.5%.", "Increases HP recovery amount by 2%."] {
        assert!(!looks_cut_off(t), "{t}");
    }
    // "by 1. …" is 1.2% or 1.5%: nothing visible tells them apart, the highest is taken
    assert_eq!(best_match(&v("Increases HP recovery amount by 1. ...", ""), &n.subcrys).as_deref(), Some("Increases HP recovery amount by 1.5%."));
    assert_eq!(best_match(&v("Increases break effect by 5. ...", ""), &n.subcrys).as_deref(), Some("Increases break effect by 5.8%."));
    assert!(crys_kernel::crys::truncation_ambiguous("Increases HP recovery amount by 1. ...", &n.subcrys));
    assert!(!crys_kernel::crys::truncation_ambiguous("Increases HPrecoveryamountby3.—", &n.subcrys));
}

/// `crys_reader layouts` on a 1080 px tall phone with a 111 px cutout (2026-11-29): width ->
/// (columns, first column centre x), measured from the screenshots. Plus the PC (no cutout).
#[test]
fn crys_grid_columns_match_measured_phone_shapes() {
    let r = crys_kernel::regions::crys();
    for (w, n, x0) in [
        (1920, 3, 405.0),
        (2040, 3, 465.0),
        (2160, 4, 435.0),
        (2220, 4, 465.0),
        (2280, 5, 405.0),
        (2340, 5, 435.0),
        (2400, 5, 465.0),
        (2460, 6, 405.0),
        (2520, 6, 435.0),
        (2640, 7, 405.0),
    ] {
        let l = Layout::new(w, 1080, Platform::Mobile).with_safe_area(111.0, 111.0);
        let cols = grid_columns(&l, &r);
        assert_eq!(cols.len(), n, "{w}x1080 columns");
        assert!((cols[0] - x0).abs() <= 4.0, "{w}x1080 first column at {} not {x0}", cols[0]);
        assert!((cols[1] - cols[0] - 180.0).abs() < 1.0);
    }
    let pc = grid_columns(&Layout::new(1920, 1080, Platform::Pc), &r);
    assert_eq!(pc.len(), 4);
    assert!((pc[0] - 0.163 * 1920.0).abs() <= 4.0, "PC first column {}", pc[0]);
}

#[test]
fn toolbox_link_packs_the_reading() {
    use crys_kernel::crys::{base64url, toolbox_link};
    assert_eq!(base64url(b"f"), "Zg");
    assert_eq!(base64url(b"fo"), "Zm8");
    assert_eq!(base64url(b"foo"), "Zm9v");
    assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
    let json = r#"{"Madoka":{"Swift Grace++":["ATK +10"]}}"#;
    let link = toolbox_link(json);
    assert!(link.starts_with("https://thefrozenfishy.github.io/exedra-dmg-calc/#/character-crys?crys="), "{link}");
    std::fs::write(std::env::temp_dir().join("crys_link.txt"), &link).unwrap();
}

/// Paging the Stock grid on the phone (frames of a screen recording, 2026-11-29, 2340x1080 with a
/// 111 px cutout, scaled to 480x221): the swipe moved 3.67 rows, not 4, so the next row sits a
/// third of a row lower than the first row's spot. The measurement must find that, and "no move".
#[test]
fn grid_page_shift_is_measured() {
    use crys_kernel::crys::{grid_shift, grid_strip, grid_strip_rect, NOTCH_REF_PX};
    let k = 480.0 / 2340.0;
    let l = Layout::new(480, 221, Platform::Mobile).with_safe_area(111.0 * k, 111.0 * k);
    let r = crys_kernel::regions::crys();
    let cols = grid_columns(&l, &r);
    let row0 = r.tap_point(&l, "crys_nr_0_0").unwrap().1;
    let step = r.tap_point(&l, "crys_nr_0_1").unwrap().1 - row0;
    let last = r.tap_point(&l, "crys_nr_0_3").unwrap().1;
    let rect = grid_strip_rect(&cols, row0, last, step, &l);
    let a = grid_strip(&load("tests/assets/stock_page_40_5_phone_480x221.png"), rect);
    let b = grid_strip(&load("tests/assets/stock_page_42_5_phone_480x221.png"), rect);
    let expected = 10.0 * l.len(NOTCH_REF_PX);
    let rows = grid_shift(&a, &b, expected, step) / step;
    // the exact spot within a row; whole rows lean long (a row read twice, never one skipped):
    // this 3.67-row swipe falls a third of a row short of 10 notches and comes back as 3.67 or
    // 4.67, never 2.67
    assert!(((rows - 3.67) % 1.0).abs() < 0.12 || ((rows - 3.67) % 1.0 - 1.0).abs() < 0.12, "moved {rows:.2} rows");
    assert!(rows > 3.5 && rows < 4.8, "moved {rows:.2} rows");
    let close = grid_shift(&a, &b, 3.67 * step, step) / step;
    assert!((close - 3.67).abs() < 0.12, "with an accurate expectation: {close:.2} rows");
    assert_eq!(grid_shift(&a, &a, expected, step), 0.0);
}

/// A busy screen gave the digit reader overlapping blobs, the glyph box came out reversed and the
/// release build asked for ~370 GB, killing the Android app mid-run. Noise and off-screen rects
/// must just read.
#[test]
fn digit_reader_survives_noise_and_odd_rects() {
    use crys_kernel::layout::{Layout, Platform as Os, PxRect};
    use crys_kernel::vision::Frame;
    use image::{Rgb, RgbImage};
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
        let _ = crys_kernel::digits::read_digits(&img);
    }
    let frame = Frame::new(1024, 576, vec![90; 1024 * 576 * 4]);
    let l = Layout::new(1024, 576, Os::Pc);
    for r in [
        PxRect { x0: 1424.0, y0: 985.0, x1: 785.0, y1: 591.0 },
        PxRect { x0: -50.0, y0: -50.0, x1: -10.0, y1: -10.0 },
        PxRect { x0: 1000.0, y0: 500.0, x1: 1100.0, y1: 700.0 },
    ] {
        let c = crys_kernel::imgops::crop_v1(&frame, &l, r);
        let _ = crys_kernel::digits::read_digits(&c);
    }
}

/// Paging on a PC whose 10 wheel notches moved 4.5 rows instead of 4 (a user's recording,
/// 2026-12-03, scaled to 637x359): the expected-distance guess was half a row off and a row was
/// skipped. The last read row is found again by its icons: mid-scroll it has moved up (about two
/// rows here), and once it has scrolled out of view nothing may be "found".
#[test]
fn grid_page_finds_the_last_row_again() {
    use crys_kernel::crys::{find_row, gray_rect, grid_strip_rect, last_row_rect};
    let l = Layout::new(637, 359, Platform::Pc);
    let r = crys_kernel::regions::crys();
    let cols = grid_columns(&l, &r);
    let row0 = r.tap_point(&l, "crys_nr_0_0").unwrap().1;
    let step = r.tap_point(&l, "crys_nr_0_1").unwrap().1 - row0;
    let last = r.tap_point(&l, "crys_nr_0_3").unwrap().1;
    let strip = grid_strip_rect(&cols, row0, last, step, &l);
    let row = last_row_rect(strip, last, step);
    let a = load("tests/assets/stock_scroll_pc_637x359_a.png");
    let row_a = gray_rect(&a, row, 1.0);
    // not moved: found where it was
    let (m0, _) = find_row(&row_a, &gray_rect(&a, strip, 1.0), row.y0 - strip.y0, None).expect("found unmoved");
    assert!(m0.abs() < 1.0, "{m0}");
    let b = gray_rect(&load("tests/assets/stock_scroll_pc_637x359_b.png"), strip, 1.0);
    let (m1, s1) = find_row(&row_a, &b, row.y0 - strip.y0, None).expect("found mid-scroll");
    eprintln!("mid-scroll: {:.2} rows, match {s1:.2}", m1 / step);
    assert!(m1 / step > 1.0 && m1 / step < 3.0, "{:.2} rows", m1 / step);
    // a wildly wrong expectation can't pull it to another row when the match is clear
    let (m2, _) = find_row(&row_a, &b, row.y0 - strip.y0, Some(3.0 * step)).unwrap();
    assert_eq!(m1, m2);
    let gone = find_row(&row_a, &gray_rect(&load("tests/assets/stock_scroll_pc_637x359_c.png"), strip, 1.0), row.y0 - strip.y0, Some(2.4 * step));
    assert!(gone.is_none(), "{gone:?}");
}


#[test]
fn a_misread_1_after_by_is_still_1_percent() {
    // Aqua Tempest's EX crys, 2026-12-23: "by l%." tied 1% and 8% and became 8%
    let n = crys_kernel::crys::CrysNames::bundled();
    for t in ["Increases debuff hit rate by l%.", "Increases debuff hit rate by I%.", "Increases debuff hit rate by |%."] {
        assert_eq!(crys_kernel::crys::best_match(&[t.to_string()], &n.subcrys).as_deref(), Some("Increases debuff hit rate by 1%."), "{t}");
    }
}

#[test]
fn max_hp_label_survives_ocr_slips() {
    // the reroller stopped with "Max HP" not found (2026-12-23)
    use crys_kernel::reroll::{is_label, join_same_row, Effect};
    use crys_kernel::{PxRect, TextLine};
    for t in ["Max HP", "|O MaxHP", "Ma×HP", "Max HR", "□ Max H P", "MaxIHP"] {
        assert!(is_label(t, Effect::MaxHp), "{t}");
    }
    for t in ["Rarity", "DEF", "ATK", "All", "Effect", "Debuff RES", "HP Recovery Amount"] {
        assert!(!is_label(t, Effect::MaxHp), "{t}");
    }
    let l = |t: &str, x0: f32| TextLine { text: t.into(), rect: PxRect { x0, y0: 100.0, x1: x0 + 30.0, y1: 120.0 } };
    let j = join_same_row(vec![l("HP", 60.0), l("Max", 20.0)]);
    assert_eq!(j.len(), 1);
    assert!(is_label(&j[0].text, Effect::MaxHp));
}

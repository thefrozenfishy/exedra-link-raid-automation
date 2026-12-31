//! The link raid bot: `link_raid_automation.py` (v1) ported 1:1.
//!
//! Same screens, same checks in the same order (`current_state`), same actions and waits
//! (`handle`, the v1 `main()` match). Differences, all on purpose:
//! - text is read with the platform OCR (Windows OCR / ML Kit) instead of Tesseract; the v1
//!   whitelists become a filter on the result, and every read is lowercased and stripped to
//!   letters and digits like v1's `get_text_in_img`;
//! - numbers use the kernel's digit templates (v1 `get_nrs_in_img`, same templates);
//! - one capture per screen check instead of one per region (v1 grabbed the window for every
//!   read); a fresh one after every click, scroll and wait;
//! - positions come from `regions.toml` with Unity safe-area anchors, so the same code drives a
//!   phone (v1: fractions of the PC window);
//! - screenshots and the crys reader go through the platform;
//! - crisis (and its spam mode and cycle stats) is left out: the game removed it.
//!
//! Every v1 function is named in a `v1 ...` comment where it is ported. Things that still need a
//! check on a phone are marked [UNVERIFIED on mobile] in `regions.toml` / here.

use crate::digits;
use crate::imgops;
use crate::layout::{Layout, PxRect};
use crate::names::{is_close_name, normalize_1_and_0};
use crate::platform::{Action, LogLevel, OcrMode, OcrRequest, PResult, Platform, PlatformError};
use crate::regions::{boss_to_offset, Regions};
use crate::settings::{Resolved, Settings, EX_DIFF, LP_REFILLS_A_DAY, QP_REFILLS_A_DAY};
use crate::vision::{self, Frame, Hsv, Rgb};
use image::imageops::FilterType;

pub mod chores;

/// The screens v1 tells apart (`CurrentState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    JoinScreen,
    NoJoinsFound,
    TopJoinIsFull,
    NetworkError,
    NewDay,
    News,
    HomeScreen,
    FailedToJoin,
    JoinedBattlesScreen,
    SaRetry,
    SaExit,
    HostScreen,
    HomeScreenCanHost,
    HomeScreenCannotHost,
    HomeScreenWaitingForFirstGameToFinish,
    NoAction,
    ResultsScreen,
    CrysResultsScreen,
    NoMoreBattlesJoined,
    CrysRetryScreen,
    CrysFailed,
    JoinBackScreen,
    MultiBackScreen,
    HostBackScreen,
    FollowScreen,
    PlayJoinScreen,
    PlayHostScreen,
    CrysSelectScreen,
    CrysTopMenuScreen,
    CrysMultiTicketPopup,
    CrysTeamSelectScreen,
    CrysFarmFailedScreen,
    RefillLp,
    RefillQp,
    DailyBonusCounter,
    DailyBonus,
    BattleAlreadyEnded,
    ConnectionIssue,
    HostSkipPrompt,
    ClaimHostResults,
    CurrentlyHostingScreen,
    ExScreen,
    TowerNextScreen,
    BattleOnManual,
    BattleOnSemi,
    Continue,
    /// "Item Validity Confirmation": items about to expire (new in the Rust port; v1 got stuck)
    ItemValidity,
    /// "Returning to Title screen." popup with a single OK (new in the Rust port; v1 got stuck)
    ReturningToTitle,
    /// the title screen ("Tap to Start"), known by its "Support" button (new in the Rust port)
    TitleScreen,
    /// "asset update required. Begin download?" after a new game day/patch (new in the Rust port)
    AssetDownload,
    /// "The battle in progress ended. The valid battle time expired." with a single OK (new in
    /// the Rust port; v1 got stuck)
    BattleTimeExpired,
    /// "The season is ending soon ... Proceed to play this battle?" (OK)
    SeasonEnding,
    ResumeBattle,
}

/// Player lists for joining (v1 friends.txt, hates.txt and the online community list),
/// already normalised with [`crate::names::parse_name_list`].
#[derive(Clone, Debug, Default)]
pub struct Lists {
    pub friends: Vec<String>,
    pub hates: Vec<String>,
    pub community: Vec<String>,
}

/// One entry of `boss_schedule.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct BossEntry {
    pub start_ms: i64,
    pub boss: String,
    pub offset: f32,
}

pub const BOSS_SCHEDULE_URL: &str =
    "https://raw.githubusercontent.com/thefrozenfishy/exedra-link-raid-automation/main/boss_schedule.json";
pub const COMMUNITY_URL: &str =
    "https://raw.githubusercontent.com/thefrozenfishy/exedra-link-raid-automation/main/community.txt";
pub const RELEASES_URL: &str = "https://api.github.com/repos/thefrozenfishy/exedra-link-raid-automation/releases/latest";

/// Parse `boss_schedule.json` (`[{"boss", "offset", "start": "2026-11-19T12:00:00+09:00"}]`).
pub fn parse_boss_schedule(json: &str) -> Vec<BossEntry> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return vec![] };
    let mut out: Vec<BossEntry> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            Some(BossEntry {
                start_ms: parse_iso_ms(e.get("start")?.as_str()?)?,
                boss: e.get("boss")?.as_str()?.trim().to_string(),
                offset: e.get("offset")?.as_f64()? as f32,
            })
        })
        .collect();
    out.sort_by_key(|e| e.start_ms);
    out
}

/// v1 `get_current_boss_offset`: the last entry that has started. None if none has.
pub fn current_boss(schedule: &[BossEntry], now_ms: i64) -> Option<&BossEntry> {
    schedule.iter().take_while(|e| e.start_ms <= now_ms).last()
}

/// "2026-11-19T12:00:00+09:00" / "...Z" -> ms since the epoch (UTC).
pub fn parse_iso_ms(s: &str) -> Option<i64> {
    let s = s.trim();
    let (date, rest) = s.split_once('T')?;
    let mut d = date.split('-').map(|x| x.parse::<i64>());
    let (y, mo, da) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let (time, tz_min) = if let Some(t) = rest.strip_suffix('Z') {
        (t, 0)
    } else if let Some(i) = rest.rfind(['+', '-']) {
        let (t, z) = rest.split_at(i);
        let sign = if z.starts_with('-') { -1 } else { 1 };
        let (zh, zm) = z[1..].split_once(':').unwrap_or((&z[1..], "0"));
        (t, sign * (zh.parse::<i64>().ok()? * 60 + zm.parse::<i64>().ok()?))
    } else {
        (rest, 0)
    };
    let mut t = time.split(':');
    let h: i64 = t.next()?.parse().ok()?;
    let mi: i64 = t.next()?.parse().ok()?;
    let sec: f64 = t.next().unwrap_or("0").parse().ok()?;
    let days = days_from_civil(y, mo, da);
    Some(((days * 86_400 + h * 3600 + mi * 60 - tz_min * 60) as f64 * 1000.0 + sec * 1000.0) as i64)
}

/// Days since 1970-01-01 (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// ms since the epoch -> "2026-11-29T13-51-00" (UTC), for file names.
pub fn stamp(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // civil_from_days
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{:02}-{:02}-{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

// ------------------------------------------------------------------ the bot

/// Debug mode: ticks in a row on an unrecognised screen before it is saved as `NO_ACTION.png`.
pub const STUCK_TICKS: u32 = 3;

/// v1 `FORCE_CRYS_SWAP_AFTER`: back to crys farming after this long in link raid.
const FORCE_CRYS_SWAP_AFTER_MS: i64 = 6 * 3600 * 1000;

pub struct RaidBot<'a, P: Platform> {
    p: &'a mut P,
    layout: Layout,
    regions: Regions,
    s: Settings,
    r: Resolved,
    lists: Lists,
    schedule: Vec<BossEntry>,
    version: String,
    frame: Option<Frame>,
    // v1 module globals
    sa_retry_count: u32,
    refresh_count: u32,
    join_with_strongest_team: bool,
    /// the NewDay state came from the "Returning to the Lighthouse" popup
    new_day_popup: bool,
    current_diff_range: Vec<u8>,
    orb_colour: &'static str,
    crys_to_lr_swap_ms: Option<i64>,
    boss_offset: f32,
    /// the online boss changed since the start: stop at the next link raid screen
    boss_changed: bool,
    /// the Link Raid home screen last seen had the Great Hunt button (Play and Backup Requests
    /// moved right): its taps use the `_gh` regions
    great_hunt: bool,
    /// the daily chores are to be done at the next hub (see chores.rs)
    chores_due: bool,
    /// the game day the chores were last done in this run
    chores_done_day: Option<i64>,
    /// what the hub's red dots asked for at the last look (see chores.rs)
    chores_want: Option<chores::Want>,
    /// when each red-dot chore (Magia Box, PvP, missions, gift box) and the event quests were last tried, ms
    chores_tried: [Option<i64>; 5],
}

/// Which corner of a rect v1 clicked (`click(box[0], box[1])` / `click(box[2], box[3])`).
#[derive(Clone, Copy)]
enum Corner {
    TopLeft,
    BottomRight,
}

/// "1 In Progress" over Play, as read: "| Progress", "i Progfes" (2026-12-23: that one didn't
/// count, so the bot hosted again while the day's first host was still running).
pub fn in_progress_text(t: &str) -> bool {
    ["gress", "prog", "pr0g", "ogre", "0gre", "nprg"].iter().any(|k| t.contains(k))
}

impl<'a, P: Platform> RaidBot<'a, P> {
    pub fn new(p: &'a mut P, regions: Regions, s: Settings, lists: Lists, schedule: Vec<BossEntry>, version: &str) -> PResult<Self> {
        let r = s.resolve().map_err(|e| PlatformError::Other(e.0))?;
        let layout = p.layout()?;
        let mut bot = RaidBot {
            p,
            layout,
            regions,
            s,
            r,
            lists,
            schedule,
            version: version.into(),
            frame: None,
            sa_retry_count: 0,
            refresh_count: 0,
            join_with_strongest_team: false,
            new_day_popup: false,
            current_diff_range: vec![],
            orb_colour: "",
            crys_to_lr_swap_ms: None,
            boss_offset: 0.0,
            boss_changed: false,
            great_hunt: false,
            chores_due: false,
            chores_done_day: None,
            chores_want: None,
            chores_tried: [None; 5],
        };
        bot.boss_offset = bot.current_boss_offset();
        Ok(bot)
    }

    pub fn settings(&self) -> &Settings {
        &self.s
    }

    // ---------------------------------------------------------------- plumbing

    fn log(&mut self, level: LogLevel, msg: impl AsRef<str>) {
        self.p.log(level, msg.as_ref());
    }

    fn debug(&mut self, msg: impl AsRef<str>) {
        self.p.log(LogLevel::Debug, msg.as_ref());
    }

    fn info(&mut self, msg: impl AsRef<str>) {
        self.p.log(LogLevel::Info, msg.as_ref());
    }

    /// `pyautogui.sleep(SLEEP_MULT * secs)`.
    fn wait(&mut self, secs: f32) -> PResult<()> {
        self.frame = None;
        self.p.sleep((secs * self.s.general.sleep_multiplier * 1000.0).round() as u64)
    }

    fn frame(&mut self) -> PResult<&Frame> {
        if self.frame.is_none() {
            self.frame = Some(self.p.capture()?);
        }
        Ok(self.frame.as_ref().unwrap())
    }

    fn rect(&self, name: &str) -> PxRect {
        self.regions.rect(&self.layout, name).unwrap_or_else(|e| panic!("unknown region {}", e.0))
    }

    fn row(&self, name: &str, i: u32) -> PxRect {
        self.regions.row(&self.layout, name, i).unwrap_or_else(|e| panic!("unknown region {}", e.0))
    }

    fn act(&mut self, a: Action) -> PResult<()> {
        self.frame = None;
        self.p.act(a)
    }

    /// v1 `click_name`: a point region's point; for a rect v1 used its top-left corner.
    fn click_name(&mut self, name: &str) -> PResult<()> {
        self.debug(format!("Clicking on {name}"));
        let d = self.regions.def(name).unwrap_or_else(|| panic!("unknown region {name}"));
        let (x, y) = if d.point.is_some() {
            self.regions.tap_point(&self.layout, name).unwrap()
        } else {
            let r = self.rect(name);
            (r.x0, r.y0)
        };
        self.act(Action::Tap { x, y })
    }

    /// v1 `click_name_box`: the centre of a rect.
    fn click_box(&mut self, name: &str) -> PResult<()> {
        self.debug(format!("Clicking on box {name}"));
        let (x, y) = self.rect(name).center();
        self.act(Action::Tap { x, y })
    }

    /// v1 `click(box[0], box[1])` / `click(box[2], box[3])`.
    fn click_corner(&mut self, name: &str, c: Corner) -> PResult<()> {
        let r = self.rect(name);
        let (x, y) = match c {
            Corner::TopLeft => (r.x0, r.y0),
            Corner::BottomRight => (r.x1, r.y1),
        };
        self.debug(format!("Clicking on a corner of {name}"));
        self.act(Action::Tap { x, y })
    }

    /// v1 `scroll(clicks, *text_locations["scroll_location"])`.
    fn scroll(&mut self, notches: i32) -> PResult<()> {
        let (x, y) = self.regions.tap_point(&self.layout, "scroll_location").unwrap();
        self.act(Action::Scroll { x, y, notches, to_end: notches.abs() >= 20 })
    }

    /// v1 `get_text_in_img`: the region's text, lowercased, letters and digits only.
    /// `whitelist`: v1's Tesseract whitelist, applied as a filter.
    fn text_ex(&mut self, name: &str, make_bw: bool, whitelist: Option<&str>) -> PResult<String> {
        let r = self.rect(name);
        self.text_rect(r, name, make_bw, whitelist)
    }

    fn text(&mut self, name: &str) -> PResult<String> {
        self.text_ex(name, false, None)
    }

    fn text_bw(&mut self, name: &str) -> PResult<String> {
        self.text_ex(name, true, None)
    }

    /// `normalize_1_and_0(get_text_in_img(name))`.
    fn text01(&mut self, name: &str) -> PResult<String> {
        Ok(normalize_1_and_0(&self.text(name)?))
    }

    fn text_rect(&mut self, r: PxRect, tag: &str, make_bw: bool, whitelist: Option<&str>) -> PResult<String> {
        let layout = self.layout;
        // small UI text at 576p: twice the size reads far better with Windows OCR / ML Kit; on a
        // phone made straight from its own pixels (see imgops::crop_for_ocr)
        let img = imgops::crop_for_ocr(self.frame()?, &layout, r, 2);
        let g = imgops::to_gray(&img);
        let g = if make_bw { imgops::otsu(&g) } else { g };
        self.ocr_gray(&g, tag, whitelist)
    }

    /// `text`, with the crop's contrast stretched first (1st..99th percentile to 0..255): for
    /// glowing grey text on a light panel, which OCR otherwise reads as noise.
    fn text_stretched(&mut self, name: &str) -> PResult<String> {
        let layout = self.layout;
        let r = self.rect(name);
        let img = imgops::crop_for_ocr(self.frame()?, &layout, r, 2);
        let g = imgops::stretch(&imgops::to_gray(&img), 0.01, 0.99);
        Ok(normalize_1_and_0(&self.ocr_gray(&g, name, None)?))
    }

    fn ocr_gray(&mut self, g: &image::GrayImage, tag: &str, whitelist: Option<&str>) -> PResult<String> {
        let req = OcrRequest { mode: OcrMode::Block, whitelist: whitelist.map(String::from) };
        let mut raw = self.p.ocr(&imgops::gray_to_frame(g), &req)?;
        if raw.trim().is_empty() {
            // Windows OCR sometimes reads nothing from a tight crop that it reads fine with some
            // room around it ("Retry" on a 2340x1080 phone: "" as is, "Retry" with a margin). One
            // retry with a margin in the crop's border colour; reads that work are unchanged.
            raw = self.p.ocr(&imgops::gray_to_frame(&imgops::pad_gray(g, 24)), &req)?;
        }
        let mut t: String = raw.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        if let Some(w) = whitelist {
            let w = w.to_lowercase();
            t.retain(|c| w.contains(c));
        }
        self.debug(format!("{tag} > {raw:?} -> {t:?}"));
        Ok(t)
    }

    /// v1 `get_play_mode_text`: blur, threshold at 180, 2x, one word of "FULAOTMN".
    fn play_mode_text(&mut self) -> PResult<String> {
        let layout = self.layout;
        let r = self.rect("upper_current_play_mode");
        let img = imgops::crop_v1(self.frame()?, &layout, r);
        let g = imgops::blur3(&imgops::to_gray(&img));
        let mut bw = g.clone();
        for p in bw.pixels_mut() {
            p.0[0] = if p.0[0] > 180 { 235 } else { 0 };
        }
        let bw = imgops::resize_gray(&bw, bw.width() * 2, bw.height() * 2, FilterType::Triangle);
        let req = OcrRequest { mode: OcrMode::Word, whitelist: Some("FULAOTMNulaotmn".into()) };
        let raw = self.p.ocr(&imgops::gray_to_frame(&bw), &req)?;
        let t: String = raw.to_lowercase().chars().filter(|c| "fulaotmn".contains(*c)).collect();
        self.debug(format!("upper_current_play_mode > {raw:?} -> {t:?}"));
        Ok(t)
    }

    /// The Link Raid home screen (v1's checks): `great_hunt` reads the regions for the layout with
    /// the Great Hunt button, where Play and Backup Requests sit 0.10 of the width further right
    /// (PC 1280x720, 2026-12-19). None when it isn't the home screen.
    fn link_raid_home(&mut self, great_hunt: bool) -> PResult<Option<State>> {
        use State::*;
        let n = |base: &str| if great_hunt { format!("{base}_gh") } else { base.to_string() };
        let in_progress = self.text01(&n("in_progress_box"))?;
        if in_progress.contains("v1ewresu1ts") {
            self.great_hunt = great_hunt;
            return Ok(Some(HomeScreenCanHost));
        }
        let hostable = self.text01(&n("can_host_box"))?;
        if !has(&hostable, "p1ay") {
            return Ok(None);
        }
        self.great_hunt = great_hunt;
        let ongoing = self.text01(&n("ongoing_hosts_box"))?;
        if ongoing.contains("resu") {
            return Ok(Some(ClaimHostResults));
        }
        if !self.s.general.auto_host {
            return Ok(Some(HomeScreenCannotHost));
        }
        // sure digits only: "Joined 2" read as 20 with a weak 0 (0.50) after it, so 2 + 20 hit the
        // 18 and the bot joined instead of hosting (2026-12-31)
        let r = self.rect(&n("battles_ended"));
        let ended = self.nrs_rect_sure(r, &n("battles_ended"), DIFF_DIGIT_MIN_SCORE)?;
        let r = self.rect(&n("battles_joined"));
        let joined = self.nrs_rect_sure(r, &n("battles_joined"), DIFF_DIGIT_MIN_SCORE)?;
        if ended + joined >= 18 {
            return Ok(Some(HomeScreenCannotHost));
        }
        if in_progress.contains("1n") {
            return Ok(Some(HomeScreenCannotHost));
        }
        match playable_counts(&hostable) {
            // "Playable 0/10" and the like (v1 knew only x/6 and looked for any 0 or 5)
            Some((left, max)) => {
                if left == 0 {
                    return Ok(Some(HomeScreenCannotHost));
                }
                if left + 1 == max && in_progress_text(&ongoing) {
                    return Ok(Some(HomeScreenWaitingForFirstGameToFinish));
                }
            }
            None => {
                if hostable.contains('0') {
                    return Ok(Some(HomeScreenCannotHost));
                }
                if hostable.contains('5') && in_progress_text(&ongoing) {
                    return Ok(Some(HomeScreenWaitingForFirstGameToFinish));
                }
            }
        }
        Ok(Some(HomeScreenCanHost))
    }

    /// The play mode's upper line read for small windows: upscaled before thresholding, and the
    /// threshold taken from the crop itself (its brightest 15%), black text on white. At 1024x576
    /// "SEMI" is ~7 px tall and v1's fixed 180 left bits of it (Tesseract: "SEMI)" this way,
    /// "m" or nothing the v1 way; Windows OCR nothing).
    fn play_mode_text_scaled(&mut self) -> PResult<String> {
        let r = self.rect("upper_current_play_mode");
        // the screen's own pixels (a phone's are sharper than v1's 576p scale)
        let g = imgops::to_gray(&imgops::frame_to_rgb(&self.frame()?.crop(r)));
        let k = (72.0 / g.height().max(1) as f32).ceil().max(2.0) as u32;
        let up = imgops::blur(&imgops::resize_gray(&g, g.width() * k, g.height() * k, FilterType::Lanczos3), k as f32 / 3.0);
        let mut vals: Vec<u8> = up.pixels().map(|p| p.0[0]).collect();
        vals.sort_unstable();
        let t = vals[(vals.len() as f32 * 0.85) as usize];
        let mut bw = up.clone();
        for p in bw.pixels_mut() {
            p.0[0] = if p.0[0] > t { 0 } else { 255 };
        }
        let bw = imgops::pad(&bw, 20, 255);
        let raw = self.p.ocr(&imgops::gray_to_frame(&bw), &OcrRequest { mode: OcrMode::Line, whitelist: None })?;
        let t = normalize_1_and_0(&raw.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>());
        self.debug(format!("upper_current_play_mode (scaled) > {raw:?} -> {t:?}"));
        Ok(t)
    }

    /// v1 `get_nrs_in_img`: the digits in a region (0 if none).
    fn nrs(&mut self, name: &str) -> PResult<u32> {
        let r = self.rect(name);
        self.nrs_rect(r, name)
    }

    fn nrs_rect(&mut self, r: PxRect, tag: &str) -> PResult<u32> {
        let layout = self.layout;
        let img = imgops::crop_v1(self.frame()?, &layout, r);
        let d = digits::read_digits(&img);
        let v = d.value().unwrap_or(0);
        self.debug(format!("For {tag} found {v} ({:?})", d.glyphs));
        Ok(v)
    }

    /// [`Self::nrs_rect`] with only the digits matched for sure (score at least `min`): the
    /// header's "Lvl. 4 Rose Garden Witch" read as "40", the edge of the next letter as a weak 0
    /// (0.60), and the level then fell back to 20 (2026-12-22 log).
    fn nrs_rect_sure(&mut self, r: PxRect, tag: &str, min: f32) -> PResult<u32> {
        let layout = self.layout;
        let img = imgops::crop_v1(self.frame()?, &layout, r);
        let d = digits::read_digits(&img);
        let sure = d.glyphs.iter().filter(|(g, s)| g.is_some() && *s >= min).fold(0u32, |v, (g, _)| v * 10 + g.unwrap() as u32);
        // nothing sure (a thin "1" matched at 0.58 in one log): the plain read, as before
        let v = if sure > 0 { sure } else { d.value().unwrap_or(0) };
        self.debug(format!("For {tag} found {v} (sure {min}: {:?})", d.glyphs));
        Ok(v)
    }

    /// [`Self::nrs`], but 0 unless every glyph matched a digit with at least `min` confidence.
    fn nrs_min(&mut self, name: &str, min: f32) -> PResult<u32> {
        let layout = self.layout;
        let r = self.rect(name);
        let img = imgops::crop_v1(self.frame()?, &layout, r);
        let d = digits::read_digits(&img);
        let sure = !d.unsure && d.glyphs.iter().all(|(g, s)| g.is_some() && *s >= min);
        let v = if sure { d.value().unwrap_or(0) } else { 0 };
        self.debug(format!("For {name} found {v} (min {min}: {:?})", d.glyphs));
        Ok(v)
    }

    /// "Joined Battles N / 20": the confident digits from the left, stopping at the first doubtful
    /// one. At 1366x768 the "/" after a lone digit read as a 6 at 0.55 (the 4 at 0.91), so "4 / 20"
    /// came out as 46, over the 18 limit, and the bot went back and forth between the two tabs
    /// (2026-12-19 user log).
    fn joined_count(&mut self) -> PResult<u32> {
        let layout = self.layout;
        let r = self.rect("joined_battles");
        let img = imgops::crop_v1(self.frame()?, &layout, r);
        let d = digits::read_digits(&img);
        let mut v = 0u32;
        for (g, s) in &d.glyphs {
            match g {
                Some(g) if *s >= JOINED_MIN_SCORE => v = v * 10 + *g as u32,
                _ => break,
            }
        }
        self.debug(format!("For joined_battles found {v} ({:?})", d.glyphs));
        Ok(v)
    }

    /// The join / retreat button's text, thresholded at the crop's own brightest 15% (white text
    /// on the light beige button): Windows OCR read the plain crop of "Retreat" as nothing at
    /// 1366x768 (2026-12-19 user log), this way it reads.
    fn join_button_bright(&mut self) -> PResult<String> {
        let r = self.rect("join_button_box");
        let layout = self.layout;
        let g = imgops::to_gray(&imgops::crop_for_ocr(self.frame()?, &layout, r, 2));
        let mut vals: Vec<u8> = g.pixels().map(|p| p.0[0]).collect();
        if vals.is_empty() {
            return Ok(String::new());
        }
        vals.sort_unstable();
        let t = vals[(vals.len() as f32 * 0.85) as usize];
        let mut bw = g.clone();
        for p in bw.pixels_mut() {
            p.0[0] = if p.0[0] > t { 0 } else { 255 };
        }
        let bw = imgops::pad(&bw, 10, 255);
        let raw = self.p.ocr(&imgops::gray_to_frame(&bw), &OcrRequest::block())?;
        let t = normalize_1_and_0(&raw.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>());
        self.debug(format!("join_button_box (bright) > {raw:?} -> {t:?}"));
        Ok(t)
    }

    /// v1 `get_nrs_in_img(..., bright_range=(lo, hi))`: digits whose gray value is in a range.
    fn nrs_bright(&mut self, name: &str, lo: u8, hi: u8) -> PResult<u32> {
        let layout = self.layout;
        let r = self.rect(name);
        let img = imgops::crop_v1(self.frame()?, &layout, r);
        let g = imgops::to_gray(&img);
        let mut up = imgops::resize_gray(&g, g.width() * 8, g.height() * 8, FilterType::CatmullRom);
        for p in up.pixels_mut() {
            p.0[0] = if (lo..=hi).contains(&p.0[0]) { 255 } else { 0 };
        }
        let d = digits::read_digits_bw(&up);
        let v = d.value().unwrap_or(0);
        self.debug(format!("For {name} found {v} (bright {lo}..{hi})"));
        Ok(v)
    }

    /// v1 `get_color_diff_range`: mean HSV of the small sample box at the region's centre.
    fn colour(&mut self, name: &str) -> PResult<Hsv> {
        let layout = self.layout;
        let r = vision::difficulty_sample_rect(&layout, self.rect(name));
        let c = self.frame()?.mean_rgb(r).hsv();
        Ok(c)
    }

    /// Mean colour of a whole region (v1 `is_scroll_at_bottom`, orb colour, crys drops).
    fn mean(&mut self, r: PxRect) -> PResult<Rgb> {
        Ok(self.frame()?.mean_rgb(r))
    }

    fn screenshot(&mut self, tag: &str, region: Option<&str>) -> PResult<()> {
        let r = region.map(|n| self.rect(n));
        let f = self.frame()?;
        let img = match r {
            Some(r) => f.crop(r),
            None => f.clone(),
        };
        self.p.save_screenshot(&img, tag)
    }

    // ---------------------------------------------------------------- boss

    /// v1 `get_current_boss_offset`.
    fn current_boss_offset(&mut self) -> f32 {
        let fallback = self.s.general.boss.trim().to_lowercase();
        if self.schedule.is_empty() || !self.s.general.use_online_boss {
            return boss_to_offset(&fallback);
        }
        let now = self.p.now_ms();
        match current_boss(&self.schedule, now).cloned() {
            Some(e) => {
                self.info(format!("Current boss is {} with offset {} (use_online_boss=true)", e.boss, e.offset));
                if e.offset > 0.0 { e.offset } else { boss_to_offset(&fallback) }
            }
            None => boss_to_offset(&fallback),
        }
    }

    /// v1 `setup_text_locations`: re-read the window/screen size; note a boss change.
    fn setup(&mut self, first: bool) -> PResult<()> {
        self.layout = self.p.layout()?;
        self.frame = None;
        self.debug(format!(
            "Client area resolution is {}x{} (safe {}/{})",
            self.layout.width, self.layout.height, self.layout.safe_left, self.layout.safe_right
        ));
        if !first && !self.boss_changed {
            let now = self.current_boss_offset();
            if (now - self.boss_offset).abs() > 1e-4 {
                // v1 stopped right here; crystalis farming and finishing joined battles don't
                // depend on the boss, so only stop once the bot is about to host or join
                self.boss_changed = true;
                self.log(
                    LogLevel::Warn,
                    "The boss has changed: the bot stops at the next Link Raid screen (other screens keep going)",
                );
            }
        }
        Ok(())
    }

    // ---------------------------------------------------------------- v1 helpers

    /// v1 `translate_hsv_to_difficulty_range` (also sets CURRENT_DIFF_RANGE).
    fn diff_range(&mut self, name: &str) -> PResult<Vec<u8>> {
        let c = self.colour(name)?;
        let span: Vec<u8> = match vision::difficulty_band(c) {
            Some(r) => r.collect(),
            None => {
                self.log(LogLevel::Error, format!("HSV was H={:.0}, S={:.2}, V={:.2}", c.h, c.s, c.v));
                vec![0]
            }
        };
        self.current_diff_range = span.clone();
        Ok(span)
    }

    fn whitelist_for(nrs: &[u8], ones: &str) -> String {
        let mut s: Vec<char> = nrs.iter().flat_map(|n| n.to_string().chars().collect::<Vec<_>>()).collect();
        s.sort();
        s.dedup();
        let mut w: String = s.into_iter().collect();
        if nrs.contains(&1) {
            w.push_str(ones);
        }
        w
    }

    /// v1 `find_coords_for_eligable_difficulty`: is the top battle on the join list one to join?
    /// The selected battle's level on the join screen (the "Lvl. N" box of the right panel), None
    /// when it doesn't read. Its colour band narrows the levels it can be (diff_range).
    pub fn join_level(&mut self) -> PResult<Option<u8>> {
        let eligible = self.diff_range("join_lvl")?;
        // The number first by the digit templates, on the right half of the box ("Lvl." left
        // out): Windows OCR missed the lone digit of levels 5-8 (2026-12-21 user video, level 8
        // never joined); the templates read 5-20 from 1014x576 and 1024x576 shots. Only digits
        // matched for sure count ("." and the box edge read as unsure glyphs).
        let mut r = self.rect("join_lvl");
        r.x0 += (r.x1 - r.x0) * 0.5;
        let layout = self.layout;
        let img = imgops::crop_v1(self.frame()?, &layout, r);
        let d = digits::read_digits(&img);
        let sure: String = d
            .glyphs
            .iter()
            .filter(|(g, s)| g.is_some() && *s >= JOIN_LVL_MIN_SCORE)
            .map(|(g, _)| char::from(b'0' + g.unwrap()))
            .collect();
        self.debug(format!("join_lvl digits {sure:?} ({:?})", d.glyphs));
        if let Ok(l) = sure.parse::<u8>() {
            if eligible.contains(&l) {
                return Ok(Some(l));
            }
        }
        let wl = format!("LvlEX{}", Self::whitelist_for(&eligible, "ilI"));
        self.debug(format!("eligible NRs {wl}"));
        let lvl_text = normalize_1_and_0(&self.text_ex("join_lvl", false, Some(&wl))?);
        if lvl_text.contains("ex") {
            // EX has its own black box with white text, not one of the colour bands
            self.current_diff_range = vec![EX_DIFF];
            return Ok(Some(EX_DIFF));
        }
        let t = lvl_text.strip_prefix("1v1").unwrap_or(&lvl_text);
        let t = t.strip_prefix('.').unwrap_or(t);
        let Ok(mut lvl) = t.parse::<u8>() else { return Ok(None) };
        if !eligible.contains(&lvl) && eligible.contains(&(lvl + 10)) {
            lvl += 10;
        }
        if !eligible.contains(&lvl) && lvl >= 10 && eligible.contains(&(lvl - 10)) {
            lvl -= 10;
        }
        Ok(Some(lvl))
    }

    fn eligible_join(&mut self) -> PResult<bool> {
        let Some(lvl) = self.join_level()? else { return Ok(false) };
        self.debug(format!("Found lvl {lvl}"));
        if self.r.join_max_difficulty < lvl && !self.r.levels_to_find.contains(&lvl) {
            return Ok(false);
        }
        let g = self.s.general.clone();
        if g.join_friends || g.join_community || g.ignore_hates {
            for i in 0..3 {
                let r = self.row("union", i);
                let union_text = self.text_rect(r, &format!("union_{i}"), false, None)?;
                let is_union = ["union", "unio", "nion"].iter().any(|t| union_text.contains(t));
                if is_union && g.join_friends {
                    self.info("Joining union member");
                    return Ok(true);
                }
                let name = if is_union { "player_with_union" } else { "player_without_union" };
                let r = self.row(name, i);
                let username = self.text_rect(r, &format!("{name}_{i}"), false, None)?;
                self.debug(format!("User{i} was found to be '{username}'"));
                if username.trim().is_empty() {
                    break;
                }
                if g.join_friends && is_close_name(&username, &self.lists.friends) {
                    self.info(format!("Joining friend {username}"));
                    return Ok(true);
                }
                if g.join_community && is_close_name(&username, &self.lists.community) {
                    self.info(format!("Joining community member {username}"));
                    return Ok(true);
                }
                if g.ignore_hates && is_close_name(&username, &self.lists.hates) {
                    self.info(format!("Ignoring hate {username}"));
                    return Ok(false);
                }
            }
        }
        if g.only_join_friends_and_community {
            return Ok(false);
        }
        Ok(self.r.levels_to_find.contains(&lvl))
    }

    /// v1 `select_correct_team`: click "next team" until the team name shows (30 tries).
    fn select_team(&mut self, team: &str, label: &str, next: &str) -> PResult<()> {
        for _ in 0..30 {
            if has(&self.text(label)?, &team.to_lowercase()) {
                return Ok(());
            }
            self.click_name(next)?;
            self.wait(0.2)?;
        }
        Err(PlatformError::Other(format!("Your team \"{team}\" could not be found! Make sure it exists.")))
    }

    /// The battle header difficulty boxes (v1 `current_difficulty` / `_single_digit`).
    fn current_difficulty_rects(&self) -> (PxRect, PxRect) {
        let multi = self.regions.current_difficulty(&self.layout, self.boss_offset);
        // v1: 3 px narrower on both sides, at the v1 576p scale
        let k = self.layout.len(3.0 * 1080.0 / 576.0);
        let single = PxRect { x0: multi.x0 + k, x1: multi.x1 - k, ..multi };
        (multi, single)
    }

    /// v1 `start_play`: pick the team for the difficulty, then host / play.
    fn start_play(&mut self, is_host: bool) -> PResult<()> {
        let (multi_r, single_r) = self.current_difficulty_rects();
        let single = self.nrs_rect_sure(single_r, "current_difficulty_single_digit", DIFF_DIGIT_MIN_SCORE)?;
        let multi = 10 + self.nrs_rect_sure(multi_r, "current_difficulty", DIFF_DIGIT_MIN_SCORE)? % 10;
        let range = self.current_diff_range.clone();
        self.debug(format!("Spotted diffs: single='{single}', multi='{multi}' and range is {range:?}"));
        let diff: u8 = if range == [EX_DIFF] {
            EX_DIFF
        } else if range.contains(&(multi as u8)) || single == multi {
            multi as u8
        } else if range.contains(&((single % 10) as u8)) {
            (single % 10) as u8
        } else {
            20
        };
        // the kill team is for the battle just joined: the flag stayed set after joining, so the
        // next host (or a join that never got this far) used it too (2026-12-24)
        let kill = std::mem::take(&mut self.join_with_strongest_team) && !is_host;
        let team = if kill && range == [1, 2, 3, 4] {
            self.info("Found an almost full lobby, killing");
            self.r.kill_team.clone()
        } else {
            self.r.teams.get(&diff).cloned().unwrap_or(self.r.default_team.clone())
        };
        self.select_team(&team, "team_name", "next_team")?;
        self.debug(format!("Starting play at difficulty {diff} using {team} because range is {range:?}"));
        if is_host {
            self.click_name("host_battle_button")?;
        } else {
            self.click_name("play_button")?;
            for _ in 0..10 {
                self.wait(0.2)?;
                self.click_name("play_button")?;
            }
        }
        Ok(())
    }

    /// v1 `is_host_ex_mode`.
    fn is_host_ex_mode(&mut self) -> PResult<bool> {
        Ok(self.text_ex("host_ex_label", false, Some("EXLvl.0123456789"))?.contains("ex"))
    }

    /// v1 `enter_host_ex_mode`.
    fn enter_host_ex_mode(&mut self) -> PResult<()> {
        for _ in 0..3 {
            self.click_name("host_ex_enter")?;
            self.wait(1.0)?;
            if self.is_host_ex_mode()? {
                self.info("Switched host screen to EX mode");
                return Ok(());
            }
        }
        self.log(LogLevel::Warn, "Could not confirm switching to EX mode");
        Ok(())
    }

    /// v1 `set_correct_host_difficulty`.
    fn set_host_difficulty(&mut self) -> PResult<()> {
        let bonus = self.nrs_bright("games_until_daily_bonus", 170, 235)?;
        let target = if bonus.to_string().contains('3') { self.r.first_host_diff } else { self.r.host_diff };
        // The EX toggle is available from any level, and leaving EX returns to whatever level
        // was selected before, so the level must be re-read after.
        if target == EX_DIFF {
            if !self.is_host_ex_mode()? {
                self.enter_host_ex_mode()?;
            }
            self.current_diff_range = vec![EX_DIFF];
            return Ok(());
        }
        for _ in 0..3 {
            if !self.is_host_ex_mode()? {
                break;
            }
            self.info("Host screen is in EX mode, switching back to normal levels");
            self.click_name("host_ex_exit")?;
            self.wait(1.0)?;
        }
        for _ in 0..19 {
            let eligible = self.diff_range("host_difficulty")?;
            let wl = Self::whitelist_for(&eligible, "ilI][");
            self.debug(format!("eligible host NRs {wl}"));
            let lvl = normalize_1_and_0(&self.text_ex("host_difficulty", false, Some(&wl))?);
            let mut read = lvl.parse::<u8>().ok().map(|mut lvl| {
                if eligible.contains(&(lvl + 10)) {
                    lvl += 10;
                }
                if lvl >= 10 && eligible.contains(&(lvl - 10)) {
                    lvl -= 10;
                }
                lvl
            });
            if read.is_none() {
                // a lone digit often reads as nothing (Windows OCR); with "Lvl." next to it, it
                // reads (2026-12-20 run: host_difficulty "" twenty times, host_ex_label "Lvl. 4")
                read = level_after_lvl(&self.text("host_ex_label")?);
                if let Some(l) = read {
                    self.debug(format!("host level {l} (from the Lvl. label)"));
                }
            }
            match read {
                Some(l) if l == target => return Ok(()),
                // known: straight there (v1 only stepped down, via level 1 when below)
                Some(l) if l < target && (1..=40).contains(&l) => self.click_name("host_increment")?,
                _ => self.click_name("host_decrement")?,
            }
        }
        self.wait(3.0)?;
        for _ in 0..target.saturating_sub(1) {
            self.click_name("host_increment")?;
        }
        self.diff_range("host_difficulty")?;
        Ok(())
    }

    /// v1 `is_scroll_at_bottom`.
    fn scroll_at_bottom(&mut self) -> PResult<bool> {
        let r = self.rect("scroll_bar");
        let v = self.mean(r)?.hsv().v;
        self.debug(format!("Scroll bar has v={v:.2}"));
        Ok(v >= 0.3)
    }

    /// v1 `claim_battles`.
    fn claim_battles(&mut self) -> PResult<()> {
        let current = self.joined_count()?;
        if current > 3 && current % 10 != 1 {
            self.scroll(60)?;
            for _ in 0..20 {
                if self.text("join_button_box")?.contains("end") || self.join_button_bright()?.contains("end") {
                    self.click_name("join_button")?;
                    return Ok(());
                }
                self.scroll(-3)?;
                if self.scroll_at_bottom()? {
                    break;
                }
            }
        }
        self.click_name("join_battles_tab")?;
        self.click_name("refresh_button")
    }

    /// v1 `refresh_join`.
    fn refresh_join(&mut self) -> PResult<()> {
        self.refresh_count += 1;
        if self.refresh_count == 5 {
            self.refresh_count = 0;
            self.info("Was unable to join, going to claim");
            if self.joined_count()? > 5 {
                self.debug("No joins found, changing to claims");
                return self.click_name("joined_battles_tab");
            }
        }
        self.click_name("refresh_button")
    }

    /// The selected battle's time left in seconds ("00:23:29" in the right panel), by the digit
    /// templates; None unless exactly six digits match for sure.
    fn join_time_left(&mut self) -> PResult<Option<u32>> {
        let r = self.rect("join_time");
        let layout = self.layout;
        let img = imgops::crop_v1(self.frame()?, &layout, r);
        let d = digits::read_digits(&img);
        let sure: Vec<u32> = d.glyphs.iter().filter(|(g, s)| g.is_some() && *s >= 0.8).map(|(g, _)| g.unwrap() as u32).collect();
        self.debug(format!("join_time digits {sure:?}"));
        if sure.len() != 6 {
            return Ok(None);
        }
        let n = |i: usize| sure[i] * 10 + sure[i + 1];
        let (h, m, sec) = (n(0), n(2), n(4));
        Ok((m < 60 && sec < 60).then_some(h * 3600 + m * 60 + sec))
    }

    /// v1 `start_join`.
    fn start_join(&mut self) -> PResult<()> {
        self.join_with_strongest_team = false;
        let mut current = self.joined_count()?;
        if current % 10 == 1 {
            current /= 10;
        }
        if current >= 18 {
            return self.click_name("joined_battles_tab");
        }
        for _ in 0..20 {
            if self.eligible_join()? {
                let players = self.nrs("current_player_count")?;
                if self.s.general.debug_mode {
                    self.screenshot("debug/joins", None)?;
                }
                if players >= 8 {
                    self.debug(format!("Found room with {players} players, killing"));
                    self.join_with_strongest_team = true;
                } else if let Some(left) = self.join_time_left()? {
                    // under an hour left: kill it too (only levels 1-4 use the kill team, start_play)
                    if left < 3600 {
                        self.debug(format!("Found room with {}:{:02} left, killing", left / 60, left % 60));
                        self.join_with_strongest_team = true;
                    }
                }
                self.info("Joining a battle");
                self.refresh_count = 0;
                self.click_name("join_button")?;
                return self.wait(2.0);
            }
            self.scroll(3)?;
            if self.scroll_at_bottom()? {
                break;
            }
        }
        self.refresh_join()
    }

    /// v1 `has_gold_crys_drop`.
    fn has_gold_crys_drop(&mut self) -> PResult<bool> {
        for i in 0..5u32 {
            let r = if i < 4 { self.row("crys_obtain_box", i) } else { self.rect("crys_obtain_box_4") };
            let m = self.mean(r)?;
            let h = m.hsv();
            let msg = format!("r={:.2},g={:.2},b={:.2},h={:.2},s={:.2},v={:.2}", m.r, m.g, m.b, h.h / 360.0, h.s, h.v);
            if vision::is_gold_crys(m) {
                self.debug(format!("Found gold crys in {i} w {msg}"));
                return Ok(true);
            }
            self.debug(format!("Skipping {i} w {msg}"));
        }
        Ok(false)
    }

    /// v1 `swap_to_crys_farming`.
    fn swap_to_crys_farming(&mut self, from_host_screen: bool) -> PResult<()> {
        self.info("Swapping to crys farming");
        if !from_host_screen {
            self.click_name("menu_button")?;
            self.wait(0.5)?;
        }
        self.click_name("menu_button")?;
        self.wait(0.5)?;
        self.click_name("quests_button")?;
        self.wait(0.5)?;
        self.click_name("upgrade_button")?;
        self.wait(10.0)?;
        self.click_name("crys_button")?;
        self.crys_to_lr_swap_ms = None;
        Ok(())
    }

    // ---------------------------------------------------------------- v1 current_state

    /// v1 `current_state`: which screen the game is on. Checks in v1's order.
    pub fn current_state(&mut self) -> PResult<State> {
        use State::*;
        if self.text01("follow_box")?.contains("f0110w") {
            return Ok(FollowScreen);
        }
        if has(&self.text01("party_box")?, "arty") {
            if self.text01("skip_box")?.contains("sk1p") || self.text01("skip_box2")?.contains("sk1p") {
                return Ok(PlayHostScreen);
            }
            return Ok(PlayJoinScreen);
        }
        if self.text01("result_box")?.contains("1v1") {
            // the crys result's last page also shows the "Lvl." column, with Back | Retry under
            // it: ResultsScreen's tap (join_back_box's bottom-right corner) lands on Back, which
            // ended a Multi-Play run of skip tickets (2026-12-28)
            let retry = self.text01("crys_retry_box")?;
            if retry.contains("etry") || retry.contains("retr") {
                return Ok(CrysRetryScreen);
            }
            return Ok(ResultsScreen);
        }
        let host_end = self.text("join_back_box")?;
        if host_end.contains("back") {
            return Ok(JoinBackScreen);
        }
        if host_end.contains("next") {
            return Ok(MultiBackScreen);
        }
        let crys_retry = self.text01("crys_retry_box")?;
        if crys_retry.contains("et") {
            return Ok(CrysRetryScreen);
        }
        if crys_retry.contains("ques") {
            return Ok(HomeScreen);
        }
        if self.text01("crys_result_box")?.contains("bta1ned") || self.text01("crys_result_box2")?.contains("esu1t") {
            return Ok(CrysResultsScreen);
        }
        let err = self.text01("battle_already_ended")?;
        if err.contains("batt1ehas") {
            return Ok(BattleAlreadyEnded);
        }
        if err.contains("err0r") {
            return Ok(ConnectionIssue);
        }
        if err.contains("t1t1e") {
            return Ok(ReturningToTitle);
        }
        if err.contains("d0wn10ad") {
            return Ok(AssetDownload);
        }
        if err.contains("exp1red") {
            return Ok(BattleTimeExpired);
        }
        // "The season is ending soon. You cannot send backup requests or join other battles once
        // a season ends. Proceed to play this battle?" (PC 2026-12-22; no_join_available read
        // "battles" from it and took it for "no more battles joined")
        if err.contains("j01n0ther") || err.contains("t0p1ayth1s") {
            return Ok(SeasonEnding);
        }
        // "A new day has begun. Returning to the Lighthouse." (PC 2026-12-25, after a QP refill)
        if err.contains("11ghth0use") || err.contains("newdayhasbegun") {
            self.new_day_popup = true;
            return Ok(NewDay);
        }
        // "You have a battle in progress. Resume?" (PC 2026-12-25)
        if err.contains("resume") || err.contains("1npr0gress") {
            return Ok(ResumeBattle);
        }
        if has(&err, "w1thy0ur") {
            return Ok(HostSkipPrompt);
        }
        let jb = self.text01("join_button_box")?;
        if jb.contains("etreat") || jb.contains("ended") {
            return Ok(JoinedBattlesScreen);
        }
        if has(&jb, "retry") {
            return Ok(if self.sa_retry_count < 10 { SaRetry } else { SaExit });
        }
        // [APPROXIMATION] only a confident "10": at 22:9 the crys element screen's flower art
        // read as 1 / 0 at 0.51 / 0.58 here (real counts score 0.88+), and it was taken for a
        // full lobby
        if self.nrs_min("current_player_count", FULL_LOBBY_MIN_SCORE)? >= 10 {
            return Ok(TopJoinIsFull);
        }
        if jb.contains("j01n") {
            return Ok(JoinScreen);
        }
        if jb.contains("next") {
            return Ok(TowerNextScreen);
        }
        let daily = self.text01("daily_bonus_box")?;
        if daily.contains("va11d1ty") {
            return Ok(ItemValidity);
        }
        if has(&daily, "da11y") {
            if daily.contains("r1ng") {
                return Ok(RefillLp);
            }
            if daily.contains("cube") {
                return Ok(RefillQp);
            }
            return Ok(DailyBonusCounter);
        }
        if daily.contains("fa11ed") {
            return Ok(CrysFailed);
        }
        if daily.contains("sk1pt1cket") {
            return Ok(CrysMultiTicketPopup);
        }
        if self.text("round_box")?.contains("round") {
            return Ok(HostScreen);
        }
        if self.text("host_back_box")?.contains("back") {
            return Ok(HostBackScreen);
        }
        if self.text("party_suggest_box")?.contains("suggest") {
            return Ok(CurrentlyHostingScreen);
        }
        if let Some(state) = self.link_raid_home(false)? {
            return Ok(state);
        }
        if self.text01("tap_to_continue")?.contains("c0nt1nue") {
            return Ok(Continue);
        }
        if self.text("retreat_box")?.contains("retreat") {
            return Ok(CurrentlyHostingScreen);
        }
        if self.text01("crys_ex_continue_box")?.contains("c0nt") {
            return Ok(ExScreen);
        }
        // the login bonus panel: the PC knew it by the "Next" key hint (next_box), phones show none
        let login = self.text01("login_bonus_title")?;
        if login.contains("10g1n") && login.contains("b0nus") {
            return Ok(DailyBonus);
        }
        // the news carousel: "Hide for Today" is under every page (the banner's own button changes)
        let hide = self.text_stretched("news_hide_today")?;
        if has(&hide, "0day") || hide.contains("h1de") {
            return Ok(News);
        }
        // the notice board behind it: "News | Info | Issues" tabs
        let tabs = self.text01("notice_tabs")?;
        if tabs.contains("1ssue") || (tabs.contains("news") && tabs.contains("1nf0")) {
            return Ok(News);
        }
        let next = self.text01("next_box")?;
        if next.contains("next") {
            if self.text01("join_back_box")?.contains("c0nt1n") {
                return Ok(DailyBonus);
            }
            return Ok(ResultsScreen);
        }
        if next.contains("sk1p") {
            return Ok(NewDay);
        }
        if next.contains("c10se") {
            return Ok(News);
        }
        let nj = self.text01("no_join_available")?;
        if nj.contains("backup") {
            return Ok(NoJoinsFound);
        }
        if nj.contains("reached") {
            return Ok(BattleAlreadyEnded);
        }
        if has(&nj, "retry") {
            return Ok(NetworkError);
        }
        // "Returning" / "Retuming" (normalize_1_and_0 turns "rn" into "m")
        if nj.contains("retum") {
            self.new_day_popup = true;
            return Ok(NewDay);
        }
        if nj.contains("0ccurred") {
            return Ok(NetworkError);
        }
        if nj.contains("batt1es") {
            return Ok(NoMoreBattlesJoined);
        }
        if has(&nj, "tryaga1n") {
            return Ok(FailedToJoin);
        }
        if has(&self.text("crys_quest_team_select")?, "rysta") {
            return Ok(CrysTeamSelectScreen);
        }
        if self.text_bw("crys_diff")?.contains("xtra") {
            return Ok(CrysSelectScreen);
        }
        if self.text("crys_diff")?.contains("xtra") {
            return Ok(CrysSelectScreen);
        }
        // Upgrade Quests: the "Crystalis" card title; "Kioku" alone was sometimes read as "Koku"
        if has(&self.text_bw("crys_crystalis_title")?, "rysta") {
            return Ok(CrysTopMenuScreen);
        }
        let kioku = normalize_1_and_0(&self.text_bw("crys_kioku_tab")?);
        if kioku.contains("k10ku") || kioku.contains("k0ku") {
            return Ok(CrysTopMenuScreen);
        }
        if self.text01("crys_result_box")?.contains("tra1n1ng") {
            return Ok(CrysFarmFailedScreen);
        }
        // title screen ("Tap to Start"): its "Support" button
        if self.text01("title_support")?.contains("upp0rt") {
            return Ok(TitleScreen);
        }
        let mode = normalize_1_and_0(&self.play_mode_text()?);
        self.debug(format!("Upper current play mode {mode}"));
        if mode.contains('m') {
            return Ok(BattleOnSemi);
        }
        let v = self.colour("current_play_mode")?.v;
        self.debug(format!("Current play mode v={v:.2}"));
        if 0.3 < v && v < 0.6 && self.text01("current_play_mode")?.contains("aut") {
            return Ok(BattleOnManual);
        }
        // the hub, where v1's "Quests" read in crys_retry_box misses on phones (see regions.toml);
        // last, so the reads before it stay in v1's order
        // semi auto, when the play mode read above missed it: v1's threshold at 180 leaves only
        // bits of "SEMI" in a small window (1024x576: the letters peak at ~206 after the blur);
        // last, so the reads before it stay in v1's order
        let semi = self.play_mode_text_scaled()?;
        if semi.contains("sem") || semi.contains("em1") {
            return Ok(BattleOnSemi);
        }
        // the crys battle failed screen, when "FAILED" (above) didn't read
        let quest_list = self.text("crys_failed_quest_list")?;
        if quest_list.contains("quest") && quest_list.contains("back") {
            return Ok(CrysFailed);
        }
        // the Link Raid home screen with the Great Hunt button, when the normal one didn't read;
        // last, so the reads before it stay in v1's order
        if self.text01("great_hunt_box")?.contains("c1ear") {
            if let Some(state) = self.link_raid_home(true)? {
                return Ok(state);
            }
        }
        let hub = self.text("home_quests_box")?;
        if hub.contains("ques") && hub.contains("party") {
            return Ok(HomeScreen);
        }
        // the joined battles screen when its button didn't read the plain way (see join_button_bright)
        let jb = self.join_button_bright()?;
        if jb.contains("etreat") || jb.contains("ended") {
            return Ok(JoinedBattlesScreen);
        }
        Ok(NoAction)
    }

    // ---------------------------------------------------------------- v1 main() match

    /// v1 `main()`'s match: what to do on each screen.
    pub fn handle(&mut self, state: State) -> PResult<()> {
        use State::*;
        let g = self.s.general.clone();
        let c = self.s.crystalis.clone();
        match state {
            SaRetry => {
                self.sa_retry_count += 1;
                self.click_name("join_button")?;
            }
            SaExit => {
                let n = self.sa_retry_count;
                self.info(format!("Retried SA {n} times, exitting"));
                self.click_name("join_screen_button")?;
            }
            JoinedBattlesScreen => self.claim_battles()?,
            JoinScreen => self.start_join()?,
            RefillLp => {
                let left = if g.refill_lp { self.nrs("lp_refills_remaining")? } else { 0 };
                let used = LP_REFILLS_A_DAY.saturating_sub(left);
                if g.refill_lp && left != 0 && used < g.lp_refills {
                    self.info(format!("Refilling LP ({used} of {} rings used today)", g.lp_refills));
                    self.click_corner("host_back_box", Corner::TopLeft)?;
                } else if c.swap_to_crys_farm_after_link_raid {
                    self.info("Out of LP, swapping to crys farming");
                    self.swap_to_crys_farming(false)?;
                } else {
                    self.info("Out of LP, swapping to crys farming is disabled");
                    self.click_name("host_screen_button")?;
                }
            }
            CrysSelectScreen => self.click_name(c.element.button_region())?,
            CrysTopMenuScreen => self.click_name("crys_void_button")?,
            CrysFarmFailedScreen => self.click_name("host_screen_button")?,
            CrysTeamSelectScreen => {
                let team = self.r.crys_team.clone();
                self.select_team(&team, "crys_team_name", "crys_next_team")?;
                self.click_name("play_button")?;
            }
            CrysMultiTicketPopup => {
                self.click_name("upgrade_button")?;
                self.click_name("crys_multi_ticket_confirm")?;
            }
            TowerNextScreen => self.click_corner("join_button_box", Corner::TopLeft)?,
            RefillQp => self.refill_qp()?,
            HostScreen => {
                // When the daily bonus is available
                let h = self.colour("host_button_colour")?;
                self.debug(format!("Games until daily bonus h={:.2}, s={:.2}, v={:.2}", h.h, h.s, h.v));
                if 0.2 > h.s {
                    self.click_name("hosting_back_button")?;
                } else {
                    self.set_host_difficulty()?;
                    self.click_name("host_button")?;
                }
            }
            HomeScreenCanHost => {
                let b = if self.great_hunt { "host_screen_button_gh" } else { "host_screen_button" };
                self.click_name(b)?
            }
            BattleAlreadyEnded => {
                self.click_name("battle_already_ended_ok")?;
                self.join_with_strongest_team = false;
            }
            ConnectionIssue => self.click_name("battle_already_ended_ok")?,
            ItemValidity => self.click_name("item_validity_ok")?,
            ReturningToTitle => self.click_name("returning_to_title_ok")?,
            TitleScreen => self.click_name("title_tap_to_start")?,
            AssetDownload => self.click_name("asset_download_ok")?,
            BattleTimeExpired => self.click_name("battle_time_expired_ok")?,
            SeasonEnding => self.click_name("season_ending_ok")?,
            ResumeBattle => self.click_name("resume_battle_ok")?,
            HostSkipPrompt => self.click_name("play_button")?,
            HomeScreenCannotHost | HomeScreenWaitingForFirstGameToFinish => {
                let now = self.p.now_ms();
                let overdue = self.crys_to_lr_swap_ms.is_some_and(|t| now - t >= FORCE_CRYS_SWAP_AFTER_MS);
                if c.swap_to_crys_farm_after_link_raid && overdue {
                    self.info("It's been 6:00:00 since swapping to link raid, forcing a swap back to crys farming to not waste QP");
                    self.swap_to_crys_farming(true)?;
                } else {
                    let b = if self.great_hunt { "join_screen_button_gh" } else { "join_screen_button" };
                    self.click_name(b)?;
                }
            }
            ClaimHostResults => {
                let b = if self.great_hunt { "ongoing_hosts_box_gh" } else { "ongoing_hosts_box" };
                self.click_box(b)?
            }
            BattleOnManual => {
                if g.automatically_turn_on_auto {
                    self.click_box("current_play_mode")?;
                    self.wait(1.0)?;
                    self.click_box("current_play_mode")?;
                }
            }
            BattleOnSemi => {
                if g.automatically_turn_on_auto {
                    self.click_box("current_play_mode")?;
                }
            }
            PlayJoinScreen => {
                self.info("Joining a game...");
                self.start_play(false)?;
            }
            FollowScreen => self.click_box("can_host_box")?,
            PlayHostScreen => {
                self.info("Hosting a game...");
                self.start_play(true)?;
            }
            // a chore screen the player opened (Player Match, Missions, Gift Box): do it there
            NoAction if self.chore_screen()? => {}
            NoAction => self.wait(5.0)?,
            CrysFailed => self.click_name("host_screen_button")?,
            ResultsScreen | CrysResultsScreen => {
                if c.document_gold_drops {
                    // Allow crys animation to play out
                    self.wait(6.0)?;
                    if self.has_gold_crys_drop()? {
                        self.screenshot("gold_drops", None)?;
                    }
                }
                if state == CrysResultsScreen {
                    // "Result" is read while the last page's Back | Retry are still fading in:
                    // join_back_box's corners are on Back, which ended a Multi-Play run of skip
                    // tickets (2026-12-28). A tap on the kioku instead turns the page and hits no
                    // button.
                    self.click_name("crys_result_tap")?;
                } else {
                    self.click_corner("join_back_box", Corner::BottomRight)?;
                    self.click_corner("join_back_box", Corner::TopLeft)?;
                }
            }
            CrysRetryScreen => {
                self.click_corner("crys_retry_box", Corner::TopLeft)?;
                self.wait(1.0)?;
            }
            NoMoreBattlesJoined => self.click_name("join_battles_tab")?,
            JoinBackScreen | MultiBackScreen => {
                self.click_box("join_back_box")?;
                self.wait(2.0)?;
            }
            HostBackScreen => self.click_box("host_back_box")?,
            Continue => {
                let r = self.rect("reward_orb_box");
                let m = self.mean(r)?;
                self.orb_colour = if 0.3 < m.r && m.r < 0.4 && 0.5 < m.g && m.g < 0.6 && 0.55 < m.b && m.b < 0.65 {
                    "B"
                } else if 0.65 < m.r && m.r < 0.75 && 0.35 < m.g && m.g < 0.45 && 0.6 < m.b && m.b < 0.7 {
                    "P"
                } else if 0.65 < m.r && m.r < 0.75 && 0.55 < m.g && m.g < 0.65 && 0.35 < m.b && m.b < 0.45 {
                    "G"
                } else {
                    "U"
                };
                if g.debug_mode {
                    self.screenshot("continue", None)?;
                }
                self.click_corner("join_back_box", Corner::TopLeft)?;
            }
            CurrentlyHostingScreen => self.click_name("hosting_back_button")?,
            TopJoinIsFull => {
                self.refresh_count += 1;
                if self.refresh_count == 5 {
                    self.refresh_count = 0;
                    self.info("Was unable to join, refreshing");
                    self.click_name("refresh_button")?;
                }
                self.scroll(3)?;
                self.click_name("scroll_location")?;
                self.join_with_strongest_team = false;
            }
            NoJoinsFound => self.refresh_join()?,
            NetworkError => self.click_name("play_button")?,
            FailedToJoin => self.click_name("battle_already_ended_ok")?,
            NewDay => {
                if g.continue_past_new_day {
                    // battle_already_ended_ok (y 0.77) is just under the "Returning to the
                    // Lighthouse" popup's OK; the other new-day screen ("Skip") keeps it
                    let b = if std::mem::take(&mut self.new_day_popup) { "new_day_ok" } else { "battle_already_ended_ok" };
                    self.click_name(b)?;
                } else {
                    self.wait(30.0)?;
                }
            }
            News => self.click_name("news_close")?,
            HomeScreen if self.chores_due || self.chores_dot()? => self.daily_chores()?,
            HomeScreen => {
                self.click_name("quests_button")?;
                self.wait(0.5)?;
                self.click_name("raid_button")?;
            }
            DailyBonusCounter => {
                let host_diff = self.nrs("reward_orb_box")?;
                let orb = self.orb_colour;
                self.debug(format!("Daily bonus counter {orb}_{host_diff}"));
                if g.debug_mode {
                    self.screenshot("daily_counter", None)?;
                }
                self.click_corner("join_back_box", Corner::TopLeft)?;
            }
            ExScreen => {
                if c.document_ex_drops {
                    self.screenshot("ex_drops", None)?;
                }
                self.click_corner("join_back_box", Corner::TopLeft)?;
            }
            DailyBonus => {
                self.note_reset();
                if g.document_daily_reward {
                    self.wait(6.0)?;
                    self.screenshot("daily_reward", Some("daily_reward_pic_box"))?;
                }
                self.click_corner("join_back_box", Corner::TopLeft)?;
            }
        }
        Ok(())
    }

    /// v1 `main()` `case CurrentState.REFILL_QP`.
    fn refill_qp(&mut self) -> PResult<()> {
        let c = self.s.crystalis.clone();
        let left = if c.refill_qp { self.nrs("qp_refills_remaining")? } else { 0 };
        let used = QP_REFILLS_A_DAY.saturating_sub(left);
        // with no Magical Cubes left the same OK spends 50 Magica Stones: never that
        let cubes = if c.refill_qp && left != 0 && used < c.qp_refills { self.nrs("qp_cubes_owned")? } else { 1 };
        if cubes == 0 {
            self.info("No Magical Cubes left to refill QP (it would use Magica Stones)");
        }
        if c.refill_qp && left != 0 && used < c.qp_refills && cubes > 0 {
            self.info(format!("Refilling QP ({used} of {} cubes used today)", c.qp_refills));
            return self.click_corner("host_back_box", Corner::TopLeft);
        }
        self.info("Out of QP");
        self.click_name("host_screen_button")?; // Exit the modal
        self.wait(0.5)?;
        if has(&self.text("crys_quest_team_select")?, "rysta") {
            // Is top level
        } else {
            self.wait(0.5)?;
            self.click_name("play_button")?;
            self.wait(10.0)?;
            self.click_name("crys_dark_button")?; // Open team select
            self.wait(2.0)?;
        }
        if c.document_crys_when_out_of_qp {
            self.click_name("crys_dark_button")?; // Assign
            self.wait(10.0)?;
            self.click_name("crys_rightmost_button")?;
            self.wait(5.0)?;
            self.info("Running Crys Reader before swapping...");
            let name = format!("crys_export/{}", stamp(self.p.now_ms()));
            if let Err(e) = self.p.run_crys_reader(&c.crys_reader_exe_name, &name) {
                self.log(
                    LogLevel::Error,
                    format!("Could not run the crys reader ({e})"),
                );
            }
            self.frame = None;
        }
        self.click_name("menu_button")?;
        self.wait(0.5)?;
        self.click_name("menu_button")?;
        self.wait(5.0)?;
        self.click_name("quests_button")?;
        self.wait(0.5)?;
        if c.swap_to_link_raid_after_crys_farm {
            self.info("Swapping to link raid");
            self.click_name("raid_button")?;
            self.crys_to_lr_swap_ms = Some(self.p.now_ms());
        } else {
            self.info("Swapping to link raid is disabled");
            self.click_name("upgrade_button")?;
        }
        Ok(())
    }

    /// Debug mode: the full screenshot a screen was recognised on, one file per screen and
    /// resolution: `debug/steps/<w>x<h>/<STATE>.png` (PC: next to the exe; Android:
    /// Pictures/LinkRaid/debug/steps). Saved the first time a run sees the screen, replacing the
    /// previous run's, so it never grows past one image per screen per resolution. The same names
    /// on PC and phone, to compare them side by side. `NO_ACTION.png` is the latest screen it got
    /// stuck on ([`STUCK_TICKS`] unrecognised ticks in a row; loading screens pass quicker).
    fn save_step(&mut self, state: State) -> PResult<()> {
        let tag = format!("debug/steps/{}x{}/{}.png", self.layout.width, self.layout.height, state_name(state));
        match self.screenshot(&tag, None) {
            Err(PlatformError::Stopped) => Err(PlatformError::Stopped),
            Err(e) => {
                self.log(LogLevel::Warn, format!("Could not save the step screenshot ({e})"));
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }

    /// v1 `main()`: tick once a second, re-read the screen size every 10 ticks, act on the screen.
    /// Runs until stopped. Errors inside a tick are logged and the loop goes on (v1 `except`).
    pub fn run(&mut self) -> PResult<()> {
        let r = self.r.clone();
        self.info(format!("starting with config: levels {:?}, host {}, teams {:?}", r.levels_to_find, r.host_diff, r.teams));
        let (f, h, cm) = (self.lists.friends.len(), self.lists.hates.len(), self.lists.community.len());
        let g = self.s.general.clone();
        self.info(format!(
            "Considering {} friends, {} hates and {} community members",
            if g.join_friends { f.to_string() } else { "no".into() },
            if g.ignore_hates { h.to_string() } else { "no".into() },
            if g.join_community { cm.to_string() } else { "no".into() },
        ));
        let v = self.version.clone();
        self.debug(format!("Current version {v}, kill team {}", r.kill_team));
        let mut i: u64 = 0;
        // debug: screens already saved this run, and how many ticks in a row nothing matched
        // (see `save_step`)
        let mut saved: std::collections::HashSet<State> = Default::default();
        let mut unmatched = 0u32;
        loop {
            self.wait(1.0)?;
            if i % 10 == 0 {
                // a boss change stops the bot (v1 waited for Enter, then raised)
                self.setup(i == 0)?;
            }
            i += 1;
            // v1 wraps the whole tick in `except Exception: logger.exception(...)`: a bug on one
            // odd screen is logged and the next tick goes on. Same here, panics included.
            let mut boss_stop = false;
            let tick = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> PResult<()> {
                let state = self.current_state()?;
                self.info(format!("Current State: {}", state_name(state)));
                if self.boss_changed && is_link_raid_screen(state) {
                    boss_stop = true;
                    return Ok(());
                }
                unmatched = if state == State::NoAction { unmatched + 1 } else { 0 };
                if self.s.general.debug_mode {
                    // NO_ACTION: the screen it got stuck on (3 ticks in a row, so not a loading
                    // screen), replaced every time it gets stuck again; others: once per run
                    let save = if state == State::NoAction { unmatched == STUCK_TICKS } else { saved.insert(state) };
                    if save {
                        self.save_step(state)?;
                    }
                }
                self.handle(state)
            }));
            if boss_stop {
                return Err(PlatformError::Other(
                    "IMPORTANT: Boss has changed. Redo your teams and restart the application".into(),
                ));
            }
            match tick {
                Ok(Ok(())) => {}
                Ok(Err(PlatformError::Stopped)) => return Err(PlatformError::Stopped),
                Ok(Err(e)) => self.log(LogLevel::Error, format!("Error in main loop: {e:?}")),
                Err(panic) => {
                    let msg = panic
                        .downcast_ref::<String>()
                        .cloned()
                        .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                        .unwrap_or_else(|| "unknown".into());
                    self.frame = None;
                    self.log(LogLevel::Error, format!("Error in main loop (bug): {msg}"));
                }
            }
        }
    }
}

/// `t.contains(word)`, also accepting a "y" in `word` read as "v" or "u": Windows OCR reads this
/// font's small "y" that way on phones ("Partv", "partu", "Plavable"). Every check with a "y"
/// goes through here, on PC and phone alike.
/// The level in the host screen's "Lvl. 4" label as read (`lvl4`; "Lvl." can come out as
/// "1v1"/"ivl"): the digits after it, with i/l -> 1 and o -> 0 among them. None if no number.
pub fn level_after_lvl(t: &str) -> Option<u8> {
    let t = t.to_lowercase();
    let at = ["lvl", "1v1", "ivl", "lvi", "lv1"].iter().filter_map(|p| t.find(p).map(|i| i + p.len())).min()?;
    let digits: String = normalize_1_and_0(&t[at..]).chars().filter(|c| c.is_ascii_digit()).collect();
    digits.parse().ok().filter(|l| (1..=99).contains(l))
}

/// "Playable 6/6" as read (`p1ayab1e66`: the slash is dropped, i/l -> 1, o -> 0): (left, max).
/// The max is the shortest digit tail that leaves a count no bigger than it, longest first
/// ("010" = 0/10, "1010" = 10/10, "66" = 6/6, "56" = 5/6). None when there are no digits.
pub fn playable_counts(t: &str) -> Option<(u32, u32)> {
    let digits: String = t.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
    // "p1ayab1e": the 1s inside the word aren't part of the number
    let digits = digits.as_str();
    for max_len in [2usize, 1] {
        if digits.len() <= max_len {
            continue;
        }
        let (left, max) = digits.split_at(digits.len() - max_len);
        let (Ok(left), Ok(max)) = (left.parse::<u32>(), max.parse::<u32>()) else { continue };
        if max > 0 && left <= max && !(max_len == 2 && max < 10) {
            return Some((left, max));
        }
    }
    None
}

pub fn has(t: &str, word: &str) -> bool {
    t.contains(word) || (word.contains('y') && ["v", "u"].iter().any(|c| t.contains(&word.replace('y', c))))
}

/// v1 state names (`CurrentState.X.name`), for logs.
/// Screens where the boss matters: hosting or joining picks teams for it. After a boss change
/// the bot stops on these and keeps going everywhere else (crystalis, results, popups).
pub fn is_link_raid_screen(s: State) -> bool {
    use State::*;
    matches!(
        s,
        HomeScreenCanHost
            | HomeScreenCannotHost
            | HomeScreenWaitingForFirstGameToFinish
            | HostScreen
            | ExScreen
            | CurrentlyHostingScreen
            | JoinScreen
            | TopJoinIsFull
            | NoJoinsFound
            | PlayHostScreen
            | PlayJoinScreen
    )
}

/// Digit confidence a full-lobby "10" needs (see `current_state`).
/// Digit score for the battle header's level digits (real ones 0.85+, letter edges ~0.6).
const DIFF_DIGIT_MIN_SCORE: f32 = 0.75;

/// Digit score for the join level's digits (real ones 0.87+, the "." and box edge under 0.65).
const JOIN_LVL_MIN_SCORE: f32 = 0.8;

/// Digit score for the joined battles count (real digits 0.88+, the "/" as 6 at 0.55).
const JOINED_MIN_SCORE: f32 = 0.75;

const FULL_LOBBY_MIN_SCORE: f32 = 0.75;

pub fn state_name(s: State) -> &'static str {
    use State::*;
    match s {
        JoinScreen => "JOIN_SCREEN",
        NoJoinsFound => "NO_JOINS_FOUND",
        TopJoinIsFull => "TOP_JOIN_IS_FULL",
        NetworkError => "NETWORK_ERROR",
        NewDay => "NEW_DAY",
        News => "NEWS",
        HomeScreen => "HOME_SCREEN",
        FailedToJoin => "FAILED_TO_JOIN",
        JoinedBattlesScreen => "JOINED_BATTLES_SCREEN",
        SaRetry => "SA_RETRY",
        SaExit => "SA_EXIT",
        HostScreen => "HOST_SCREEN",
        HomeScreenCanHost => "HOME_SCREEN_CAN_HOST",
        HomeScreenCannotHost => "HOME_SCREEN_CANNOT_HOST",
        HomeScreenWaitingForFirstGameToFinish => "HOME_SCREEN_WAITING_FOR_FIRST_GAME_TO_FINISH",
        NoAction => "NO_ACTION",
        ResultsScreen => "RESULTS_SCREEN",
        CrysResultsScreen => "CRYS_RESULTS_SCREEN",
        NoMoreBattlesJoined => "NO_MORE_BATTLES_JOINED",
        CrysRetryScreen => "CRYS_RETRY_SCREEN",
        CrysFailed => "CRYS_FAILED",
        JoinBackScreen => "JOIN_BACK_SCREEN",
        MultiBackScreen => "MULTI_BACK_SCREEN",
        HostBackScreen => "HOST_BACK_SCREEN",
        FollowScreen => "FOLLOW_SCREEN",
        PlayJoinScreen => "PLAY_JOIN_SCREEN",
        PlayHostScreen => "PLAY_HOST_SCREEN",
        CrysSelectScreen => "CRYS_SELECT_SCREEN",
        CrysTopMenuScreen => "CRYS_TOP_MENU_SCREEN",
        CrysMultiTicketPopup => "CRYS_MULTI_TICKET_POPUP",
        CrysTeamSelectScreen => "CRYS_TEAM_SELECT_SCREEN",
        CrysFarmFailedScreen => "CRYS_FARM_FAILED_SCREEN",
        RefillLp => "REFILL_LP",
        RefillQp => "REFILL_QP",
        DailyBonusCounter => "DAILY_BONUS_COUNTER",
        DailyBonus => "DAILY_BONUS",
        BattleAlreadyEnded => "BATTLE_ALREADY_ENDED",
        ItemValidity => "ITEM_VALIDITY",
        ReturningToTitle => "RETURNING_TO_TITLE",
        TitleScreen => "TITLE_SCREEN",
        AssetDownload => "ASSET_DOWNLOAD",
        BattleTimeExpired => "BATTLE_TIME_EXPIRED",
        SeasonEnding => "SEASON_ENDING",
        ResumeBattle => "RESUME_BATTLE",
        ConnectionIssue => "CONNECTION_ISSUE",
        HostSkipPrompt => "HOST_SKIP_PROMPT",
        ClaimHostResults => "CLAIM_HOST_RESULTS",
        CurrentlyHostingScreen => "CURRENTLY_HOSTING_SCREEN",
        ExScreen => "EX_SCREEN",
        TowerNextScreen => "TOWER_NEXT_SCREEN",
        BattleOnManual => "BATTLE_ON_MANUAL",
        BattleOnSemi => "BATTLE_ON_SEMI",
        Continue => "CONTINUE",
    }
}

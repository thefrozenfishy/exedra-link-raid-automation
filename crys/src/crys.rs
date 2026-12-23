//! Crys reader (v1 `exedra-crys-reader/crys_reader.py`), ported onto [`Platform`].
//!
//! Same flow, same regions, same OCR pre-processing and voting. Differences:
//! - crops are rescaled to 576p before processing (see [`crate::imgops::crop_v1`]);
//! - the captured frame is reused until the next tap / scroll / sleep;
//! - scrolling is an [`Action::Scroll`] (wheel on PC, slow swipe on a phone).

use crate::imgops::{self, Component};
use crate::layout::{Layout, PxRect};
use crate::platform::{Action, LogLevel, OcrMode, OcrRequest, PResult, Platform, PlatformError};
use crate::regions::Regions;
use crate::vision::Frame;
use image::imageops::FilterType;
use image::GrayImage;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

const BUNDLED_NAMES: &str = include_str!("../data/names.json");

/// The Exedra Toolbox page that imports a reading.
pub const TOOLBOX_CRYS_URL: &str = "https://thefrozenfishy.github.io/exedra-dmg-calc/#/character-crys";

/// "Send to Toolbox": the character-crys page with the reading packed into the link, as
/// `?crys=<base64url(raw deflate(json))>` after the `#` (that part never reaches a server). The
/// Toolbox's CrysDataImport unpacks it into its usual import dialog. Android builds the same
/// link in Kotlin (`Store.toolboxLink`).
pub fn toolbox_link(json: &str) -> String {
    let packed = miniz_oxide::deflate::compress_to_vec(json.as_bytes(), 9);
    format!("{TOOLBOX_CRYS_URL}?crys={}", base64url(&packed))
}

/// Base64 with the URL alphabet (`-`, `_`), no padding.
pub fn base64url(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len() * 4 / 3 + 3);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..c.len() + 1 {
            out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

pub const STYLE_URL: &str =
    "https://raw.githubusercontent.com/thefrozenfishy/exedra-dmg-calc/refs/heads/main/src/assets/base_data/getStyleMstList.json";
pub const ABILITY_URL: &str =
    "https://raw.githubusercontent.com/thefrozenfishy/exedra-dmg-calc/refs/heads/main/src/assets/base_data/getSelectionAbilityMstList.json";

/// Names the OCR output is matched against.
#[derive(Clone, Debug)]
pub struct CrysNames {
    pub styles: Vec<String>,
    pub crys: Vec<String>,
    pub subcrys: Vec<String>,
}

fn mst_list(v: Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a,
        // the old bundled files: {"payload": {"mstList": [...]}}
        Value::Object(mut o) => match o.remove("payload") {
            Some(Value::Object(mut p)) => match p.remove("mstList") {
                Some(Value::Array(a)) => a,
                _ => vec![],
            },
            _ => vec![],
        },
        _ => vec![],
    }
}

fn sort_by_len_desc(set: BTreeSet<String>) -> Vec<String> {
    let mut v: Vec<String> = set.into_iter().collect();
    v.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()).then(a.cmp(b)));
    v
}

impl CrysNames {
    /// From the two master lists (styles, selection abilities), as published in exedra-dmg-calc.
    pub fn from_master_lists(style_json: &str, ability_json: &str) -> Result<Self, String> {
        let styles: Value = serde_json::from_str(style_json).map_err(|e| e.to_string())?;
        let abil: Value = serde_json::from_str(ability_json).map_err(|e| e.to_string())?;
        Ok(Self::from_values(mst_list(styles), mst_list(abil)))
    }

    fn from_values(styles: Vec<Value>, abil: Vec<Value>) -> Self {
        let num = |v: &Value, k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0);
        let name = |v: &Value| v.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        // v1: [s.name for s if styleMstId > 10000], sorted by length desc (duplicates kept)
        let mut st: Vec<String> = styles.iter().filter(|s| num(s, "styleMstId") > 10_000).map(name).collect();
        st.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()));
        let crys = abil.iter().filter(|a| num(a, "selectionAbilityType") == 1 && num(a, "rarity") > 2).map(name).collect();
        let sub = abil.iter().filter(|a| num(a, "selectionAbilityType") == 2).map(name).collect();
        CrysNames { styles: st, crys: sort_by_len_desc(crys), subcrys: sort_by_len_desc(sub) }
    }

    /// Offline copy (exedra-dmg-calc base_data, trimmed).
    pub fn bundled() -> Self {
        let v: Value = serde_json::from_str(BUNDLED_NAMES).expect("bundled names.json");
        let take = |k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
        Self::from_values(take("styles"), take("abilities"))
    }
}

/// v1 `fuzzy_match`: substring hit on the lowercased text, else difflib
/// `get_close_matches(text, names, n=1, cutoff=0.65)`.
///
/// v1's `normalize` was `re.sub(r"\\s+", "", t).lower()`, which only removes a literal
/// backslash-s, so in practice it just lowercases; kept as is.
/// OCR clean-up for stat lines: drops the leading bullet (✦ often reads as "+", "*", "•") and
/// fixes the number after a "+" ("ATK +1O" / "ATK + IO" -> "ATK +10") or "by " ("by l%." ->
/// "by 1%."). Windows OCR misreads short lines like "ATK +10" that way, and a wrong digit ties
/// with other "ATK +N" names.
pub fn clean_stat_text(text: &str) -> String {
    let t = text.trim().trim_start_matches(|c: char| " +*•·◆◇✦✧-.,'`".contains(c)).trim();
    let mut out = String::with_capacity(t.len());
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        // the number after "by " too: "...debuff hit rate by l%." tied 1% and 8% and took 8%
        // (Aqua Tempest's EX crys, 2026-12-23)
        // ("Governed by Strength" stays: only a run that ends in "%" or "." is a number)
        let after_by = c == ' ' && out.to_lowercase().ends_with(" by ") && {
            let rest: String = chars.clone().collect();
            let run = rest.chars().take_while(|d| d.is_ascii_digit() || "OoDQIl|i!SsBZz".contains(*d)).count();
            run > 0 && rest.chars().nth(run).is_some_and(|d| d == '%' || d == '.')
        };
        if c == '+' || after_by {
            while c == '+' && chars.peek() == Some(&' ') {
                chars.next();
            }
            // digits (and look-alikes) right after the plus
            while let Some(&d) = chars.peek() {
                let fixed = match d {
                    '0'..='9' => d,
                    'O' | 'o' | 'D' | 'Q' => '0',
                    'I' | 'l' | '|' | 'i' | '!' => '1',
                    'S' | 's' => '5',
                    'B' => '8',
                    'Z' | 'z' => '2',
                    _ => break,
                };
                out.push(fixed);
                chars.next();
            }
        }
    }
    out
}

/// The game cuts long sub-stat texts to fit their box: "...amount by 3. …" / "...amount by 2…".
/// [MEASURED PC 2026-11-29] the text keeps as many characters as fit, then "…". A visible "."
/// after the number means a decimal follows ("3." -> 3.5%); no "." means the next character was
/// the wider "%" ("2…" -> 2%), since a "." would have fit. The UI scales uniformly, so the cut is
/// the same on every screen. Returns the matching name and how many characters matched.
pub fn match_truncated(text: &str, names: &[String]) -> Option<(String, f64)> {
    let t = clean_stat_text(text);
    let ell = |c: char| "—–-…".contains(c);
    let trimmed = t.trim_end();
    // the ellipsis: a dash-like glyph, or 3+ dots
    let (body, decimal) = if trimmed.ends_with(ell) {
        let b = trimmed.trim_end_matches(|c: char| ell(c) || c == ' ');
        match b.strip_suffix('.') {
            Some(b2) => (b2.trim_end_matches('.'), true),
            None => (b, false),
        }
    } else if trimmed.ends_with("...") {
        let dots = trimmed.chars().rev().take_while(|&c| c == '.' || c == ' ').filter(|&c| c == '.').count();
        (trimmed.trim_end_matches(|c: char| c == '.' || c == ' '), dots >= 4)
    } else {
        return None;
    };
    let digits: String = body.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
    if digits.is_empty() {
        return None;
    }
    let stem: String = body[..body.len() - digits.len()].chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
    let mut best: Option<(String, f64)> = None;
    for n in names {
        // "<stem><int>[.<frac>]%." 
        let Some(i) = n.find(|c: char| c.is_ascii_digit()) else { continue };
        let (nstem, num) = n.split_at(i);
        let int: String = num.chars().take_while(|c| c.is_ascii_digit()).collect();
        let has_dec = num[int.len()..].starts_with('.') && num[int.len() + 1..].starts_with(|c: char| c.is_ascii_digit());
        if int != digits || has_dec != decimal {
            continue;
        }
        let nstem: String = nstem.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
        let r = sequence_ratio(&stem, &nstem);
        let m = r * (stem.chars().count() + nstem.chars().count()) as f64 / 2.0;
        // equal match (same stat, e.g. "by 1. …" = 1.2% or 1.5%): the highest value, so the
        // result is at least consistent
        let better = match &best {
            None => true,
            Some((bn, bm)) => m > *bm + 1e-9 || ((m - *bm).abs() <= 1e-9 && stat_value(n) > stat_value(bn)),
        };
        if r >= 0.6 && better {
            best = Some((n.clone(), m));
        }
    }
    best
}

/// The number in a stat name ("...by 1.5%." -> 1.5).
fn stat_value(n: &str) -> f64 {
    let s: String = n.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    s.trim_end_matches('.').parse().unwrap_or(0.0)
}

/// A cut-off text that fits more than one name (e.g. "by 1. …" = 1.2% or 1.5%).
/// [UNCERTAIN] which one the game shows can't be told from the visible text;
/// [`match_truncated`] then takes the highest.
pub fn truncation_ambiguous(text: &str, names: &[String]) -> bool {
    let Some((best, _)) = match_truncated(text, names) else { return false };
    let key = |n: &str| {
        let i = n.find(|c: char| c.is_ascii_digit()).unwrap_or(n.len());
        let int: String = n[i..].chars().take_while(|c| c.is_ascii_digit()).collect();
        let rest = &n[i + int.len()..];
        let dec = rest.starts_with('.') && rest[1..].starts_with(|c: char| c.is_ascii_digit());
        (n[..i].to_string(), int, dec)
    };
    let k = key(&best);
    names.iter().filter(|n| key(n) == k).count() > 1
}

/// Did the game cut this text off ("…", "—", "..." at the end, after OCR clean-up)?
pub fn looks_cut_off(text: &str) -> bool {
    let t = clean_stat_text(text);
    let t = t.trim_end();
    t.ends_with(|c: char| "—–-…".contains(c)) || t.ends_with("...")
}

/// [`fuzzy_match`] plus how many characters matched (to pick the better of several OCR reads).
pub fn fuzzy_match_scored(text: &str, names: &[String]) -> Option<(String, f64)> {
    if let Some(r) = match_truncated(text, names) {
        return Some(r);
    }
    let name = fuzzy_match(text, names)?;
    let t = clean_stat_text(text);
    let r = sequence_ratio(&t, &name);
    Some((name.clone(), r.max(if t.to_lowercase().contains(&name.to_lowercase()) { 1.0 } else { 0.0 }) * (t.chars().count() + name.chars().count()) as f64 / 2.0))
}

/// The best name over several OCR reads of the same box (most matched characters).
pub fn best_match(texts: &[String], names: &[String]) -> Option<String> {
    texts
        .iter()
        .filter_map(|t| fuzzy_match_scored(t, names))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(n, _)| n)
}

pub fn fuzzy_match(text: &str, names: &[String]) -> Option<String> {
    let text = &clean_stat_text(text);
    let norm = text.to_lowercase();
    // an exact name (after clean-up) wins outright: "ATK +10" must not lose to "ATK +12"
    if let Some(n) = names.iter().find(|n| n.to_lowercase() == norm) {
        return Some(n.clone());
    }
    for n in names {
        if norm.contains(&n.to_lowercase()) {
            return Some(n.clone());
        }
    }
    // nlargest on (score, name): highest score, ties -> greatest name.
    let mut best: Option<(f64, &String)> = None;
    for n in names {
        let r = sequence_ratio(text, n);
        if r >= 0.65 && best.map_or(true, |(bs, bn)| r > bs || (r == bs && n > bn)) {
            best = Some((r, n));
        }
    }
    best.map(|(_, n)| n.clone())
}

/// Stock detail panel geometry, relative to a crys section's "Boost Effect" label.
/// [MEASURED 2026-11-28] identical on 2340x1080 phone (both panel states) and 1024x576 PC:
/// sub-stat box rows 68 and 130 ref px below the label's centre, boxes ~52 ref px tall,
/// two columns (fractions of the 16:9 width, right-anchored).
const SUB_ROW_DY: [f32; 2] = [68.0, 130.0];
const SUB_HALF_H: f32 = 26.0;
const SUB_COL_X: [[f32; 2]; 2] = [[0.537, 0.744], [0.754, 0.961]];
/// v1 sub-stat order: c0 = left/row 1, c1 = right/row 1, c2 = left/row 2.
const SUB_BOXES: [(usize, usize); 3] = [(0, 0), (1, 0), (0, 1)];
/// Bottom of the panel's visible area (fraction of the height).
const PANEL_VIEW_BOTTOM: f32 = 0.86;

/// Which crys of the Stock detail panel to read.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Section {
    /// The selected slot's crys (or the clicked one when the slot is empty).
    Top,
    /// The crys clicked in the grid, shown below the slot's crys.
    Bottom,
}

#[derive(Debug)]
enum PanelRead {
    /// Crys name, sub-stats, and which of them were guesses (cut-off text, [`looks_cut_off`]).
    Found(String, Vec<String>, Vec<usize>),
    /// "Select a Crystalis ability.": the clicked crys is the one in the slot.
    Same,
    /// Not (fully) on screen, or no line OCR available.
    NotVisible,
}

/// Minimum template score for a glyph to count as a digit after a text label.
/// [MEASURED] digits score 0.84-0.96 on PC and phone captures, the "Lvl." letters below 0.65.
const TRAILING_MIN_SCORE: f32 = 0.75;


#[derive(Clone, Debug)]
pub struct CrysOptions {
    pub skip_crys: bool,
    pub sleep_multiplier: f32,
    pub version: String,
    /// Debug: dump every pre-processed OCR image through `save_screenshot`.
    pub debug: bool,
}

impl Default for CrysOptions {
    fn default() -> Self {
        CrysOptions { skip_crys: false, sleep_multiplier: 1.0, version: "v2".into(), debug: false }
    }
}

pub struct CrysReader<'a, P: Platform> {
    p: &'a mut P,
    layout: Layout,
    regions: Regions,
    names: CrysNames,
    opts: CrysOptions,
    frame: Option<Frame>,
    /// The output file: kioku -> {crys -> [subcrys], "meta": {...}}
    pub result: Map<String, Value>,
    seen_this_run: BTreeSet<String>,
    /// This kioku's sub-stats that were cut off in the game and filled in: crys -> [slot index].
    /// Written to `meta.guessed`, so the Toolbox can keep what it already has for those.
    guessed: Map<String, Value>,
    save: Box<dyn FnMut(&Map<String, Value>) + 'a>,
    /// How far a grid page moved, last time it was measured for sure (scroll speed varies)
    page_px: Option<f32>,
}

impl<'a, P: Platform> CrysReader<'a, P> {
    pub fn new(
        p: &'a mut P,
        regions: Regions,
        names: CrysNames,
        opts: CrysOptions,
        existing: Map<String, Value>,
        save: impl FnMut(&Map<String, Value>) + 'a,
    ) -> PResult<Self> {
        let layout = p.layout()?;
        Ok(CrysReader {
            p,
            layout,
            regions,
            names,
            opts,
            frame: None,
            result: existing,
            seen_this_run: BTreeSet::new(),
            guessed: Map::new(),
            save: Box::new(save),
            page_px: None,
        })
    }

    // ---------- platform helpers ----------

    fn log(&mut self, level: LogLevel, msg: String) {
        self.p.log(level, &msg);
    }

    fn sleep(&mut self, secs: f32) -> PResult<()> {
        self.frame = None;
        self.p.sleep((secs * self.opts.sleep_multiplier * 1000.0) as u64)
    }

    fn frame(&mut self) -> PResult<&Frame> {
        if self.frame.is_none() {
            self.frame = Some(self.p.capture()?);
        }
        Ok(self.frame.as_ref().unwrap())
    }

    fn rect(&self, name: &str) -> PxRect {
        self.regions.rect(&self.layout, name).unwrap_or_else(|e| panic!("unknown crys region {}", e.0))
    }

    fn point(&self, name: &str) -> (f32, f32) {
        self.rect(name).center()
    }

    /// v1 `click_name`: CLICK_DELAY before every click.
    fn click_name(&mut self, name: &str) -> PResult<()> {
        let (x, y) = self.point(name);
        self.click_at(name, x, y)
    }

    fn click_at(&mut self, label: &str, x: f32, y: f32) -> PResult<()> {
        let before = self.thumb("right_panel")?;
        self.tap(label, x, y)?;
        self.settle("right_panel", Some(before), 800, 300, 3000).map(|_| ())
    }

    fn tap(&mut self, label: &str, x: f32, y: f32) -> PResult<()> {
        self.p.log(LogLevel::Debug, &format!("click {label} ({x:.0},{y:.0})"));
        self.p.act(Action::Tap { x, y })?;
        self.frame = None;
        Ok(())
    }

    /// Click something that switches screens: wait until the right panel has changed and then
    /// stopped changing.
    fn transition(&mut self, name: &str, change_ms: u64) -> PResult<()> {
        let before = self.thumb("right_panel")?;
        let (x, y) = self.point(name);
        self.tap(name, x, y)?;
        self.settle("right_panel", Some(before), change_ms, 500, change_ms + 3000).map(|_| ())
    }

    /// 32x18 grey thumbnail of a region of the current frame (area average).
    fn thumb(&mut self, region: &str) -> PResult<Vec<f32>> {
        let r = self.rect(region);
        let f = self.frame()?;
        let (x0, y0, x1, y1) = r.clamp_px(f.width, f.height);
        let (tw, th) = (32u32, 18u32);
        let mut out = vec![0f32; (tw * th) as usize];
        let mut n = vec![0u32; (tw * th) as usize];
        for y in y0..y1 {
            let ty = ((y - y0) * th / (y1 - y0).max(1)).min(th - 1);
            for x in (x0..x1).step_by(2) {
                let tx = ((x - x0) * tw / (x1 - x0).max(1)).min(tw - 1);
                let p = f.pixel(x, y);
                let i = (ty * tw + tx) as usize;
                out[i] += 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
                n[i] += 1;
            }
        }
        for (o, c) in out.iter_mut().zip(n) {
            *o /= c.max(1) as f32;
        }
        Ok(out)
    }

    /// Wait for the screen after an action.
    ///
    /// With `before` (the region just before the action): first wait up to `change_ms` for the
    /// region to start changing (animations can start late); if it never does, the action had no
    /// visible effect and we only wait out `min_ms`. Then wait until three consecutive captures are
    /// the same (mean thumbnail difference < 1.0 grey levels), at least `min_ms` after the action.
    /// Gives up after `max_ms` and carries on with whatever is shown, like v1 after its sleep.
    /// All times scale with `sleep_multiplier` (`--sleep 2` = twice as patient).
    /// Returns whether the region ended up different from `before` (an overscroll that springs
    /// back to where it was counts as not moved).
    fn settle(&mut self, region: &str, before: Option<Vec<f32>>, change_ms: u64, min_ms: u64, max_ms: u64) -> PResult<bool> {
        let mean_diff = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32;
        let mult = self.opts.sleep_multiplier.max(0.1);
        let ms = |v: u64| (v as f32 * mult) as i64;
        let (change_ms, min_ms, max_ms) = (ms(change_ms), ms(min_ms), ms(max_ms));
        let start = self.p.now_ms();
        let mut changed = before.is_none();
        let mut moved = false;
        let mut stable = 0;
        let mut prev: Option<Vec<f32>> = None;
        // Slow captures (adb: ~0.5-4 s each) already space the frames out: two equal captures
        // are enough there, and the time limits must allow at least a few captures.
        let mut need_stable = 2;
        let mut max_ms = max_ms;
        loop {
            self.frame = None;
            let t0 = self.p.now_ms();
            let t = self.thumb(region)?;
            let capture_ms = self.p.now_ms() - t0;
            if capture_ms > 300 {
                need_stable = 1;
                max_ms = max_ms.max(4 * capture_ms);
            }
            let elapsed = self.p.now_ms() - start;
            if !changed {
                if before.as_ref().is_some_and(|b| mean_diff(b, &t) > 4.0) {
                    changed = true;
                    moved = true;
                    stable = 0;
                } else if elapsed >= change_ms {
                    self.p.log(LogLevel::Debug, &format!("{region}: no change within {elapsed} ms"));
                    changed = true;
                }
            }
            if changed {
                match &prev {
                    Some(p) if mean_diff(p, &t) < 1.0 => stable += 1,
                    _ => stable = 0,
                }
                if stable >= need_stable && elapsed >= min_ms {
                    self.p.log(LogLevel::Debug, &format!("settled {region} after {elapsed} ms"));
                    return Ok(moved && before.as_ref().is_some_and(|b| mean_diff(b, &t) > 4.0));
                }
            }
            if elapsed >= max_ms {
                self.p.log(LogLevel::Debug, &format!("{region} still changing after {elapsed} ms, continuing"));
                return Ok(moved && before.as_ref().is_some_and(|b| mean_diff(b, &t) > 4.0));
            }
            prev = Some(t);
            self.p.sleep(60)?;
        }
    }

    /// Returns whether the list moved (false = it was already at that end).
    fn scroll(&mut self, notches: i32, at: &str) -> PResult<bool> {
        let (mut x, y) = self.point(at);
        if at == "crys_list_scroll" {
            // through the gap between the first two columns, away from the crys centres (the PC
            // only points there, the phone's swipe ends in a hold; neither may select a crys)
            let cols = self.grid_columns();
            if cols.len() >= 2 {
                x = (cols[0] + cols[1]) / 2.0;
            }
        }
        let watch = if at == "crys_list_scroll" { "stock_grid" } else { "right_panel" };
        let before = self.thumb(watch)?;
        // scroll_location (detail panel) scrolls only go to its top/bottom; the grid pages exactly
        let to_end = at == "scroll_location";
        self.p.act(Action::Scroll { x, y, notches, to_end })?;
        self.frame = None;
        // [MEASURED on phone] the list springs into place after the drag; give that 0.2 s before
        // watching for the screen to settle, or the first still pair can land mid-spring
        self.sleep(0.2)?;
        self.settle(watch, Some(before), 800, 300, 3000)
    }

    fn scroll_down(&mut self, n: i32) -> PResult<bool> {
        self.scroll(n, "scroll_location")
    }

    /// Scroll the right panel to its top: repeat until it stops moving (on PC the first wheel
    /// burst already gets there; a phone swipe covers about half a screen).
    fn scroll_to_top(&mut self, notches: i32) -> PResult<()> {
        for _ in 0..6 {
            if !self.scroll(-notches, "scroll_location")? {
                break;
            }
        }
        Ok(())
    }

    fn ocr(&mut self, g: &GrayImage, req: OcrRequest, tag: &str) -> PResult<String> {
        let f = imgops::gray_to_frame(g);
        if self.opts.debug {
            self.p.save_screenshot(&f, &format!("debug/ocr/{tag}"))?;
        }
        self.p.ocr(&f, &req)
    }

    fn crop(&mut self, name: &str) -> PResult<image::RgbImage> {
        let r = self.rect(name);
        let layout = self.layout;
        let f = self.frame()?;
        Ok(imgops::crop_v1(f, &layout, r))
    }

    // ---------- v1 readers ----------

    /// v1 `ocr_box`: bw and gray variants at psm 6, longest text wins.
    pub fn ocr_box(&mut self, name: &str) -> PResult<String> {
        let r = self.rect(name);
        self.ocr_rect(r, name)
    }

    /// The OCR text of both variants (bw, gray), for callers that pick by match.
    fn ocr_rect_variants(&mut self, r: PxRect, name: &str) -> PResult<Vec<String>> {
        let layout = self.layout;
        let img = imgops::crop_v1(self.frame()?, &layout, r);
        let (bw, gray) = imgops::prepare_variants(&img);
        let mut out = vec![];
        for (v, vn) in [(bw, "bw"), (gray, "gray")] {
            out.push(self.ocr(&v, OcrRequest::block(), &format!("{name}_{vn}"))?.trim().to_string());
        }
        Ok(out)
    }

    fn ocr_rect(&mut self, r: PxRect, name: &str) -> PResult<String> {
        let layout = self.layout;
        let img = imgops::crop_v1(self.frame()?, &layout, r);
        let (bw, gray) = imgops::prepare_variants(&img);
        let mut best = String::new();
        for (v, vn) in [(bw, "bw"), (gray, "gray")] {
            let t = self.ocr(&v, OcrRequest::block(), &format!("{name}_{vn}"))?.trim().to_string();
            if t.chars().count() > best.chars().count() {
                best = t;
            }
        }
        Ok(best)
    }

    /// v1 `ocr_current_stat`: first bright column run, padded, x8, blurred, psm 7.
    pub fn ocr_current_stat(&mut self, name: &str) -> PResult<Option<u32>> {
        let img = self.crop(name)?;
        let mask = imgops::brightness_mask(&img, 190);
        let (w, h) = mask.dimensions();
        let cols: Vec<u32> = (0..w).filter(|&x| (0..h).any(|y| mask.get_pixel(x, y).0[0] != 0)).collect();
        let Some(&first) = cols.first() else { return Ok(None) };
        let gap = 10u32.max((h as f32 * 0.6) as u32);
        let (mut start, mut prev) = (first, first);
        let mut runs = vec![];
        for &c in &cols[1..] {
            if c - prev > gap {
                runs.push((start, prev));
                start = c;
            }
            prev = c;
        }
        runs.push((start, prev));
        let (left, right) = runs[0];
        if let Some(v) = self.digits_in(&img, left, right + 1, name, true) {
            return Ok(Some(v));
        }
        let clean = imgops::cols(&mask, left, right + 1);
        let big = imgops::invert(&imgops::pad(&clean, 8, 0));
        let big = imgops::resize_gray(&big, big.width() * 8, big.height() * 8, FilterType::Lanczos3);
        let big = imgops::blur(&big, 2.5);
        let txt = self.ocr(&big, OcrRequest { mode: OcrMode::Line, whitelist: None }, &format!("{name}_isolated"))?;
        Ok(last_number(&txt))
    }

    /// v1 `ocr_level`: the rightmost group of full-height glyphs ("147" of "Lvl. 147 / 152"),
    /// read with the digit templates.
    pub fn ocr_level(&mut self, name: &str) -> PResult<Option<u32>> {
        let img = self.crop(name)?;
        let mask = imgops::brightness_mask(&img, 190);
        let comps: Vec<Component> = imgops::components(&mask).into_iter().filter(|c| c.area >= 20).collect();
        if comps.is_empty() {
            return Ok(None);
        }
        let max_h = comps.iter().map(|c| c.height).max().unwrap();
        let mut tall: Vec<Component> = comps.into_iter().filter(|c| c.height as f32 >= 0.85 * max_h as f32).collect();
        tall.sort_by_key(|c| c.left);
        let max_gap = 0.4 * max_h as f32;
        let mut group = vec![*tall.last().unwrap()];
        for c in tall[..tall.len() - 1].iter().rev() {
            let prev_left = group[0].left as f32;
            let c_right = (c.left + c.width) as f32;
            if prev_left - c_right > max_gap {
                break;
            }
            group.insert(0, *c);
        }
        let left = group[0].left;
        let right = group.iter().map(|c| c.left + c.width).max().unwrap();
        if let Some(v) = self.digits_in(&img, left, right, name, false) {
            return Ok(Some(v));
        }
        // Fallback when a glyph didn't match a template: one OCR read of the isolated number.
        // (v1 OCR'd it at 7 sizes x 2 modes and voted; that was a Tesseract workaround.)
        let padded = imgops::pad(&imgops::cols(&mask, left, right), 20, 0);
        Ok(self.level_ocr(&padded, max_h, 28, OcrMode::Line, name)?.and_then(|d| d.parse().ok()))
    }

    /// Read columns [x0, x1) of a crop with the digit templates. None (-> OCR fallback) if any
    /// glyph is unsure; with `trailing`, only the trailing run of confident digits counts
    /// (the special level crop starts with the "Lvl." label).
    fn digits_in(&mut self, img: &image::RgbImage, x0: u32, x1: u32, name: &str, trailing: bool) -> Option<u32> {
        let x0 = x0.saturating_sub(2);
        let x1 = (x1 + 2).min(img.width());
        let sub = image::imageops::crop_imm(img, x0, 0, x1 - x0, img.height()).to_image();
        let r = crate::digits::read_digits(&sub);
        let v = if trailing {
            r.trailing_number(TRAILING_MIN_SCORE)
        } else if !r.unsure {
            r.value()
        } else {
            None
        };
        self.log(LogLevel::Debug, format!("{name}: digit templates {:?} scores {:?} -> {}", r.text, r.scores, v.map_or("OCR fallback".into(), |v| v.to_string())));
        v
    }

    /// One `_ocr` call of `ocr_level`: white-on-black glyphs scaled to `target_h`, black on white.
    fn level_ocr(&mut self, bin: &GrayImage, max_h: u32, target_h: u32, mode: OcrMode, name: &str) -> PResult<Option<String>> {
        let scale = target_h as f32 / max_h as f32;
        let inv = imgops::invert(bin);
        let (w, h) = (((inv.width() as f32) * scale).round() as u32, ((inv.height() as f32) * scale).round() as u32);
        let small = imgops::pad(&imgops::resize_gray(&inv, w, h, FilterType::Triangle), 10, 255);
        let txt = self.ocr(&small, OcrRequest::digits(mode), &format!("{name}_isolated_{target_h}"))?;
        Ok(digit_runs(&txt).pop())
    }

    /// Stock grid column centres, left to right (see [`grid_columns`]).
    pub fn grid_columns(&self) -> Vec<f32> {
        grid_columns(&self.layout, &self.regions)
    }

    /// v1 `is_colour_around_button_purple` -> (is_purple, is_muted).
    pub fn colour_around(&mut self, name: &str, icon_scale: f32) -> PResult<(bool, bool)> {
        let (x, y) = self.point(name);
        self.colour_around_at(name, x, y, icon_scale)
    }

    pub fn colour_around_at(&mut self, name: &str, x: f32, y: f32, icon_scale: f32) -> PResult<(bool, bool)> {
        let layout = self.layout;
        let (purple, muted, hsv) = colour_around(self.frame()?, &layout, x, y, icon_scale);
        self.log(LogLevel::Debug, format!("HSV {name} {:.2},{:.2},{:.2} -> purple={purple} muted={muted}", hsv.h / 360.0, hsv.s, hsv.v));
        Ok((purple, muted))
    }

    /// Ascension icon `i` lit? See [`ascension_lit`].
    fn ascension_lit(&mut self, i: usize) -> PResult<bool> {
        let name = format!("ascension_nr_{i}");
        let (x, y) = self.point(&name);
        let layout = self.layout;
        let (lit, hsv) = ascension_lit(self.frame()?, &layout, x, y);
        self.log(LogLevel::Debug, format!("{name} hsv {:.0},{:.2},{:.2} -> lit={lit}", hsv.h, hsv.s, hsv.v));
        Ok(lit)
    }

    fn fuzzy(&mut self, region: &str, list: List) -> PResult<Option<String>> {
        if let List::Sub = list {
            let r = self.rect(region);
            let texts = self.ocr_rect_variants(r, region)?;
            let m = best_match(&texts, &self.names.subcrys);
            self.log(LogLevel::Debug, format!("{region}: ocr {texts:?} -> {m:?}"));
            return Ok(m);
        }
        let t = self.ocr_box(region)?;
        let names = match list {
            List::Styles => &self.names.styles,
            List::Crys => &self.names.crys,
            List::Sub => &self.names.subcrys,
        };
        let m = fuzzy_match(&t, names);
        if m.is_none() {
            self.log(LogLevel::Debug, format!("Could not read {region}: {t:?}"));
        }
        Ok(m)
    }

    // ---------- Stock detail panel, read by position ----------

    /// OCR the whole detail panel once; boxes in frame pixels, sorted top to bottom.
    fn panel_lines(&mut self) -> PResult<Option<Vec<crate::platform::TextLine>>> {
        let r = self.rect("detail_panel");
        let f = self.frame()?.crop(r);
        // small PC windows: upscale so the panel text is ~2x the OCR engine's minimum
        let k = if self.layout.height < 800 { 2u32 } else { 1 };
        let img = if k == 1 {
            f
        } else {
            let rgba = image::RgbaImage::from_raw(f.width, f.height, f.rgba).expect("frame");
            let up = image::imageops::resize(&rgba, f.width * k, f.height * k, FilterType::CatmullRom);
            Frame::new(up.width(), up.height(), up.into_raw())
        };
        let mut lines = match self.p.ocr_lines(&img) {
            Ok(l) => l,
            Err(PlatformError::Stopped) => return Err(PlatformError::Stopped),
            Err(_) => return Ok(None),
        };
        for l in &mut lines {
            let kf = k as f32;
            l.rect = PxRect { x0: r.x0 + l.rect.x0 / kf, y0: r.y0 + l.rect.y0 / kf, x1: r.x0 + l.rect.x1 / kf, y1: r.y0 + l.rect.y1 / kf };
        }
        lines.sort_by(|a, b| a.rect.y0.total_cmp(&b.rect.y0));
        Ok(Some(lines))
    }

    /// A panel line that is a crys name: the name appears in it, or it is >= 80 % similar.
    fn crys_name_in(&self, text: &str) -> Option<String> {
        let low = text.to_lowercase();
        if let Some(n) = self.names.crys.iter().find(|n| low.contains(&n.to_lowercase())) {
            return Some(n.clone());
        }
        let t = text.trim();
        self.names
            .crys
            .iter()
            .map(|n| (sequence_ratio(t, n), n))
            .filter(|(r, _)| *r >= 0.8)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, n)| n.clone())
    }

    /// Find a section's crys name and its "Boost Effect" label in one panel OCR, then read the
    /// sub-stat boxes at their fixed offsets below the label.
    fn read_panel(&mut self, section: Section) -> PResult<PanelRead> {
        let Some(lines) = self.panel_lines()? else { return Ok(PanelRead::NotVisible) };
        let is_boost = |t: &str| {
            let t = t.to_lowercase();
            t.contains("boost") || t.contains("oost eff")
        };
        if section == Section::Bottom && lines.iter().any(|l| l.text.to_lowercase().contains("select a crys")) {
            return Ok(PanelRead::Same);
        }
        let names: Vec<(usize, String)> = lines.iter().enumerate().filter_map(|(i, l)| Some((i, self.crys_name_in(&l.text)?))).collect();
        let picked = match section {
            // the slot's crys is the first name, and nothing of another section is above it
            // (when scrolled down, the first visible name can be the clicked crys)
            Section::Top => names.first().cloned().filter(|(i, _)| !lines[..*i].iter().any(|l| is_boost(&l.text))),
            Section::Bottom => {
                // the clicked crys is the last name; it must not be the slot's own crys, i.e.
                // there is another name or a Boost Effect label above it
                names.last().cloned().filter(|(i, _)| names.len() >= 2 || lines[..*i].iter().any(|l| is_boost(&l.text)))
            }
        };
        let Some((idx, name)) = picked else {
            self.log(LogLevel::Debug, format!("panel {section:?}: no crys name visible"));
            return Ok(PanelRead::NotVisible);
        };
        let Some(boost) = lines[idx + 1..].iter().find(|l| is_boost(&l.text)) else {
            self.log(LogLevel::Debug, format!("panel {section:?}: {name}, Boost Effect not visible"));
            return Ok(PanelRead::NotVisible);
        };
        let by = boost.rect.center().1;
        let s = self.layout.len(1.0);
        if by + (SUB_ROW_DY[1] + SUB_HALF_H) * s > PANEL_VIEW_BOTTOM * self.layout.height as f32 {
            self.log(LogLevel::Debug, format!("panel {section:?}: {name}, sub-stats below the visible area"));
            return Ok(PanelRead::NotVisible);
        }
        let mut subs = vec![];
        let mut guessed = vec![];
        for (k, (col, row)) in SUB_BOXES.into_iter().enumerate() {
            let [fx0, fx1] = SUB_COL_X[col];
            let cy = by + SUB_ROW_DY[row] * s;
            let r = PxRect {
                x0: self.layout.map_x(fx0 * crate::layout::REF_W, 1.0),
                x1: self.layout.map_x(fx1 * crate::layout::REF_W, 1.0),
                y0: cy - SUB_HALF_H * s,
                y1: cy + SUB_HALF_H * s,
            };
            let texts = self.ocr_rect_variants(r, &format!("panel_sub_{k}"))?;
            // the read that matches a sub-stat name best (cut-off texts via the "." rule)
            let m = best_match(&texts, &self.names.subcrys);
            self.log(LogLevel::Debug, format!("panel sub {k}: ocr {texts:?} -> {m:?}"));
            // a guess: the game cut the text off and no read shows the whole name
            if let Some(name) = &m {
                let exact = texts.iter().any(|t| clean_stat_text(t).eq_ignore_ascii_case(name));
                if !exact && texts.iter().any(|t| looks_cut_off(t)) {
                    guessed.push(subs.len());
                }
            }
            if texts.iter().any(|t| truncation_ambiguous(t, &self.names.subcrys)) {
                self.log(LogLevel::Debug, format!("{name}: sub-stat {m:?} is cut off and ambiguous, took the highest"));
            }
            match m {
                Some(m) => subs.push(m),
                None if k == 0 => break, // v1: no first sub-stat -> none rolled
                None => {}
            }
        }
        self.log(LogLevel::Debug, format!("panel {section:?}: {name} {subs:?}"));
        if !guessed.is_empty() {
            self.log(LogLevel::Debug, format!("panel {section:?}: {name} sub-stats {guessed:?} are cut off, guessed"));
        }
        Ok(PanelRead::Found(name, subs, guessed))
    }

    /// Read a section, scrolling the panel down (one swipe at a time) if it isn't fully visible.
    /// None: not readable this way (no line OCR, or layout not recognised) -> use v1's regions.
    fn read_panel_scrolling(&mut self, section: Section) -> PResult<Option<PanelRead>> {
        match self.read_panel(section)? {
            PanelRead::NotVisible => {}
            r => return Ok(Some(r)),
        }
        // one swipe at a time, reading after each: stop as soon as the section is visible
        for _ in 0..3 {
            let moved = self.scroll_down(5)?;
            match self.read_panel(section)? {
                PanelRead::NotVisible if moved => continue,
                PanelRead::NotVisible => break, // at the bottom and still not readable
                r => return Ok(Some(r)),
            }
        }
        Ok(None)
    }

    // ---------- v1 flow ----------

    fn read_sub_crys(&mut self, equipped: bool) -> PResult<Vec<String>> {
        let pos = if equipped { "equipped" } else { "unequipped" };
        let iters = if equipped { 5 } else { 1 };
        let mut found = None;
        for i in 0..iters {
            if let Some(c0) = self.fuzzy(&format!("subcrys_name_0_{pos}_{i}"), List::Sub)? {
                found = Some((i, c0));
                break;
            }
        }
        let Some((i, c0)) = found else { return Ok(vec![]) };
        let c1 = self.fuzzy(&format!("subcrys_name_1_{pos}_{i}"), List::Sub)?;
        let c2 = self.fuzzy(&format!("subcrys_name_2_{pos}_{i}"), List::Sub)?;
        Ok([Some(c0), c1, c2].into_iter().flatten().collect())
    }

    fn scan_all_unequipped_crys(&mut self, has_crys_equipped: bool) -> PResult<Map<String, Value>> {
        let mut crys = Map::new();
        if self.ocr_box("no_crys_available_box")?.to_lowercase().contains("no") {
            return Ok(crys);
        }
        let cols = self.grid_columns();
        let ncols = cols.len();
        // the 4 visible rows' centres; list row j is at row0 + j * step - scrolled
        let row0 = self.point("crys_nr_0_0").1;
        let step = self.point("crys_nr_0_1").1 - row0;
        let last = self.point("crys_nr_0_3").1;
        self.log(LogLevel::Debug, format!("Stock grid has {ncols} columns"));
        let mut scrolled = 0.0f32;
        let mut pages = 0;
        let mut j = 0usize;
        'rows: loop {
            let py = row0 + j as f32 * step - scrolled;
            if py < row0 - 0.4 * step {
                // taken to have scrolled out (a page measured long): no clicking above the grid
                j += 1;
                continue;
            }
            if py > last + 0.15 * step {
                // next page; how far it really moved is measured (a phone swipe falls short)
                if pages >= MAX_GRID_PAGES {
                    break;
                }
                let moved = self.page_grid(&cols, row0, last, step)?;
                pages += 1;
                if moved < 0.3 * step {
                    break; // end of the list
                }
                scrolled += moved;
                continue;
            }
            for x in 0..ncols {
                let pos = format!("crys_grid_{x}_{j}");
                let px = cols[x];
                let layout = self.layout;
                let (badge, bh) = in_use_badge(self.frame()?, &layout, px, py);
                if badge {
                    // equipped on this kioku: read with the slots; clicking it pops up "Currently
                    // set to another slot." and the game ignores the next tap
                    self.log(LogLevel::Debug, format!("{pos} is In Use (badge {:.2},{:.2},{:.2}), skipped", bh.h / 360.0, bh.s, bh.v));
                    continue;
                }
                let (purple, mut muted) = self.colour_around_at(&pos, px, py, 1.0)?;
                if purple {
                    break 'rows;
                }
                // v1: a dimmed crys can't go in the selected slot; select another slot first
                let mut eq_idx = 0;
                while muted && eq_idx < 3 {
                    self.click_name(&format!("equipped_crys_{eq_idx}_pos"))?;
                    (_, muted) = self.colour_around_at(&pos, px, py, 1.0)?;
                    eq_idx += 1;
                }
                self.click_at(&pos, px, py)?;
                let name = self.read_clicked_crys(has_crys_equipped, &mut crys)?;
                if eq_idx != 0 {
                    // back to the top slot so equips don't get shuffled around forever
                    self.click_name("equipped_crys_0_pos")?;
                }
                self.log(LogLevel::Debug, format!("On {x},{j} found {name:?}"));
            }
            j += 1;
        }
        Ok(crys)
    }

    /// Read the crys just clicked in the grid into `crys` (first sighting wins). Returns its name.
    fn read_clicked_crys(&mut self, has_crys_equipped: bool, crys: &mut Map<String, Value>) -> PResult<Option<String>> {
        let section = if has_crys_equipped { Section::Bottom } else { Section::Top };
        let mut name = None;
        match self.read_panel_scrolling(section)? {
            Some(PanelRead::Found(n, subs, guessed)) => {
                if !crys.contains_key(&n) {
                    crys.insert(n.clone(), json!(subs));
                    if !guessed.is_empty() {
                        self.guessed.insert(n.clone(), json!(guessed));
                    }
                }
                name = Some(n);
            }
            Some(PanelRead::Same) => {} // the slot's own crys; read with the equipped ones
            Some(PanelRead::NotVisible) | None => {
                // v1: scrolled to the bottom (read_panel_scrolling already did), fixed rows
                let idx: Vec<u32> = if has_crys_equipped { (0..=4).rev().collect() } else { vec![0] };
                for i in idx {
                    let region = format!("crys_name_{}equipped_{i}", if has_crys_equipped { "un" } else { "" });
                    if let Some(n) = self.fuzzy(&region, List::Crys)? {
                        name = Some(n);
                        break;
                    }
                }
                if let Some(n) = &name {
                    if !crys.contains_key(n) {
                        let subs = self.read_sub_crys(!has_crys_equipped)?;
                        crys.insert(n.clone(), json!(subs));
                    }
                }
            }
        }
        Ok(name)
    }

    /// Page the Stock grid by [`PAGE_NOTCHES`] (~2.4 rows on PC, a bit less on a phone) and
    /// return how far it really moved, in px. The last visible row, the one just read, stays on
    /// screen, and is found again by its icons ([`find_row`]): exact whatever the scroll speed.
    /// [MEASURED 2026-12-03, user video] 10 notches moved 4.5 rows on one PC instead of 4; the
    /// row count guessed from the expected distance ([`grid_shift`], now only the fallback) was
    /// half a row off and a row of crys was skipped.
    fn page_grid(&mut self, cols: &[f32], row0: f32, last: f32, step: f32) -> PResult<f32> {
        let strip = grid_strip_rect(cols, row0, last, step, &self.layout);
        let row = last_row_rect(strip, last, step);
        let before = grid_strip(self.frame()?, strip);
        let row_before = gray_rect(self.frame()?, row, ROW_MATCH_K);
        self.scroll(PAGE_NOTCHES, "crys_list_scroll")?;
        let after = grid_strip(self.frame()?, strip);
        let area_after = gray_rect(self.frame()?, strip, ROW_MATCH_K);
        // what a page moved before on this run (scroll speed differs between PCs), else the default
        let expected = self.page_px.unwrap_or(PAGE_NOTCHES as f32 * self.layout.len(NOTCH_REF_PX));
        let found = find_row(&row_before, &area_after, row.y0 - strip.y0, Some(expected));
        let moved = match found {
            Some((m, score)) => {
                let clear = score > 0.0;
                self.log(LogLevel::Debug, format!(
                    "grid paged {m:.0} px ({:.2} rows, expected {:.2}; last row found again, match {:.2}{})",
                    m / step,
                    expected / step,
                    score.abs(),
                    if clear { "" } else { ", close call" }
                ));
                if clear && m > 0.3 * step {
                    self.page_px = Some(m);
                }
                m
            }
            None => {
                let m = grid_shift(&before, &after, expected, step);
                self.log(LogLevel::Debug, format!("grid paged {m:.0} px ({:.2} rows, asked {:.2}; last row not found, estimated)", m / step, expected / step));
                m
            }
        };
        Ok(moved)
    }

    fn read_crys_for_kioku(&mut self, kioku: &str) -> PResult<Vec<Option<String>>> {
        // both OCR variants, best match: the longest read alone (ocr_box) can be the junk one, and
        // an EX crys's name is small and cut off ("What Does the Future Have In Sto…")
        let r = self.rect("topside_crys_0_name");
        let texts = self.ocr_rect_variants(r, "topside_crys_0_name")?;
        let mut has = best_match(&texts, &self.names.crys).is_some();
        self.transition("crys_set_button", 6000)?;
        if !has {
            // the Stock screen tells for sure: with a crys in the slot its name heads the detail
            // panel before anything is clicked. Missed on Aqua Tempest (EX crys in slot 1,
            // 2026-12-23): every click then read the slot's EX crys and no stock crys was kept.
            let lines = self.panel_lines()?.unwrap_or_default();
            if let Some(n) = lines.iter().find_map(|l| self.crys_name_in(&l.text)) {
                self.log(LogLevel::Debug, format!("slot name {texts:?} didn't read, but the panel shows {n}: has a crys equipped"));
                has = true;
            }
        }
        self.log(LogLevel::Debug, format!("has_crys_equipped = {has}"));
        self.guessed = Map::new();
        let scanned = self.scan_all_unequipped_crys(has)?;
        self.result.insert(kioku.to_string(), Value::Object(scanned));

        let mut equip_order = vec![];
        if has {
            self.scroll_to_top(5)?;
            for i in 0..3 {
                self.click_name(&format!("equipped_crys_{i}_pos"))?;
                let (purple, _) = self.colour_around("equipped_icon", 0.5)?;
                let mut eq = None;
                if !purple {
                    let found = match self.read_panel(Section::Top)? {
                        PanelRead::Found(n, subs, g) => Some((n, subs, g)),
                        _ => match self.fuzzy("crys_name_equipped_0", List::Crys)? {
                            Some(n) => Some((n, self.read_sub_crys(true)?, vec![])),
                            None => None,
                        },
                    };
                    if let Some((n, subs, g)) = found {
                        if let Some(Value::Object(m)) = self.result.get_mut(kioku) {
                            m.insert(n.clone(), json!(subs));
                        }
                        if g.is_empty() {
                            self.guessed.remove(&n);
                        } else {
                            self.guessed.insert(n.clone(), json!(g));
                        }
                        eq = Some(n);
                    }
                }
                equip_order.push(eq);
            }
        }
        self.transition("crys_return_button", 6000)?;
        self.transition("cancel_save_button", 2500)?;
        Ok(equip_order)
    }

    fn wait_for_new_kioku(&mut self, prev: &str) -> PResult<Option<String>> {
        let deadline = self.p.now_ms() + (10_000.0 * self.opts.sleep_multiplier) as i64;
        let poll = 0.15;
        loop {
            self.sleep(poll)?;
            if let Some(n) = self.fuzzy("kioku_name", List::Styles)? {
                if n != prev {
                    self.settle("right_panel", None, 0, 300, 3000)?;
                    return Ok(Some(n));
                }
            }
            if self.p.now_ms() >= deadline {
                self.log(LogLevel::Warn, format!("Timed out waiting for a new kioku after {prev}"));
                return Ok(None);
            }
        }
    }

    /// v1 `scan_all_kioku`. Start on any kioku screen, Crystalis tab.
    pub fn run(&mut self) -> PResult<()> {
        // Refuse to click around blindly: the run starts on a kioku screen (any tab).
        let mut on_kioku = false;
        for _ in 0..3 {
            if self.fuzzy("kioku_name", List::Styles)?.is_some() {
                on_kioku = true;
                break;
            }
            self.sleep(0.5)?;
        }
        if !on_kioku {
            return Err(PlatformError::NoGame("Open a kioku's Crystalis tab in the game first".into()));
        }
        self.click_name("crys_tab")?;
        self.scroll_to_top(20)?;
        let mut fail_count = 0;
        loop {
            let Some(kioku) = self.fuzzy("kioku_name", List::Styles)? else {
                if fail_count > 10 {
                    self.log(LogLevel::Error, "Could not read the kioku name 10 times, stopping".into());
                    return Ok(());
                }
                let t = self.ocr_box("kioku_name")?;
                self.log(LogLevel::Error, format!("Could not read kioku name {t:?}"));
                fail_count += 1;
                self.frame = None;
                continue;
            };
            self.log(LogLevel::Debug, format!("Reading {kioku}"));
            if !self.seen_this_run.insert(kioku.clone()) {
                self.log(LogLevel::Info, format!("Came back to {kioku}, terminating"));
                return Ok(());
            }
            if self.result.contains_key(&kioku) {
                self.log(LogLevel::Info, format!("{kioku} already in the output file, skipping"));
            } else {
                let equip_order = if self.opts.skip_crys {
                    self.result.insert(kioku.clone(), json!({}));
                    None
                } else {
                    Some(self.read_crys_for_kioku(&kioku)?)
                };

                self.click_name("skill_tab")?;
                let mut special = self.ocr_current_stat("special_level")?;
                if special == Some(0) {
                    special = Some(10);
                }
                self.click_name("kioku_tab")?;
                let kioku_level = self.ocr_level("kioku_level")?;
                let magic_level = self.ocr_level("magic_level")?;
                let mut ascension = 0;
                for i in 0..5 {
                    if self.ascension_lit(i)? {
                        ascension += 1;
                    }
                }
                self.click_name("crys_tab")?;

                let entry = self.result.entry(kioku.clone()).or_insert_with(|| json!({}));
                if !self.opts.skip_crys {
                    let n = entry.as_object().map_or(0, |m| m.len());
                    let rolled = entry.as_object().map_or(0, |m| m.values().filter(|v| v.as_array().is_some_and(|a| !a.is_empty())).count());
                    let msg = format!("For {kioku} found {n} crys, where {rolled} have substats rolled.");
                    self.p.log(LogLevel::Info, &msg);
                }
                let guessed = std::mem::take(&mut self.guessed);
                let entry = self.result.get_mut(&kioku).unwrap().as_object_mut().unwrap();
                let mut meta = json!({
                    "equipOrder": equip_order,
                    "ascension": ascension,
                    "kiokuLevel": kioku_level,
                    "magicLevel": magic_level,
                    "specialLvl": special,
                    "version": self.opts.version,
                });
                // crys -> sub-stat slots that were cut off in the game; the Toolbox keeps what it
                // has for those when it's the same stat. Always written ({} = nothing guessed), so
                // the Toolbox can tell this from files of readers that didn't record guesses.
                meta["guessed"] = Value::Object(guessed);
                entry.insert("meta".into(), meta);
                let msg = format!(
                    "For {kioku}: Ascension {ascension}, Kioku lvl {kioku_level:?}, Magic lvl {magic_level:?}, Special lvl {special:?}"
                );
                self.p.log(LogLevel::Info, &msg);
                (self.save)(&self.result);
            }
            self.click_name("next_kioku_button")?;
            self.wait_for_new_kioku(&kioku)?;
        }
    }
}

/// v1 `is_colour_around_button_purple`: mean colour of a square around (x, y).
/// Returns (is_purple, is_muted, hsv). v1 ICON_SIZE = client_width // 34 on a 16:9 client,
/// i.e. 1920/34 reference px.
pub fn colour_around(frame: &Frame, layout: &Layout, x: f32, y: f32, icon_scale: f32) -> (bool, bool, crate::vision::Hsv) {
    let r = layout.len(1920.0 / 34.0 * icon_scale);
    let hsv = frame.mean_rgb(PxRect { x0: x - r, y0: y - r, x1: x + r, y1: y + r }).hsv();
    (hsv.h / 360.0 > 0.75, hsv.s < 0.5, hsv)
}

/// Most grid pages per kioku (purple crys or the end of the list stop sooner): 100 crys in 4
/// columns at ~2 rows a page, with room to spare.
const MAX_GRID_PAGES: usize = 30;
/// Wheel notches per grid page: well under the 4 visible rows, so the row just read stays in
/// view: ~1.6 rows on PC, ~1.4 as a phone swipe, ~2.1 on a PC that scrolls 30% further
/// ([MEASURED 2026-12-03] 6 notches moved 3.1 rows there and the row almost left the view).
pub const PAGE_NOTCHES: i32 = 4;
/// Downscale for the row match: fine enough to tell the crys icons apart.
pub const ROW_MATCH_K: f32 = 2.0;
/// One wheel notch in ref px (the shells use the same value to turn notches into swipes).
pub const NOTCH_REF_PX: f32 = 72.6;

/// The part of the screen compared before/after paging: the 4 visible rows across all columns.
pub fn grid_strip_rect(cols: &[f32], row0: f32, last: f32, step: f32, layout: &Layout) -> PxRect {
    let r = layout.len(80.0);
    PxRect {
        x0: cols.first().copied().unwrap_or(0.0) - r,
        x1: cols.last().copied().unwrap_or(0.0) + r,
        y0: row0 - 0.5 * step,
        y1: last + 0.5 * step,
    }
}

/// The last visible row of the grid strip (the one read just before paging), a little inset.
pub fn last_row_rect(strip: PxRect, last: f32, step: f32) -> PxRect {
    PxRect { x0: strip.x0, x1: strip.x1, y0: last - 0.42 * step, y1: last + 0.42 * step }
}

/// Gray copy of `rect`, one sample per `k` px.
pub fn gray_rect(frame: &Frame, rect: PxRect, k: f32) -> (Vec<f32>, usize, usize, f32) {
    let (x0, y0, x1, y1) = rect.clamp_px(frame.width, frame.height);
    let k = k.max(1.0);
    let (w, h) = (((x1 - x0) as f32 / k) as usize, ((y1 - y0) as f32 / k) as usize);
    let mut out = vec![0f32; w * h];
    for ty in 0..h {
        for tx in 0..w {
            let px = frame.pixel(x0 + (tx as f32 * k) as u32, y0 + (ty as f32 * k) as u32);
            out[ty * w + tx] = 0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32;
        }
    }
    (out, w, h, k)
}

/// Where the row image `row` (cut `row_y` px below the top of the area, before scrolling) is in
/// `area` after scrolling: how far it moved up in px, and the match (normalised correlation).
/// None when no position matches well (the row scrolled out, or the screen changed), or when
/// rows match about equally and there is no `expected` distance to choose by. A close call
/// decided by `expected` comes back with a negative match.
pub fn find_row(row: &(Vec<f32>, usize, usize, f32), area: &(Vec<f32>, usize, usize, f32), row_y: f32, expected: Option<f32>) -> Option<(f32, f32)> {
    let (w, h, k) = (row.1, row.2, row.3);
    let (aw, ah) = (area.1, area.2);
    if w == 0 || h < 4 || aw != w || ah < h {
        return None;
    }
    // [MEASURED 2026-12-03] plain grey rows of gold crys correlate 0.88 with each other: compare
    // the details (the icons inside the stars, the ring on the crys just clicked) instead
    let r = ((8.0 / k).round() as usize).max(2);
    let (pr, pa) = (&high_pass(&row.0, w, h, r), &high_pass(&area.0, aw, ah, r));
    let n = (w * h) as f32;
    let mean_r = pr.iter().sum::<f32>() / n;
    let sd_r = (pr.iter().map(|v| (v - mean_r).powi(2)).sum::<f32>() / n).sqrt();
    if sd_r < 4.0 {
        return None;
    }
    let start = (row_y / k).round() as i64;
    let mut scores: Vec<(i64, f32)> = vec![];
    for top in 0..=(ah - h) as i64 {
        if top > start {
            break; // the list only moves up
        }
        let win = &pa[top as usize * w..(top as usize + h) * w];
        let mean_a = win.iter().sum::<f32>() / n;
        let sd_a = (win.iter().map(|v| (v - mean_a).powi(2)).sum::<f32>() / n).sqrt();
        if sd_a < 1.0 {
            continue;
        }
        let c = pr.iter().zip(win).map(|(a, b)| (a - mean_r) * (b - mean_a)).sum::<f32>() / (n * sd_r * sd_a);
        scores.push((top, c));
    }
    let &(_, score) = scores.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    if score < ROW_MATCH_MIN {
        return None;
    }
    // rows of gold crys look alike (another row scores ~0.86 against ~0.95+): a clear winner is
    // taken as is, close calls go to the candidate nearest the expected distance (measured on
    // the run's earlier pages once there are any), leaning long: taking the grid to have moved
    // further makes the next clicks land a row higher, so a row is read twice, never skipped
    let far = (h as f32 * 0.9) as i64; // a row away (the cut is 0.84 of a row tall)
    let moved = |t: i64| (start - t) as f32 * k;
    let mut peaks: Vec<(i64, f32)> = vec![];
    for &(t, c) in scores.iter().filter(|s| s.1 >= score - ROW_MATCH_MARGIN) {
        match peaks.iter_mut().find(|p| (p.0 - t).abs() <= far) {
            Some(p) if c > p.1 => *p = (t, c),
            Some(_) => {}
            None => peaks.push((t, c)),
        }
    }
    let pick = if peaks.len() == 1 {
        peaks[0]
    } else {
        let e = expected? + LEAN_LONG * h as f32 * k;
        *peaks.iter().min_by(|a, b| (moved(a.0) - e).abs().total_cmp(&(moved(b.0) - e).abs()))?
    };
    Some((moved(pick.0), if peaks.len() == 1 { pick.1 } else { -pick.1 }))
}

/// Uncertain page distances lean this many rows long (of the 0.84-row cut): the grid taken to
/// have moved further = the next clicks a row higher = a row read twice, never one skipped.
/// [MEASURED 2026-12-03] leaning short (as first written) skipped a row on a PC that scrolls 25%
/// further than expected.
pub const LEAN_LONG: f32 = 0.25;

/// Correlation a found row needs; other rows within this of the best are a close call.
pub const ROW_MATCH_MIN: f32 = 0.85;
pub const ROW_MATCH_MARGIN: f32 = 0.08;

/// `v` minus its `2r+1` box blur: the fine detail only.
fn high_pass(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    // summed-area table for the blur
    let mut sat = vec![0f64; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = 0f64;
        for x in 0..w {
            row += v[y * w + x] as f64;
            sat[(y + 1) * (w + 1) + x + 1] = sat[y * (w + 1) + x + 1] + row;
        }
    }
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        let (y0, y1) = (y.saturating_sub(r), (y + r + 1).min(h));
        for x in 0..w {
            let (x0, x1) = (x.saturating_sub(r), (x + r + 1).min(w));
            let sum = sat[y1 * (w + 1) + x1] - sat[y0 * (w + 1) + x1] - sat[y1 * (w + 1) + x0] + sat[y0 * (w + 1) + x0];
            let n = ((y1 - y0) * (x1 - x0)) as f64;
            out[y * w + x] = v[y * w + x] - (sum / n) as f32;
        }
    }
    out
}


/// Gray copy of `rect` scaled to ~120 px tall (enough to register a scroll, fast to compare).
/// Returns (pixels row-major, width, height, px per sample).
pub fn grid_strip(frame: &Frame, rect: PxRect) -> (Vec<f32>, usize, usize, f32) {
    let (x0, y0, x1, y1) = rect.clamp_px(frame.width, frame.height);
    let k = (((y1 - y0) as f32) / 120.0).max(1.0);
    let (w, h) = (((x1 - x0) as f32 / k) as usize, ((y1 - y0) as f32 / k) as usize);
    let mut out = vec![0f32; w * h];
    for ty in 0..h {
        for tx in 0..w {
            let px = frame.pixel(x0 + (tx as f32 * k) as u32, y0 + (ty as f32 * k) as u32);
            out[ty * w + tx] = 0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32;
        }
    }
    (out, w, h, k)
}

/// How far (screen px) the grid content moved up between two strips of the same rect.
/// [MEASURED 2026-11-29, phone video] rows of gold crys look alike, so comparing the strips only
/// gives the shift modulo one row (matches at 124, 305, 488 px, all equally good), and a page
/// moves ~3.7 rows, leaving too little overlap to see the real one (669 px). So: the phase within
/// a row from the images, the number of whole rows from `expected` (the swipe falls short by about
/// a third of a row, well within half a row). 0 when the content didn't move (end of the list).
pub fn grid_shift(a: &(Vec<f32>, usize, usize, f32), b: &(Vec<f32>, usize, usize, f32), expected: f32, step: f32) -> f32 {
    let (pa, w, h, k) = (&a.0, a.1, a.2, a.3);
    let pb = &b.0;
    if w == 0 || h < 8 || b.1 != w || b.2 != h || step <= 0.0 {
        return 0.0;
    }
    let diff = |d: usize| {
        let rows = h - d;
        let mut sum = 0f32;
        for y in 0..rows {
            let ra = &pa[(y + d) * w..(y + d + 1) * w];
            let rb = &pb[y * w..(y + 1) * w];
            sum += ra.iter().zip(rb).map(|(p, q)| (p - q).abs()).sum::<f32>();
        }
        sum / (rows * w) as f32
    };
    // didn't move: the strips are (nearly) the same
    let still = diff(0);
    if still < 3.0 {
        return 0.0;
    }
    // best shift within one row and a bit (plenty of overlap), as the phase within a row
    let max_d = (((1.2 * step) / k) as usize).min(h / 2);
    let (mut best_d, mut best) = (0usize, still);
    for d in 1..=max_d {
        let v = diff(d);
        if v < best {
            best = v;
            best_d = d;
        }
    }
    let phase = (best_d as f32 * k).rem_euclid(step);
    // the whole rows from the expected distance, leaning long (a row read twice beats a row
    // skipped)
    let n = ((expected - phase) / step + LEAN_LONG).round().max(0.0);
    phase + n * step
}

/// Stock grid column centres, left to right.
/// [MEASURED 2026-11-29, `crys_reader layouts` on a 1080 px tall phone with a 111 px cutout,
/// 1920..2640 wide, plus the 1024x576 PC] the grid is centred in its area: its middle is
/// 375 ref px left of the safe area's centre, columns are 180 ref px apart, and one more column
/// fits per 180 ref px of safe width: n = floor((safe width - 1128) / 180) in ref px.
/// Measured: 1698 safe -> 3, 1818 -> 3, 1938 -> 4, 1998 -> 4, 2058 -> 5, 2118 -> 5, 2178 -> 5,
/// 2238 -> 6, 2298 -> 6, 2418 -> 7, PC 1920 -> 4. [UNCERTAIN] the 1128 is only pinned to
/// 1098..1158 by those widths.
pub fn grid_columns(layout: &Layout, _regions: &Regions) -> Vec<f32> {
    let s = layout.scale();
    let safe_ref = layout.safe_width() / s;
    let n = (((safe_ref - GRID_MIN_W) / GRID_STEP).floor() as i32).max(1) as usize;
    let centre = layout.safe_left + layout.safe_width() / 2.0 - GRID_CENTRE_LEFT * s;
    (0..n).map(|i| centre + (i as f32 - (n as f32 - 1.0) / 2.0) * GRID_STEP * s).collect()
}

const GRID_STEP: f32 = 180.0;
const GRID_MIN_W: f32 = 1128.0;
const GRID_CENTRE_LEFT: f32 = 375.0;

/// Is the ascension icon at (x, y) lit? [MEASURED 2026-11-29] lit icons are bright gold (mean
/// v 0.96, s 0.38), unlit ones dark gray (v 0.20, s ~0) whose hue is noise: v1's "not purple"
/// test counted all five unlit icons as lit when the art behind the panel was lighter (A0 read
/// as A5). Brightness alone separates them.
pub fn ascension_lit(frame: &Frame, layout: &Layout, x: f32, y: f32) -> (bool, crate::vision::Hsv) {
    let (_, _, hsv) = colour_around(frame, layout, x, y, 0.2);
    (hsv.v > 0.5, hsv)
}

/// "In Use" badge on the top-left corner of a Stock grid cell centred on (x, y).
/// [MEASURED PC 1024x576, 2026-11-29] red = the selected slot's own crys, blue = a crys in one of
/// this kioku's other slots. Clicking a blue one pops up "Currently set to another slot." which
/// blocks taps for a moment (the next cell got skipped); both are read with the equipped slots
/// anyway, so the scan skips badged cells. Badge mean saturation 0.29 (blue) / 0.52 (red), an
/// unbadged corner 0.07. Returns (badge, hsv).
/// Only the badge's lower half is sampled: after paging, the top row's badge can be half under
/// the grid's top edge (PC video, 2026-11-29). A badge is blue (hue ~212) or red (~0/360); the
/// gold selection ring around a clicked crys reaches into the same spot with similar saturation
/// (0.23) but a gold hue (~40), so the hue tells them apart.
pub fn in_use_badge(frame: &Frame, layout: &Layout, x: f32, y: f32) -> (bool, crate::vision::Hsv) {
    let r = PxRect { x0: x + layout.len(-76.0), y0: y + layout.len(-70.0), x1: x + layout.len(-24.0), y1: y + layout.len(-62.0) };
    let hsv = frame.mean_rgb(r).hsv();
    let badge_hue = hsv.h < 20.0 || hsv.h > 150.0;
    (hsv.s > 0.18 && hsv.v > 0.4 && badge_hue, hsv)
}

#[derive(Clone, Copy)]
enum List {
    Styles,
    Crys,
    Sub,
}

fn digit_runs(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            cur.push(c);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn last_number(s: &str) -> Option<u32> {
    digit_runs(s).pop().and_then(|d| d.parse().ok())
}

/// Python `difflib.SequenceMatcher(None, a, b).ratio()` (no junk heuristics; those only apply to
/// sequences of 200+ items).
pub fn sequence_ratio(a: &str, b: &str) -> f64 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let total = a.len() + b.len();
    if total == 0 {
        return 1.0;
    }
    2.0 * matching_chars(&a, &b, 0, a.len(), 0, b.len()) as f64 / total as f64
}

fn matching_chars(a: &[char], b: &[char], alo: usize, ahi: usize, blo: usize, bhi: usize) -> usize {
    // difflib find_longest_match: longest block, earliest in a, then earliest in b
    let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0usize);
    let mut j2len = vec![0usize; b.len() + 1];
    for i in alo..ahi {
        let mut new = vec![0usize; b.len() + 1];
        for j in blo..bhi {
            if a[i] == b[j] {
                let k = j2len[j] + 1;
                new[j + 1] = k;
                if k > bestsize {
                    besti = i + 1 - k;
                    bestj = j + 1 - k;
                    bestsize = k;
                }
            }
        }
        j2len = new;
    }
    if bestsize == 0 {
        return 0;
    }
    bestsize + matching_chars(a, b, alo, besti, blo, bestj) + matching_chars(a, b, besti + bestsize, ahi, bestj + bestsize, bhi)
}

/// Merge an existing output file (resume support).
pub fn load_result(json_text: &str) -> Map<String, Value> {
    match serde_json::from_str::<Value>(json_text) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

/// v1 `save_result` format: indent 2, sorted keys, UTF-8.
pub fn result_to_json(m: &Map<String, Value>) -> String {
    serde_json::to_string_pretty(&Value::Object(m.clone())).unwrap()
}

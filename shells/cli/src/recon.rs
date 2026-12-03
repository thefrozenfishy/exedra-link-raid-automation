//! `recon`: collect one screenshot per screen at the current resolution, for the screen tests.
//!
//! Set the resolution (phone: `adb shell wm size 1080x2400`, then restart the game, which only
//! lays itself out again on a fresh start), run `link_raid_automation recon --phone` and go
//! through the screens by hand. It never clicks. About twice a second it looks at the screen;
//! once a new picture has held still for a moment (not mid-animation) it reads which screen
//! that is, with every OCR read, and saves it to `recon/<w>x<h>/`:
//!
//! - `<STATE>.png` + `.log` the first time a screen is recognised (kept across runs: delete the
//!   file to take it again), `<STATE>__2.png`... for a clearly different picture read as the same
//!   screen (often a misread),
//! - `unknown_<n>.png` + `.log` for each different screen it doesn't recognise,
//! - `manual_<n>.png` + `.log` whenever Ctrl+Shift+P is pressed (any screen it skipped),
//! - `safe.txt`: the notch inset (left,right) it read with, which `check-screens` uses.
//!
//! The second pass labels them with the right screen (the native `debug/steps/` screenshots are
//! the answer key) and turns them into test fixtures, so every resolution is checked at once.

use crate::{backend, install_hotkeys, load_settings, new_shell, regions, save_frame, ts, Args, VERSION};
use lra_kernel::raid::{state_name, Lists, RaidBot};
use lra_kernel::settings::Settings;
use lra_kernel::vision::Frame;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// 32x18 grey thumbnail: enough to tell screens apart and to see the picture settle.
#[derive(Clone, PartialEq)]
struct Thumb(Vec<u8>);

const TW: u32 = 32;
const TH: u32 = 18;

fn thumb(f: &Frame) -> Thumb {
    let mut out = Vec::with_capacity((TW * TH) as usize);
    for ty in 0..TH {
        for tx in 0..TW {
            let (x0, x1) = (tx * f.width / TW, ((tx + 1) * f.width / TW).max(tx * f.width / TW + 1));
            let (y0, y1) = (ty * f.height / TH, ((ty + 1) * f.height / TH).max(ty * f.height / TH + 1));
            let (mut sum, mut n) = (0u64, 0u64);
            // every 4th pixel each way is plenty
            for y in (y0..y1.min(f.height)).step_by(4) {
                for x in (x0..x1.min(f.width)).step_by(4) {
                    let p = f.pixel(x, y);
                    sum += (p[0] as u64 * 3 + p[1] as u64 * 6 + p[2] as u64) / 10;
                    n += 1;
                }
            }
            out.push((sum / n.max(1)) as u8);
        }
    }
    Thumb(out)
}

/// Mean difference per thumbnail pixel.
fn diff(a: &Thumb, b: &Thumb) -> u32 {
    let total: u32 = a.0.iter().zip(&b.0).map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs()).sum();
    total / a.0.len().max(1) as u32
}

/// Still between two looks (half a second apart).
const STILL: u32 = 2;
/// The same screen as one already checked (a little animation, a counter ticking).
const SAME_SCREEN: u32 = 6;
/// Another picture under a screen name already saved: the same screen with other contents (a
/// different boss, other numbers) measured 0-15, different screens 8-50: errs towards keeping.
const DIFFERENT_SCREEN: u32 = 12;

fn next_free(dir: &PathBuf, prefix: &str) -> u32 {
    (1..).find(|n| !dir.join(format!("{prefix}_{n}.png")).exists()).unwrap()
}

pub fn cmd_recon(a: &Args) -> Result<(), String> {
    let mut settings = load_settings(&a.settings).unwrap_or_default();
    // no team names needed to tell screens apart
    if settings.resolve().is_err() {
        settings = Settings::default();
    }
    settings.general.debug_mode = true;
    let (b, layout) = backend(a, &settings.general.exe_name)?;
    let mut shell = new_shell(a, b, layout, a.debug, true)?;
    let snap = Arc::new(AtomicBool::new(false));
    install_hotkeys(&shell.stop.clone(), &shell.pause.clone(), &snap);
    let regions = regions(a)?;
    println!("Recon: go through the screens by hand; each new screen is saved once (never clicks).");
    println!("Ctrl+Shift+P saves the current screen anyway. Ctrl+Shift+Q or Ctrl+C to stop.");

    let mut prev: Option<Thumb> = None;
    let mut still = 0;
    let mut checked: Option<Thumb> = None;
    let mut unknowns: Vec<Thumb> = vec![];
    let mut saved_thumbs: std::collections::HashMap<String, Vec<Thumb>> = Default::default();
    let mut size = (0, 0);
    while !shell.stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(500));
        let f = match shell.grab() {
            Ok(f) => f,
            Err(e) => {
                println!("{} screenshot failed: {e}", ts());
                continue;
            }
        };
        if (f.width, f.height) != size {
            if size != (0, 0) {
                println!("{} the screen is {}x{} now: saving into that folder (restart the game after a resize)", ts(), f.width, f.height);
            }
            size = (f.width, f.height);
            unknowns.clear();
            saved_thumbs.clear();
            checked = None;
        }
        let t = thumb(&f);
        still = if prev.as_ref().is_some_and(|p| diff(p, &t) <= STILL) { still + 1 } else { 0 };
        prev = Some(t.clone());
        let forced = snap.swap(false, Ordering::Relaxed);
        if !forced && (still != 1 || checked.as_ref().is_some_and(|c| diff(c, &t) <= SAME_SCREEN)) {
            continue;
        }
        checked = Some(t.clone());

        let dir = PathBuf::from(format!("recon/{}x{}", f.width, f.height));
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        // the notch inset these were read with: check-screens reads them back the same way
        if let crate::Backend::Phone { safe, .. } = &shell.backend {
            let _ = std::fs::write(dir.join("safe.txt"), format!("{},{}\n", safe.0, safe.1));
        }
        let tmp_log = dir.join("_reading.log");
        shell.log = std::fs::File::create(&tmp_log).ok();
        let state = {
            let mut bot = RaidBot::new(&mut shell, regions.clone(), settings.clone(), Lists::default(), vec![], VERSION).map_err(|e| e.to_string())?;
            bot.current_state()
        };
        shell.log = None;
        let state = match state {
            Ok(s) => state_name(s).to_string(),
            Err(lra_kernel::platform::PlatformError::Stopped) => break,
            Err(e) => {
                println!("{} reading failed: {e}", ts());
                continue;
            }
        };
        let name = if forced {
            Some(format!("manual_{}", next_free(&dir, "manual")))
        } else if state == "NO_ACTION" {
            if unknowns.iter().any(|u| diff(u, &t) <= SAME_SCREEN) {
                None
            } else {
                unknowns.push(t.clone());
                Some(format!("unknown_{}", next_free(&dir, "unknown")))
            }
        } else if !dir.join(format!("{state}.png")).exists() {
            Some(state.clone())
        } else {
            // already have this screen: keep another only if it looks clearly different (a
            // screen misread as one already saved would otherwise vanish)
            let saved = saved_thumbs.entry(state.clone()).or_insert_with(|| {
                (1..)
                    .map(|n| if n == 1 { dir.join(format!("{state}.png")) } else { dir.join(format!("{state}__{n}.png")) })
                    .take_while(|p| p.exists())
                    .filter_map(|p| crate::load_frame(&p).ok().map(|f| thumb(&f)))
                    .collect()
            });
            if saved.iter().any(|u| diff(u, &t) <= DIFFERENT_SCREEN) {
                None
            } else {
                saved.push(t.clone());
                let n = (2..).find(|n| !dir.join(format!("{state}__{n}.png")).exists()).unwrap();
                Some(format!("{state}__{n}"))
            }
        };
        match name {
            Some(n) => {
                save_frame(&f, &dir.join(format!("{n}.png")))?;
                let _ = std::fs::rename(&tmp_log, dir.join(format!("{n}.log")));
                println!("{} {state}: saved {}/{n}.png", ts(), dir.display());
            }
            None => {
                let _ = std::fs::remove_file(&tmp_log);
                println!("{} {state} (already saved)", ts());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        let mut l = std::collections::HashMap::new();
        l.insert("manual_1.png".to_string(), "CRYS_SELECT_SCREEN".to_string());
        assert_eq!(expected(&l, "manual_1.png").as_deref(), Some("CRYS_SELECT_SCREEN"));
        assert_eq!(expected(&l, "HOST_SCREEN__2.png").as_deref(), Some("HOST_SCREEN"));
        assert_eq!(expected(&l, "NO_ACTION.png").as_deref(), Some("NO_ACTION"));
        assert_eq!(expected(&l, "unknown_3.png"), None);
    }

    #[test]
    fn thumbs() {
        let grey = Frame::new(64, 36, vec![100; 64 * 36 * 4]);
        let mut half = grey.clone();
        for i in 0..half.rgba.len() / 2 {
            half.rgba[i] = 250;
        }
        assert_eq!(diff(&thumb(&grey), &thumb(&grey.clone())), 0);
        assert!(diff(&thumb(&grey), &thumb(&half)) > SAME_SCREEN);
    }
}

// ------------------------------------------------------------------ the screen test

/// Every state name the bot can answer, for telling a labelled file from `unknown_3.png`.
fn is_state_name(s: &str) -> bool {
    s.chars().all(|c| c.is_ascii_uppercase() || c == '_') && s.len() > 3
}

/// The screen a screenshot should read as: `labels.txt` in its folder ("<file> <STATE>" lines,
/// `#` comments), else the file name up to `__` (`HOST_SCREEN.png`, `HOST_SCREEN__2.png`).
fn expected(labels: &std::collections::HashMap<String, String>, file: &str) -> Option<String> {
    if let Some(l) = labels.get(file) {
        return Some(l.clone());
    }
    let stem = file.trim_end_matches(".png");
    let stem = stem.split("__").next().unwrap_or(stem);
    is_state_name(stem).then(|| stem.to_string())
}

fn read_labels(dir: &std::path::Path) -> std::collections::HashMap<String, String> {
    let src = std::fs::read_to_string(dir.join("labels.txt")).unwrap_or_default();
    src.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter_map(|l| l.split_once(char::is_whitespace))
        .map(|(f, s)| (f.trim().to_string(), s.trim().to_string()))
        .collect()
}

/// `check-screens <folder>...`: read every screenshot (also in sub-folders, e.g. recon/) and
/// compare with the screen it should be. Exit code 1 when any is wrong.
pub fn cmd_check_screens(a: &Args) -> Result<(), String> {
    if a.pos.is_empty() {
        return Err("usage: check-screens <folder>... [--phone --safe N]".into());
    }
    let mut dirs: Vec<PathBuf> = a.pos.iter().map(PathBuf::from).collect();
    let mut files = vec![];
    while let Some(d) = dirs.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "png") {
                files.push(p);
            }
        }
    }
    files.sort();
    let mut settings = load_settings(&a.settings).unwrap_or_default();
    if settings.resolve().is_err() {
        settings = Settings::default();
    }
    let regions = regions(a)?;
    let (mut ok, mut wrong, mut skipped) = (0, 0, 0);
    let mut labels_for: std::collections::HashMap<PathBuf, std::collections::HashMap<String, String>> = Default::default();
    for p in files {
        let dir = p.parent().unwrap_or(std::path::Path::new(".")).to_path_buf();
        let labels = labels_for.entry(dir.clone()).or_insert_with(|| read_labels(&dir));
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        let Some(want) = expected(labels, &name) else {
            skipped += 1;
            continue;
        };
        let mut one = a.clone();
        one.image = Some(p.clone());
        if one.safe.is_none() {
            // recon's note of the notch inset the folder was taken with
            if let Ok(t) = std::fs::read_to_string(dir.join("safe.txt")) {
                one.safe = t.trim().split_once(',').and_then(|(l, r)| Some((l.trim().parse().ok()?, r.trim().parse().ok()?)));
                one.phone = true;
            }
        }
        let (b, layout) = backend(&one, &settings.general.exe_name)?;
        let mut shell = new_shell(&one, b, layout, false, true)?;
        // every read, kept next to the screenshot when it reads wrong (compare with recon's .log)
        let check_log = p.with_extension("check.log");
        shell.log = std::fs::File::create(&check_log).ok();
        lra_kernel::platform::Platform::log(
            &mut shell,
            lra_kernel::platform::LogLevel::Info,
            &format!("{}x{} {:?} safe {}/{}", layout.width, layout.height, layout.platform, layout.safe_left, layout.safe_right),
        );
        let mut s = settings.clone();
        s.general.debug_mode = true;
        let got = {
            let mut bot = RaidBot::new(&mut shell, regions.clone(), s, Lists::default(), vec![], VERSION).map_err(|e| e.to_string())?;
            bot.current_state().map(state_name).map_err(|e| e.to_string())?
        };
        shell.log = None;
        if got == want {
            ok += 1;
            let _ = std::fs::remove_file(&check_log);
        } else {
            wrong += 1;
            println!("WRONG {}: {got}, should be {want} (reads in {})", p.display(), check_log.display());
        }
    }
    println!("{ok} right, {wrong} wrong, {skipped} without a label");
    if wrong > 0 {
        return Err(format!("{wrong} screens read wrong"));
    }
    Ok(())
}

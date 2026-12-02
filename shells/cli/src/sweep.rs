//! `--phone --sweep`: check every screen at other screen shapes while the bot runs normally.
//!
//! The bot plays at the phone's own resolution (the tested one). The first time a run sees a
//! screen (the moment debug mode saves `debug/steps/<w>x<h>/<STATE>.png`), this resizes the
//! phone's screen with `adb shell wm size` to each other shape, lets the game lay itself out
//! again, reads the screen there with the same state check, and puts the resolution back before
//! the bot acts. Where a shape reads a different screen, its screenshot and the full read log
//! go to `sweep/<STATE>/`, next to the native screenshot, so all the drifting regions can be
//! fixed in one go. `sweep/summary.txt` lists every check.
//!
//! If the exe is killed mid-sweep the phone stays resized: `adb shell wm size reset`.

use crate::adb::Adb;
use crate::{now_ms, save_frame, ts, Backend, Ocr, Shell};
use lra_kernel::platform::{LogLevel, PResult, Platform, PlatformError};
use lra_kernel::raid::{state_name, Lists, RaidBot};
use lra_kernel::regions::Regions;
use lra_kernel::settings::Settings;
use lra_kernel::vision::Frame;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Screen shapes checked by default, long side / short side: 16:9 up to 22:9 (the tested range of
/// `layout::aspect_tested`), the phone's own shape left out.
const RATIOS: [f32; 6] = [16.0 / 9.0, 18.0 / 9.0, 19.5 / 9.0, 20.0 / 9.0, 21.0 / 9.0, 22.0 / 9.0];

/// After the screen has the new size and stopped changing, a little longer for the game's UI.
const SETTLE_MS: u64 = 1500;
/// Longest wait for the game to show the new size.
const RESIZE_TIMEOUT_MS: u64 = 15000;

pub struct Sweep {
    /// `wm size` arguments, in the phone's natural (usually portrait) orientation
    sizes: Vec<(u32, u32)>,
    regions: Regions,
    settings: Settings,
    notch_px: f32,
}

/// Puts the phone's resolution back however the sweep ends (error, stop).
struct Restore<'a>(&'a Adb);

impl Drop for Restore<'_> {
    fn drop(&mut self) {
        let _ = self.0.shell("wm size reset");
    }
}

fn physical_size(adb: &Adb) -> Result<(u32, u32), String> {
    let out = adb.shell("wm size")?;
    let line = out.lines().find(|l| l.contains("Physical size:")).ok_or(format!("`wm size` said {out:?}"))?;
    let v = line.split(':').nth(1).unwrap_or("").trim();
    let (w, h) = v.split_once('x').ok_or(format!("`wm size` said {out:?}"))?;
    Ok((w.trim().parse().map_err(|_| format!("bad size {v}"))?, h.trim().parse().map_err(|_| format!("bad size {v}"))?))
}

impl Sweep {
    pub fn new(adb: &Adb, sizes: Option<Vec<(u32, u32)>>, regions: Regions, settings: Settings, notch_px: f32) -> Result<Sweep, String> {
        // start from the phone's own size (a run killed mid-sweep leaves it resized)
        adb.shell("wm size reset")?;
        let (pw, ph) = physical_size(adb)?;
        let sizes = sizes.unwrap_or_else(|| default_sizes(pw, ph));
        Ok(Sweep { sizes, regions, settings, notch_px })
    }

    pub fn describe(&self) -> String {
        self.sizes.iter().map(|(w, h)| format!("{w}x{h}")).collect::<Vec<_>>().join(", ")
    }

    /// Read `state`'s screen at every other size. Only [`PlatformError::Stopped`] stops the bot;
    /// anything else is logged and the run goes on.
    pub fn check(&mut self, sh: &mut Shell, adb: &Adb, state: &str, native: &Frame) -> PResult<()> {
        if state == "NO_ACTION" {
            return Ok(());
        }
        sh.log(LogLevel::Info, &format!("sweep: checking {state} at {}", self.describe()));
        let r = self.check_all(sh, adb, state, native);
        // back to the phone's own size and wait for the game before the bot acts again
        let _ = adb.shell("wm size reset");
        if let Err(e) = wait_for_size(sh, adb, native.width, native.height) {
            sh.log(LogLevel::Warn, &format!("sweep: {e}"));
        }
        match r {
            Err(PlatformError::Stopped) => Err(PlatformError::Stopped),
            Err(e) => {
                sh.log(LogLevel::Warn, &format!("sweep: {state}: {e}"));
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }

    fn check_all(&mut self, sh: &mut Shell, adb: &Adb, state: &str, native: &Frame) -> PResult<()> {
        let _restore = Restore(adb);
        let dir = PathBuf::from(format!("sweep/{state}"));
        let mut wrong = 0;
        for &(w, h) in &self.sizes.clone() {
            sh.stopped()?;
            adb.shell(&format!("wm size {w}x{h}")).map_err(PlatformError::Other)?;
            // the game is landscape: the long side is the width
            let (fw, fh) = (w.max(h), w.min(h));
            let frame = match wait_for_size(sh, adb, fw, fh) {
                Ok(f) => f,
                Err(PlatformError::Stopped) => return Err(PlatformError::Stopped),
                Err(e) => {
                    sh.log(LogLevel::Warn, &format!("sweep: {state} at {fw}x{fh}: {e}"));
                    summary(state, fw, fh, &format!("skipped ({e})"));
                    continue;
                }
            };
            let (got, log_path) = self.read_state(sh, adb, &dir, fw, fh)?;
            let ok = got == state;
            summary(state, fw, fh, if ok { "ok".into() } else { format!("read as {got}") }.as_str());
            if ok {
                let _ = std::fs::remove_file(&log_path);
                sh.log(LogLevel::Info, &format!("sweep: {state} at {fw}x{fh}: ok"));
            } else {
                wrong += 1;
                sh.log(LogLevel::Warn, &format!("sweep: {state} at {fw}x{fh} read as {got}, saved in {}", dir.display()));
                // what was on screen while reading (the frame the read started from is the same
                // still screen; a fresh one in case it moved on)
                let shot = adb.screencap().unwrap_or(frame);
                let _ = save_frame(&shot, &dir.join(format!("{fw}x{fh}.png")));
            }
        }
        if wrong > 0 {
            let _ = save_frame(native, &dir.join(format!("native_{}x{}.png", native.width, native.height)));
        }
        Ok(())
    }

    /// The state check at the current size, with its own read log (every OCR read).
    fn read_state(&self, sh: &Shell, adb: &Adb, dir: &Path, fw: u32, fh: u32) -> PResult<(String, PathBuf)> {
        std::fs::create_dir_all(dir).ok();
        let log_path = dir.join(format!("{fw}x{fh}.log"));
        let inset = adb.cutout_inset().unwrap_or(0.0);
        let mut sub = Shell {
            hooks: None,
            backend: Backend::Phone { adb: adb.clone(), safe: (inset, inset) },
            ocr: Some(Ocr::new().map_err(PlatformError::Other)?),
            layout: sh.layout,
            notch_px: self.notch_px,
            sleep_mult: 1.0,
            stop: sh.stop.clone(),
            pause: Arc::new(AtomicBool::new(false)),
            log: std::fs::File::create(&log_path).ok(),
            debug: false,
            dry_run: true,
            sweep: None,
        };
        sub.log(LogLevel::Info, &format!("{fw}x{fh}, safe area {inset}"));
        let mut s = self.settings.clone();
        s.general.debug_mode = true; // every read in the log file
        let mut bot = RaidBot::new(&mut sub, self.regions.clone(), s, Lists::default(), vec![], crate::VERSION)?;
        let got = state_name(bot.current_state()?).to_string();
        drop(bot);
        sub.log(LogLevel::Info, &format!("state: {got}"));
        Ok((got, log_path))
    }
}

/// `wm size` arguments for every ratio in [`RATIOS`] but the phone's own, keeping its short side.
fn default_sizes(pw: u32, ph: u32) -> Vec<(u32, u32)> {
    let (short, long) = (pw.min(ph), pw.max(ph));
    let own = long as f32 / short as f32;
    RATIOS
        .iter()
        .filter(|r| (*r - own).abs() > 0.05)
        .map(|r| {
            let l = ((short as f32 * r) / 2.0).round() as u32 * 2;
            if pw < ph {
                (short, l)
            } else {
                (l, short)
            }
        })
        .collect()
}

/// Poll the screen until it is `w`x`h` and two shots in a row look the same, then settle.
fn wait_for_size(sh: &Shell, adb: &Adb, w: u32, h: u32) -> PResult<Frame> {
    let end = Instant::now() + Duration::from_millis(RESIZE_TIMEOUT_MS);
    let mut last: Option<Frame> = None;
    let mut seen = (0, 0);
    while Instant::now() < end {
        sh.stopped()?;
        std::thread::sleep(Duration::from_millis(400));
        let f = adb.screencap().map_err(PlatformError::NoGame)?;
        seen = (f.width, f.height);
        if (f.width, f.height) != (w, h) {
            last = None;
            continue;
        }
        if last.as_ref().is_some_and(|l| same(l, &f)) {
            std::thread::sleep(Duration::from_millis(SETTLE_MS));
            sh.stopped()?;
            return adb.screencap().map_err(PlatformError::NoGame);
        }
        last = Some(f);
    }
    Err(PlatformError::Other(format!(
        "the screen didn't settle at {w}x{h} (last {}x{}); does the game follow `wm size` without a restart?",
        seen.0, seen.1
    )))
}

/// Near-identical frames (sampled): the game has finished laying out.
fn same(a: &Frame, b: &Frame) -> bool {
    if (a.width, a.height) != (b.width, b.height) || a.rgba.len() != b.rgba.len() {
        return false;
    }
    let step = 4 * 211;
    let (mut n, mut diff) = (0u64, 0u64);
    for i in (0..a.rgba.len()).step_by(step) {
        diff += (a.rgba[i] as i32 - b.rgba[i] as i32).unsigned_abs() as u64;
        n += 1;
    }
    n > 0 && diff / n < 6
}

fn summary(state: &str, w: u32, h: u32, what: &str) {
    std::fs::create_dir_all("sweep").ok();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("sweep/summary.txt") {
        let _ = writeln!(f, "{} {} {state} {w}x{h}: {what}", lra_kernel::raid::stamp(now_ms()), ts());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_skip_own_shape() {
        // 2340x1080 is 19.5:9
        assert_eq!(default_sizes(1080, 2340), vec![(1080, 1920), (1080, 2160), (1080, 2400), (1080, 2520), (1080, 2640)]);
        assert_eq!(default_sizes(2400, 1080)[0], (1920, 1080));
    }

    #[test]
    fn same_frames() {
        let a = Frame::new(10, 10, vec![100; 400]);
        assert!(same(&a, &a.clone()));
        assert!(!same(&a, &Frame::new(10, 10, vec![200; 400])));
        assert!(!same(&a, &Frame::new(5, 20, vec![100; 400])));
    }
}

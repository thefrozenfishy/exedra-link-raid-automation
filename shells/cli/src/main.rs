#![cfg_attr(windows, windows_subsystem = "windows")]
//! link_raid_automation: the link raid bot on the PC game window (or a phone over adb), driven
//! by the shared kernel (`lra_kernel::raid`, a 1:1 port of link_raid_automation.py).
//!
//! Usage: open the game and start the exe. The app shows every setting (stored in
//! `link-raid-automation-settings.ini`, the same file as the Python version); Start shrinks it to
//! a bubble on top of the game, click the bubble to get back. Same hotkeys as before:
//!   Ctrl+Shift+Q stop, Ctrl+Shift+E pause / resume, Ctrl+Shift+P debug screenshot.
//!
//!   link_raid_automation                                        the app (default; opens in the tool
//!                                                                 used last: link raid or crys reader)
//!   link_raid_automation --console [--debug] [--settings <ini>]   run the bot without the app
//!   link_raid_automation --phone [--serial <id>] [--safe <l>,<r>] [--notch-px <n>]   on a phone over adb
//!   link_raid_automation --phone --sweep [--sweep-sizes 1080x1920,1080x2640]
//!       run normally, and the first time each screen shows up, also read it at the other screen
//!       shapes (adb `wm size`, restored after); screens read wrong go to sweep/<STATE>/
//!
//! Checking screens without clicking anything:
//!   link_raid_automation state [--phone] [--loop] [--image f]   which screen the bot thinks it is on
//!   link_raid_automation screenshot [--phone] [out.png]         save what the bot sees
//!   link_raid_automation overlay [--phone] [--image f] [out.png]   draw every region it reads
//!   link_raid_automation check-phone                            phone connection, capture, safe area
//!   link_raid_automation ocr <region> --image f [--phone --safe N]   how OCR reads one region, in a few variants
//!   --regions <override.toml>   move regions without rebuilding
//!
//! The crys reader (the old crys_reader.exe) has its own command line after `crys`:
//!   link_raid_automation crys --help

mod adb;
mod app;
mod sweep;
mod crys_reader;
mod gui;
#[cfg(windows)]
mod window;
#[cfg(windows)]
mod winocr;

use adb::Adb;
use lra_kernel::layout::{list_swipes, Layout, Platform as Os, PxRect};
use lra_kernel::names::parse_name_list;
use lra_kernel::platform::{Action, LogLevel, OcrRequest, PResult, Platform, PlatformError};
use lra_kernel::raid::{self, state_name, Lists, RaidBot};
use lra_kernel::regions::Regions;
use lra_kernel::settings::{complete_legacy_ini, Settings};
use lra_kernel::vision::Frame;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Replaced by the release workflow ("v<run number>", same scheme as the Python exe).
pub const VERSION: &str = "vDEV";

pub const SETTINGS_FILE: &str = "link-raid-automation-settings.ini";

/// Phone only: list distance of one v1 wheel notch, in reference px. [UNVERIFIED on mobile]
/// Tune with a recording of the join list (`state --phone --loop` while scrolling).
const DEFAULT_NOTCH_PX: f32 = 60.0;

#[derive(Clone)]
pub struct Args {
    cmd: Option<String>,
    pos: Vec<String>,
    phone: bool,
    serial: Option<String>,
    safe: Option<(f32, f32)>,
    notch_px: f32,
    regions_override: Option<PathBuf>,
    settings: PathBuf,
    image: Option<PathBuf>,
    debug: bool,
    looped: bool,
    console: bool,
    sweep: bool,
    sweep_sizes: Option<Vec<(u32, u32)>>,
}

const COMMANDS: [&str; 5] = ["state", "screenshot", "overlay", "check-phone", "ocr"];

fn parse_args() -> Result<Args, String> {
    parse_args_from(std::env::args().skip(1).collect())
}

pub fn parse_args_from(args: Vec<String>) -> Result<Args, String> {
    let mut a = Args {
        cmd: None,
        pos: vec![],
        phone: false,
        serial: None,
        safe: None,
        notch_px: DEFAULT_NOTCH_PX,
        regions_override: None,
        settings: SETTINGS_FILE.into(),
        image: None,
        debug: false,
        looped: false,
        console: false,
        sweep: false,
        sweep_sizes: None,
    };
    let mut it = args.into_iter();
    while let Some(x) = it.next() {
        let mut val = |name: &str| it.next().ok_or(format!("{name} needs a value"));
        match x.as_str() {
            c if a.cmd.is_none() && a.pos.is_empty() && COMMANDS.contains(&c) => a.cmd = Some(c.into()),
            "--phone" => a.phone = true,
            "--serial" => {
                a.serial = Some(val("--serial")?);
                a.phone = true;
            }
            "--safe" => {
                let v = val("--safe")?;
                let (l, r) = v.split_once(',').ok_or("--safe takes left,right")?;
                a.safe = Some((l.trim().parse().map_err(|_| "bad --safe")?, r.trim().parse().map_err(|_| "bad --safe")?));
            }
            "--notch-px" => a.notch_px = val("--notch-px")?.parse().map_err(|_| "bad --notch-px")?,
            "--regions" => a.regions_override = Some(val("--regions")?.into()),
            "--settings" => a.settings = val("--settings")?.into(),
            "--image" => a.image = Some(val("--image")?.into()),
            "--debug" => a.debug = true,
            "--loop" => a.looped = true,
            "--console" => a.console = true,
            "--sweep" => a.sweep = true,
            "--sweep-sizes" => {
                let v = val("--sweep-sizes")?;
                let mut out = vec![];
                for p in v.split(',') {
                    let (w, h) = p.trim().split_once('x').ok_or("--sweep-sizes takes WxH,WxH,...")?;
                    out.push((w.parse().map_err(|_| "bad --sweep-sizes")?, h.parse().map_err(|_| "bad --sweep-sizes")?));
                }
                a.sweep_sizes = Some(out);
                a.sweep = true;
            }
            "-h" | "--help" => {
                println!("{}", include_str!("main.rs").lines().take_while(|l| l.starts_with("//!")).map(|l| l.trim_start_matches("//!").trim_start_matches(' ')).collect::<Vec<_>>().join("\n"));
                std::process::exit(0);
            }
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            _ => a.pos.push(x),
        }
    }
    if a.cmd.is_none() && !a.pos.is_empty() {
        return Err(format!("unknown command {:?}", a.pos[0]));
    }
    if a.sweep && !a.phone {
        return Err("--sweep resizes a phone screen: add --phone".into());
    }
    Ok(a)
}

// ------------------------------------------------------------------ OCR

enum Ocr {
    #[cfg(windows)]
    Windows(winocr::WinOcr),
    #[allow(dead_code)]
    None(std::convert::Infallible),
}

impl Ocr {
    fn new() -> Result<Ocr, String> {
        #[cfg(windows)]
        {
            return winocr::WinOcr::new().map(Ocr::Windows);
        }
        #[allow(unreachable_code)]
        Err("no OCR engine: text reading needs Windows' built-in OCR".into())
    }
    #[allow(unused_variables)]
    fn run(&self, img: &Frame, req: &OcrRequest) -> Result<String, String> {
        match self {
            #[cfg(windows)]
            Ocr::Windows(w) => w.ocr(img, req),
            Ocr::None(n) => match *n {},
        }
    }
}

// ------------------------------------------------------------------ platform

enum Backend {
    Phone { adb: Adb, safe: (f32, f32) },
    /// A saved screenshot (`--image`): read-only commands.
    Image(Frame),
    #[cfg(windows)]
    Window(window::GameWindow),
}

/// What the app wants to hear from a run.
pub trait Hooks: Send + Sync {
    /// Every log line (the app shows info and up, and the current screen).
    fn status(&self, level: LogLevel, msg: &str);
    /// Around every click/scroll: `true` = let mouse input pass through the app window.
    fn input(&self, through: bool);
}

struct Shell {
    hooks: Option<Arc<dyn Hooks>>,
    backend: Backend,
    ocr: Option<Ocr>,
    layout: Layout,
    notch_px: f32,
    /// v1 SLEEP_MULT, for the 0.1 s pause between wheel notches
    sleep_mult: f32,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    log: Option<std::fs::File>,
    debug: bool,
    /// `state` / `overlay`: never click.
    dry_run: bool,
    /// `--sweep`: read each new screen at the other screen shapes too
    sweep: Option<sweep::Sweep>,
}

fn ts() -> String {
    let s = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    format!("{:02}:{:02}:{:02}Z", (s / 3600) % 24, (s / 60) % 60, s % 60)
}

fn perr(e: String) -> PlatformError {
    PlatformError::Other(e)
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
}

impl Shell {
    /// Stop check, and the pause point: while paused, wait here (stop still works).
    /// v1 `if not running: continue` at the top of the loop.
    fn stopped(&self) -> PResult<()> {
        while self.pause.load(Ordering::Relaxed) && !self.stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
        if self.stop.load(Ordering::Relaxed) {
            Err(PlatformError::Stopped)
        } else {
            Ok(())
        }
    }

    fn grab(&self) -> PResult<Frame> {
        match &self.backend {
            Backend::Phone { adb, .. } => adb.screencap().map_err(PlatformError::NoGame),
            Backend::Image(f) => Ok(f.clone()),
            #[cfg(windows)]
            Backend::Window(w) => {
                w.park_if_over();
                w.capture().map_err(PlatformError::NoGame)
            }
        }
    }
}

impl Platform for Shell {
    fn capture(&mut self) -> PResult<Frame> {
        self.stopped()?;
        self.grab()
    }

    fn ocr(&mut self, img: &Frame, req: &OcrRequest) -> PResult<String> {
        self.stopped()?;
        let o = self.ocr.as_ref().ok_or_else(|| perr("no OCR engine".into()))?;
        o.run(img, req).map_err(perr)
    }

    fn act(&mut self, action: Action) -> PResult<()> {
        self.stopped()?;
        if self.dry_run {
            self.log(LogLevel::Debug, &format!("(not clicking) {action:?}"));
            return Ok(());
        }
        match &self.backend {
            #[cfg(windows)]
            Backend::Window(w) => {
                if let Some(h) = &self.hooks {
                    h.input(true);
                }
                let r = match action {
                    Action::Tap { x, y } => w.click(x, y),
                    Action::Back { x, y } => w.right_click(x, y),
                    Action::Scroll { x, y, notches, .. } => w.scroll(x, y, notches, (100.0 * self.sleep_mult) as u64, true),
                    Action::Fling { .. } => Err("fling is phone only".into()),
                };
                if let Some(h) = &self.hooks {
                    h.input(false);
                }
                r.map_err(perr)
            }
            Backend::Phone { adb, .. } => match action {
                Action::Tap { x, y } => adb.tap(x, y).map_err(perr),
                Action::Back { .. } => adb.back().map_err(perr),
                Action::Fling { x, y0, y1 } => adb.drag(x, y0, y1, 150).map_err(perr),
                Action::Scroll { x, y, notches, to_end } => {
                    for sw in list_swipes(&self.layout, x, y, notches, to_end, self.notch_px) {
                        self.stopped()?;
                        adb.drag(sw.x, sw.y0, sw.y1, 800).map_err(perr)?;
                    }
                    Ok(())
                }
            },
            Backend::Image(_) => Ok(()),
        }
    }

    fn sleep(&mut self, ms: u64) -> PResult<()> {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            self.stopped()?;
            std::thread::sleep(Duration::from_millis(50).min(end - Instant::now()));
        }
        Ok(())
    }

    fn now_ms(&self) -> i64 {
        now_ms()
    }

    fn log(&mut self, level: LogLevel, msg: &str) {
        let line = format!("{} {:?} {}", ts(), level, msg);
        if level != LogLevel::Debug || self.debug {
            println!("{line}");
        }
        // the app's log pane gets what the console gets: debug lines only in debug mode
        if let Some(h) = &self.hooks {
            if level != LogLevel::Debug || self.debug {
                h.status(level, msg);
            }
        }
        if let Some(f) = &mut self.log {
            let _ = writeln!(f, "{line}");
        }
    }

    /// v1 saved into `<tag>/<time>.png` (gold_drops, ex_drops, daily_reward, continue, ...).
    fn save_screenshot(&mut self, frame: &Frame, tag: &str) -> PResult<()> {
        if tag.ends_with(".png") {
            // a fixed file (debug step screenshots): replaced each time
            if let Some(dir) = Path::new(tag).parent() {
                std::fs::create_dir_all(dir).ok();
            }
            save_frame(frame, Path::new(tag)).map_err(perr)?;
            // a screen seen for the first time this run (`save_step`): check the other shapes
            if tag.starts_with("debug/steps/") {
                if let (Some(mut sw), Backend::Phone { adb, .. }) = (self.sweep.take(), &self.backend) {
                    let state = Path::new(tag).file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
                    let adb = adb.clone();
                    let r = sw.check(self, &adb, &state, frame);
                    self.sweep = Some(sw);
                    return r;
                }
            }
            return Ok(());
        }
        std::fs::create_dir_all(tag).ok();
        save_frame(frame, &PathBuf::from(format!("{tag}/{}.png", raid::stamp(now_ms())))).map_err(perr)
    }

    fn layout(&mut self) -> PResult<Layout> {
        // v1 `setup_text_locations`: re-read the window size (the user may resize it)
        let l = match &self.backend {
            #[cfg(windows)]
            Backend::Window(w) => {
                let (_, _, cw, ch) = w.client_rect().map_err(PlatformError::NoGame)?;
                Layout::new(cw, ch, Os::Pc)
            }
            Backend::Phone { safe, .. } => {
                let f = self.grab()?;
                Layout::new(f.width, f.height, Os::Mobile).with_safe_area(safe.0, safe.1)
            }
            Backend::Image(f) => self_layout_for_image(f, self.layout.platform),
        };
        self.layout = l;
        Ok(l)
    }

    fn http_get(&mut self, url: &str) -> Option<String> {
        http_get(url)
    }

    /// v1: `subprocess.run([exe, "--auto", "--filename", name], check=True)`. The crys reader is
    /// part of this exe now (`crys --auto ...`); the old `crys_reader_exe_name` setting is ignored.
    fn run_crys_reader(&mut self, _exe: &str, name: &str) -> PResult<()> {
        if matches!(self.backend, Backend::Phone { .. }) {
            return Err(perr("the crys reader runs on the phone itself there (crys reader app)".into()));
        }
        std::fs::create_dir_all("crys_export").ok();
        let me = std::env::current_exe().map_err(|e| perr(format!("can't find this exe: {e}")))?;
        let st = std::process::Command::new(&me)
            .args(["crys", "--auto", "--filename", name])
            .status()
            .map_err(|e| perr(format!("{}: {e}", me.display())))?;
        if st.success() {
            Ok(())
        } else {
            Err(perr(format!("the crys reader exited with {st}")))
        }
    }
}

fn self_layout_for_image(f: &Frame, platform: Os) -> Layout {
    Layout::new(f.width, f.height, platform)
}

pub fn http_get(url: &str) -> Option<String> {
    // curl.exe ships with Windows 10+.
    let mut cmd = std::process::Command::new("curl");
    cmd.args(["-fsSL", "--max-time", "10", "-H", "User-Agent: exedra-link-raid-automation", url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn save_frame(f: &Frame, path: &Path) -> Result<(), String> {
    image::RgbaImage::from_raw(f.width, f.height, f.rgba.clone()).ok_or("bad frame")?.save(path).map_err(|e| e.to_string())
}

fn load_frame(path: &Path) -> Result<Frame, String> {
    let img = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?.to_rgba8();
    Ok(Frame::new(img.width(), img.height(), img.into_raw()))
}

// ------------------------------------------------------------------ setup

fn connect_phone(a: &Args) -> Result<Adb, String> {
    let adb = Adb::new(a.serial.clone());
    let devs = adb.devices()?;
    match (devs.len(), &a.serial) {
        (0, _) => Err("No phone found. Enable USB debugging, plug in, run `adb devices` and accept the prompt on the phone.".into()),
        (1, None) => Ok(Adb::new(Some(devs[0].clone()))),
        (_, Some(_)) => Ok(adb),
        _ => Err(format!("Several devices: {devs:?}. Pick one with --serial.")),
    }
}

#[cfg(windows)]
fn pc_backend(title: &str) -> Result<(Backend, Layout), String> {
    window::make_dpi_aware();
    let w = window::GameWindow::find(title)?;
    let (_, _, cw, ch) = w.client_rect()?;
    let aspect = cw as f32 / ch.max(1) as f32;
    if (aspect - 16.0 / 9.0).abs() > 0.03 {
        println!("WARNING: the game window is {cw}x{ch}, not 16:9. Positions are made for a 16:9 window.");
    }
    println!("Found \"{}\" ({cw}x{ch})", w.title());
    Ok((Backend::Window(w), Layout::new(cw, ch, Os::Pc)))
}

#[cfg(not(windows))]
fn pc_backend(_: &str) -> Result<(Backend, Layout), String> {
    Err("Driving the PC game window only works on Windows. Use --phone or --image.".into())
}

fn backend(a: &Args, title: &str) -> Result<(Backend, Layout), String> {
    if let Some(p) = &a.image {
        let f = load_frame(p)?;
        let os = if a.phone { Os::Mobile } else { Os::Pc };
        let mut l = Layout::new(f.width, f.height, os);
        if let Some((sl, sr)) = a.safe {
            l = l.with_safe_area(sl, sr);
        }
        return Ok((Backend::Image(f), l));
    }
    if a.phone {
        let adb = connect_phone(a)?;
        let safe = a.safe.unwrap_or_else(|| {
            let inset = adb.cutout_inset().unwrap_or(0.0);
            (inset, inset)
        });
        let f = adb.screencap()?;
        if f.height > f.width {
            return Err("The phone screen is portrait. Open the game (landscape) first.".into());
        }
        println!("Phone {} ({}x{}, safe area {}/{})", adb.serial.clone().unwrap_or_default(), f.width, f.height, safe.0, safe.1);
        let l = Layout::new(f.width, f.height, Os::Mobile).with_safe_area(safe.0, safe.1);
        return Ok((Backend::Phone { adb, safe }, l));
    }
    pc_backend(title)
}

fn regions(a: &Args) -> Result<Regions, String> {
    let mut r = lra_kernel::regions::builtin();
    if let Some(p) = &a.regions_override {
        let src = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
        let n = r.apply_overrides(&src).map_err(|e| format!("{}: {e}", p.display()))?;
        println!("applied {n} region overrides from {}", p.display());
    }
    Ok(r)
}

/// v1 reads the ini, fills in every missing key and writes it back.
fn load_settings(path: &Path) -> Result<Settings, String> {
    let src = std::fs::read_to_string(path).unwrap_or_default();
    let full = complete_legacy_ini(&src);
    if full != src {
        std::fs::write(path, &full).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    let s = Settings::from_legacy_ini(&full).map_err(|e| format!("{}: {}", path.display(), e.0))?;
    s.resolve().map_err(|e| format!("{}: {}", path.display(), e.0))?;
    Ok(s)
}

/// v1 friends.txt / hates.txt (created empty if missing) and the community list online.
fn load_lists(s: &Settings, log: &mut impl FnMut(LogLevel, String)) -> Lists {
    let read = |name: &str| {
        if !Path::new(name).exists() {
            let _ = std::fs::write(name, "");
        }
        parse_name_list(&std::fs::read_to_string(name).unwrap_or_default())
    };
    let mut lists = Lists { friends: read("friends.txt"), hates: read("hates.txt"), community: vec![] };
    if s.general.join_community {
        match http_get(raid::COMMUNITY_URL) {
            Some(t) => lists.community = parse_name_list(&t),
            None => log(LogLevel::Error, "Failed to fetch community members list.".into()),
        }
    }
    lists
}

/// v1 `fetch_boss_schedule`: the dev build reads the local file, releases fetch it.
fn load_schedule(log: &mut impl FnMut(LogLevel, String)) -> Vec<raid::BossEntry> {
    let src = if VERSION == "vDEV" && Path::new("boss_schedule.json").exists() {
        log(LogLevel::Info, "Running DEV version, fetching local bosses".into());
        std::fs::read_to_string("boss_schedule.json").ok()
    } else {
        http_get(raid::BOSS_SCHEDULE_URL)
    };
    match src {
        Some(s) => {
            let v = raid::parse_boss_schedule(&s);
            log(LogLevel::Info, format!("Fetched boss schedule with {} entries", v.len()));
            v
        }
        None => {
            log(LogLevel::Warn, "Could not fetch boss schedule, falling back to config.".into());
            vec![]
        }
    }
}

/// v1 `check_git_version_match`.
fn check_version(log: &mut impl FnMut(LogLevel, String)) {
    if VERSION == "vDEV" {
        return;
    }
    let Some(body) = http_get(raid::RELEASES_URL) else { return };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else { return };
    let Some(tag) = v.get("tag_name").and_then(|t| t.as_str()) else { return };
    let latest = format!("v{}", tag.trim_start_matches("version-"));
    if latest != VERSION {
        log(
            LogLevel::Warn,
            format!(
                "You are running {VERSION}, the latest is {latest}: https://github.com/thefrozenfishy/exedra-link-raid-automation/releases/latest"
            ),
        );
    }
}

fn open_log(debug: bool) -> Option<std::fs::File> {
    if !debug {
        return None;
    }
    std::fs::create_dir_all("debug/logs").ok();
    std::fs::File::create(format!("debug/logs/{}.log", raid::stamp(now_ms()))).ok()
}

/// Ctrl+Shift+Q stop, Ctrl+Shift+E pause/resume, Ctrl+Shift+P debug screenshot (PC); Ctrl+C stop.
pub fn install_hotkeys(stop: &Arc<AtomicBool>, pause: &Arc<AtomicBool>, snap: &Arc<AtomicBool>) {
    let s = stop.clone();
    ctrlc::set_handler(move || s.store(true, Ordering::Relaxed)).ok();
    #[cfg(windows)]
    {
        let (s, p, sn) = (stop.clone(), pause.clone(), snap.clone());
        std::thread::spawn(move || {
            let mut held = [false; 3];
            while !s.load(Ordering::Relaxed) {
                let now = [window::hotkey_down('q'), window::hotkey_down('e'), window::hotkey_down('p')];
                if now[0] {
                    s.store(true, Ordering::Relaxed);
                }
                if now[1] && !held[1] {
                    let paused = !p.load(Ordering::Relaxed);
                    println!("{} Info {}", ts(), if paused { "Pausing" } else { "Resuming" });
                    p.store(paused, Ordering::Relaxed);
                }
                if now[2] && !held[2] {
                    sn.store(true, Ordering::Relaxed);
                }
                held = now;
                std::thread::sleep(Duration::from_millis(50));
            }
        });
    }
    #[cfg(not(windows))]
    let _ = (pause, snap);
}

fn new_shell(a: &Args, backend: Backend, layout: Layout, debug: bool, dry_run: bool) -> Result<Shell, String> {
    Ok(Shell {
        hooks: None,
        backend,
        ocr: Some(Ocr::new()?),
        layout,
        notch_px: a.notch_px,
        sleep_mult: 1.0,
        stop: Arc::new(AtomicBool::new(false)),
        pause: Arc::new(AtomicBool::new(false)),
        log: open_log(debug),
        debug,
        dry_run,
        sweep: None,
    })
}

// ------------------------------------------------------------------ overlay drawing

/// Every region the bot reads drawn on a frame (v1 `take_debug_screencap`): rects cyan (crys
/// ones green), tap points as filled dots, row regions for each row.
fn draw_regions(f: &Frame, layout: &Layout, regions: &Regions) -> image::RgbaImage {
    use imageproc::drawing::{draw_filled_circle_mut, draw_hollow_rect_mut};
    use imageproc::rect::Rect;
    let mut img = image::RgbaImage::from_raw(f.width, f.height, f.rgba.clone()).unwrap();
    let names: Vec<String> = regions.names().map(String::from).collect();
    for name in names {
        let d = regions.def(&name).unwrap();
        let colour = if name.starts_with("crys_") { image::Rgba([0, 255, 0, 255]) } else { image::Rgba([0, 255, 255, 255]) };
        if d.point.is_some() {
            let (x, y) = regions.tap_point(layout, &name).unwrap();
            draw_filled_circle_mut(&mut img, (x as i32, y as i32), 5, image::Rgba([255, 0, 255, 255]));
            continue;
        }
        let rows = d.count.max(1);
        for i in 0..rows {
            let r: PxRect = if d.count > 1 { regions.row(layout, &name, i).unwrap() } else { regions.rect(layout, &name).unwrap() };
            let (w, h) = ((r.x1 - r.x0).max(1.0) as u32, (r.y1 - r.y0).max(1.0) as u32);
            draw_hollow_rect_mut(&mut img, Rect::at(r.x0 as i32, r.y0 as i32).of_size(w, h), colour);
        }
    }
    img
}

// ------------------------------------------------------------------ commands

/// The run's controls: stop, pause, debug screenshot.
#[derive(Clone, Default)]
pub struct Controls {
    pub stop: Arc<AtomicBool>,
    pub pause: Arc<AtomicBool>,
    pub snap: Arc<AtomicBool>,
}

fn cmd_run(a: &Args) -> Result<(), String> {
    let c = Controls::default();
    install_hotkeys(&c.stop, &c.pause, &c.snap);
    println!("Press Ctrl+Shift+Q to terminate the program.");
    println!("Press Ctrl+Shift+E to pause the program.");
    run_bot(a, &c, None)
}

/// The whole bot run (v1 module setup + `main()`), until stopped.
pub fn run_bot(a: &Args, c: &Controls, hooks: Option<Arc<dyn Hooks>>) -> Result<(), String> {
    let mut settings = load_settings(&a.settings)?;
    if a.sweep {
        // the sweep runs when debug mode saves a screen's first screenshot
        settings.general.debug_mode = true;
    }
    let debug = a.debug || settings.general.debug_mode;
    let (b, layout) = backend(a, &settings.general.exe_name)?;
    let mut shell = new_shell(a, b, layout, debug, false)?;
    shell.sleep_mult = settings.general.sleep_multiplier;
    shell.stop = c.stop.clone();
    shell.pause = c.pause.clone();
    shell.hooks = hooks.clone();
    let (stop, snap) = (c.stop.clone(), c.snap.clone());
    let mut log = |l: LogLevel, m: String| {
        println!("{} {:?} {}", ts(), l, m);
        if let Some(h) = &hooks {
            h.status(l, &m);
        }
    };
    check_version(&mut log);
    let schedule = load_schedule(&mut log);
    let lists = load_lists(&settings, &mut log);
    let regions = regions(a)?;
    if a.sweep {
        if let Backend::Phone { adb, .. } = &shell.backend {
            let sw = sweep::Sweep::new(adb, a.sweep_sizes.clone(), regions.clone(), settings.clone(), a.notch_px)?;
            shell.log(LogLevel::Info, &format!("sweep: will also read each new screen at {}", sw.describe()));
            shell.sweep = Some(sw);
        }
    }
    // Ctrl+Shift+P: a screenshot with every region drawn on it, like v1
    {
        let (snap, stop) = (snap.clone(), stop.clone());
        let regions = regions.clone();
        // only the phone connection: the PC window handle can't move to another thread, the
        // thread finds the window again by its title
        let phone_for_snap: Option<(Adb, (f32, f32))> = match &shell.backend {
            Backend::Phone { adb, safe } => Some((adb.clone(), *safe)),
            _ => None,
        };
        #[cfg(windows)]
        let title = settings.general.exe_name.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                if snap.swap(false, Ordering::Relaxed) {
                    let grabbed: Result<(Frame, Layout), String> = match &phone_for_snap {
                        Some((adb, safe)) => adb
                            .screencap()
                            .map(|f| (Layout::new(f.width, f.height, Os::Mobile).with_safe_area(safe.0, safe.1), f))
                            .map(|(l, f)| (f, l)),
                        #[cfg(windows)]
                        _ => window::GameWindow::find(&title).and_then(|w| {
                            let f = w.capture()?;
                            let l = Layout::new(f.width, f.height, Os::Pc);
                            Ok((f, l))
                        }),
                        #[cfg(not(windows))]
                        _ => Err("no game".into()),
                    };
                    match grabbed {
                        Ok((f, l)) => {
                            std::fs::create_dir_all("debug").ok();
                            let path = format!("debug/screencap_{}.png", raid::stamp(now_ms()));
                            match draw_regions(&f, &l, &regions).save(&path) {
                                Ok(()) => println!("{} Info Saved {path}", ts()),
                                Err(e) => println!("{} Error {path}: {e}", ts()),
                            }
                        }
                        Err(e) => println!("{} Error debug screenshot: {e}", ts()),
                    }
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
    }
    let mut bot = RaidBot::new(&mut shell, regions, settings, lists, schedule, VERSION).map_err(|e| e.to_string())?;
    let r = bot.run();
    drop(bot);
    stop.store(true, Ordering::Relaxed); // ends the hotkey and screenshot threads
    match r {
        Err(PlatformError::Stopped) | Ok(()) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}


/// Read the screen and print the state v1 would act on, without clicking.
fn cmd_state(a: &Args) -> Result<(), String> {
    let settings = load_settings(&a.settings).unwrap_or_default();
    let (b, layout) = backend(a, &settings.general.exe_name)?;
    let mut shell = new_shell(a, b, layout, a.debug, true)?;
    let stop = shell.stop.clone();
    install_hotkeys(&stop, &shell.pause.clone(), &Arc::new(AtomicBool::new(false)));
    let regions = regions(a)?;
    let mut s = settings.clone();
    // no team names needed to tell screens apart
    if s.resolve().is_err() {
        s = Settings::default();
    }
    let mut bot = RaidBot::new(&mut shell, regions, s, Lists::default(), vec![], VERSION).map_err(|e| e.to_string())?;
    loop {
        match bot.current_state() {
            Ok(st) => println!("{} {}", ts(), state_name(st)),
            Err(PlatformError::Stopped) => return Ok(()),
            Err(e) => println!("{} error: {e}", ts()),
        }
        if !a.looped || a.image.is_some() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(1000));
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
    }
}

fn cmd_screenshot(a: &Args) -> Result<(), String> {
    let settings = load_settings(&a.settings).unwrap_or_default();
    let (b, layout) = backend(a, &settings.general.exe_name)?;
    let shell = Shell {
        hooks: None,
        backend: b,
        ocr: None,
        layout,
        notch_px: a.notch_px,
        sleep_mult: 1.0,
        stop: Arc::new(AtomicBool::new(false)),
        pause: Arc::new(AtomicBool::new(false)),
        log: None,
        debug: false,
        dry_run: true,
        sweep: None,
    };
    let f = shell.grab().map_err(|e| e.to_string())?;
    let out = a.pos.first().cloned().unwrap_or_else(|| format!("screenshot_{}x{}.png", f.width, f.height));
    save_frame(&f, Path::new(&out))?;
    println!("saved {out} ({}x{})", f.width, f.height);
    Ok(())
}

fn cmd_overlay(a: &Args) -> Result<(), String> {
    let settings = load_settings(&a.settings).unwrap_or_default();
    let (b, layout) = backend(a, &settings.general.exe_name)?;
    let shell = Shell {
        hooks: None,
        backend: b,
        ocr: None,
        layout,
        notch_px: a.notch_px,
        sleep_mult: 1.0,
        stop: Arc::new(AtomicBool::new(false)),
        pause: Arc::new(AtomicBool::new(false)),
        log: None,
        debug: false,
        dry_run: true,
        sweep: None,
    };
    let f = shell.grab().map_err(|e| e.to_string())?;
    let out = a.pos.first().cloned().unwrap_or_else(|| format!("overlay_{}x{}.png", f.width, f.height));
    draw_regions(&f, &layout, &regions(a)?).save(&out).map_err(|e| e.to_string())?;
    println!("saved {out}");
    Ok(())
}

fn cmd_check_phone(a: &Args) -> Result<(), String> {
    let adb = connect_phone(a)?;
    println!("phone: {}", adb.serial.clone().unwrap_or_default());
    let t = Instant::now();
    let f = adb.screencap()?;
    println!("screenshot {}x{} in {} ms", f.width, f.height, t.elapsed().as_millis());
    if f.height > f.width {
        println!("NOTE: screen is portrait. Open the game (landscape) and run again.");
    }
    match adb.cutout_inset() {
        Some(i) => println!("safe area: {i} px each side (from the display cutout)"),
        None => println!("safe area: no cutout reported (0 px); pass --safe <left>,<right> if the game is inset"),
    }
    match Ocr::new() {
        Ok(_) => println!("OCR: ok"),
        Err(e) => println!("OCR: {e}"),
    }
    Ok(())
}

/// The exe is a Windows GUI program (no console of its own). Console modes print into the
/// terminal they were started from, or a new console window when double-clicked.
/// `(latest version, release page)` when a newer release than this exe is out (both tools: one
/// exe, one release). None for dev builds, offline, or when GitHub doesn't answer.
pub fn newer_version() -> Option<(String, String)> {
    let num = |v: &str| v.trim_start_matches("version-").trim_start_matches('v').parse::<u32>().ok();
    let mine = num(VERSION)?;
    let body = http_get(lra_kernel::raid::RELEASES_URL)?;
    let v = serde_json::from_str::<serde_json::Value>(&body).ok()?;
    let tag = v.get("tag_name")?.as_str()?;
    let latest = num(tag)?;
    (latest > mine).then(|| (format!("v{latest}"), format!("https://github.com/thefrozenfishy/exedra-link-raid-automation/releases/tag/{tag}")))
}

pub(crate) fn console() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Console::{AllocConsole, AttachConsole, ATTACH_PARENT_PROCESS};
        if AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            let _ = AllocConsole();
            return true;
        }
    }
    false
}

/// Diagnose one region: Windows OCR on the bot's crop and on a few variants of it, so a read
/// that fails on one device can be fixed for all (the variants are saved as ocr_<region>_*.png).
fn cmd_ocr(a: &Args) -> Result<(), String> {
    use image::imageops::FilterType;
    use lra_kernel::imgops;
    let name = a.pos.first().ok_or("usage: ocr <region> --image <screenshot> [--phone --safe N]")?;
    let (b, layout) = backend(a, "MadokaExedra")?;
    let shell = new_shell(a, b, layout, false, true)?;
    let f = shell.grab().map_err(|e| e.to_string())?;
    let r = regions(a)?.rect(&layout, name).map_err(|e| format!("unknown region {}", e.0))?;
    let ocr = shell.ocr.as_ref().unwrap();
    let pad = |g: &image::GrayImage, m: u32| imgops::pad_gray(g, m);
    let v1 = imgops::to_gray(&imgops::crop_v1(&f, &layout, r));
    let bot = imgops::to_gray(&imgops::crop_for_ocr(&f, &layout, r, 2));
    let full = imgops::to_gray(&lra_kernel::imgops::frame_to_rgb(&f.crop(r)));
    let x2 = |g: &image::GrayImage| imgops::resize_gray(g, g.width() * 2, g.height() * 2, FilterType::Triangle);
    let x3 = |g: &image::GrayImage| imgops::resize_gray(g, g.width() * 3, g.height() * 3, FilterType::Triangle);
    let variants: Vec<(&str, image::GrayImage)> = vec![
        ("bot (crop_for_ocr 2x)", bot.clone()),
        ("old: v1 scale then 2x", x2(&v1)),
        ("bot + margin (its retry)", pad(&bot, 24)),
        ("v1 scale, 3x", x3(&v1)),
        ("v1 scale, 3x + margin", pad(&x3(&v1), 24)),
        ("full resolution", full.clone()),
        ("full resolution + margin", pad(&full, 24)),
        ("otsu (bot, bw)", imgops::otsu(&bot)),
    ];
    println!("{name}: {r:?}");
    for (i, (label, g)) in variants.iter().enumerate() {
        let read = ocr.run(&imgops::gray_to_frame(g), &OcrRequest::block()).unwrap_or_else(|e| format!("error: {e}"));
        let path = format!("ocr_{name}_{i}.png");
        let _ = g.save(&path);
        println!("  {label:<26} {:>4}x{:<4} {:?}   ({path})", g.width(), g.height(), read);
    }
    Ok(())
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("crys") {
        crys_reader::main_with(std::env::args().skip(2).collect());
        return;
    }
    let parsed = parse_args();
    let gui = matches!(&parsed, Ok(a) if a.cmd.is_none() && !a.console && !a.phone && a.image.is_none());
    let own_console = if gui {
        #[cfg(windows)]
        if parsed.as_ref().is_ok_and(|a| a.debug) {
            // the app with a console beside it that shows every step
            unsafe {
                let _ = windows::Win32::System::Console::AllocConsole();
            }
        }
        false
    } else {
        console()
    };
    let r = parsed.and_then(|a| match a.cmd.as_deref() {
        None if gui => app::run(app::last_mode(), Some(a.clone()), None),
        None => cmd_run(&a),
        Some("state") => cmd_state(&a),
        Some("screenshot") => cmd_screenshot(&a),
        Some("overlay") => cmd_overlay(&a),
        Some("check-phone") => cmd_check_phone(&a),
        Some("ocr") => cmd_ocr(&a),
        Some(c) => Err(format!("unknown command {c}")),
    });
    if let Err(e) = r {
        eprintln!("ERROR: {e}");
        // a console window of its own: keep it open so the message can be read (v1 `input()`)
        if own_console {
            eprintln!("Press Enter to exit.");
            let _ = std::io::stdin().read_line(&mut String::new());
        }
        std::process::exit(1);
    }
}

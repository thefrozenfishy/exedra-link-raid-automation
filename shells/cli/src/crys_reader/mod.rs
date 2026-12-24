//! The crys reader: reads every kioku's crystalis, levels and ascension into my_crys*.json.
//!
//! Usage (PC): open any kioku on the Crystalis tab, crys sorted gold first, then pick
//! "Crys Reader" in the app (it remembers the mode): the small overlay has the settings and
//! Start / Pause / Stop. Ctrl+Shift+Q also stops (progress is saved per kioku).
//!
//!   link_raid_automation crys [--debug] [--target <window title>] [--sleep <n>]      the overlay
//!   link_raid_automation crys --auto [--filename <name>] [--skip-crys]               no overlay, console only
//!   link_raid_automation crys --phone [--serial <id>] [--safe <l>,<r>] [--notch-px <n>]   an Android phone over adb
//!   link_raid_automation crys layouts [manual] [width ...]   phone: screenshots + overlays for 16:9 .. 22:9 screens (wm size)
//!
//! Troubleshooting:
//!   link_raid_automation crys check-phone                       phone connection, capture, safe area, OCR
//!   link_raid_automation crys screenshot [--phone] [out.png]    save what the tool sees
//!   link_raid_automation crys overlay [--phone] [--image f] [--pc] [out.png]   draw the regions it reads
//!   link_raid_automation crys scroll <notches> [region]         phone: test the swipe for N wheel notches
//!   --regions <override.toml>  --sleep <multiplier>

pub mod gui;

use crate::adb::Adb;
#[cfg(windows)]
use crate::{window, winocr};
use crate::{console, http_get, VERSION};
use crys_kernel::crys::{self, CrysNames, CrysOptions, CrysReader};
use crys_kernel::layout::{Layout, Platform as Os, PxRect};
use crys_kernel::platform::{Action, LogLevel, OcrRequest, PResult, Platform, PlatformError, TextLine};
use crys_kernel::regions::Regions;
use crys_kernel::vision::Frame;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Phone only: wheel notch length in reference px for the swipe that replaces the wheel.
/// v1 pages the 4-row crys grid with 10 notches; rows are 0.168 * 1080 = 181 ref px apart,
/// so a page (4 rows) = 72.6 px/notch. [UNCERTAIN] tune with `scroll` if pages over/undershoot.
const DEFAULT_NOTCH_PX: f32 = 72.6;

#[derive(Clone)]
pub struct Args {
    cmd: Option<String>,
    pos: Vec<String>,
    phone: bool,
    serial: Option<String>,
    safe: Option<(f32, f32)>,
    notch_px: f32,
    regions_override: Option<PathBuf>,
    filename: Option<String>,
    target: String,
    auto: bool,
    skip_crys: bool,
    debug: bool,
    pc: bool,
    image: Option<PathBuf>,
    sleep: f32,
}

const COMMANDS: [&str; 5] = ["check-phone", "screenshot", "overlay", "scroll", "layouts"];

/// The crys reader's options from `args` (what follows `crys` on the command line).
pub fn parse_args_from(args: Vec<String>) -> Result<Args, String> {
    let mut a = Args {
        cmd: None,
        pos: vec![],
        phone: false,
        serial: None,
        safe: None,
        notch_px: DEFAULT_NOTCH_PX,
        regions_override: None,
        filename: None,
        target: "MadokaExedra".into(),
        auto: false,
        skip_crys: false,
        debug: false,
        pc: false,
        image: None,
        sleep: 1.0,
    };
    let mut it = args.into_iter().peekable();
    if let Some(c) = it.peek() {
        if COMMANDS.contains(&c.as_str()) {
            a.cmd = it.next();
        } else if c == "help" || c == "--help" || c == "-h" {
            a.cmd = Some("help".into());
            it.next();
        }
    }
    while let Some(x) = it.next() {
        let mut val = |n: &str| it.next().ok_or(format!("{n} needs a value"));
        match x.as_str() {
            "--phone" => a.phone = true,
            "--serial" => a.serial = Some(val("--serial")?),
            "--safe" => {
                let v = val("--safe")?;
                let (l, r) = v.split_once(',').ok_or("--safe takes left,right")?;
                a.safe = Some((l.trim().parse().map_err(|_| "bad --safe")?, r.trim().parse().map_err(|_| "bad --safe")?));
            }
            "--notch-px" => a.notch_px = val("--notch-px")?.parse().map_err(|_| "bad --notch-px")?,
            "--regions" => a.regions_override = Some(val("--regions")?.into()),
            "--filename" | "--file" => a.filename = Some(val("--filename")?),
            "--target" => a.target = val("--target")?,
            "--image" => a.image = Some(val("--image")?.into()),
            "--sleep" => a.sleep = val("--sleep")?.parse().map_err(|_| "bad --sleep")?,
            "--auto" => a.auto = true,
            "--skip-crys" => a.skip_crys = true,
            "--debug" => a.debug = true,
            "--pc" => a.pc = true,
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            _ => a.pos.push(x),
        }
    }
    if a.cmd.is_none() && !a.pos.is_empty() {
        return Err(format!("unknown command {:?}", a.pos[0]));
    }
    Ok(a)
}

// ------------------------------------------------------------------ OCR

enum Ocr {
    #[cfg(windows)]
    Windows(winocr::WinOcr),
    /// Keeps the enum inhabited-in-type on builds with no engine; never constructed.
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
    fn name(&self) -> &'static str {
        match *self {
            #[cfg(windows)]
            Ocr::Windows(_) => "Windows OCR",
            Ocr::None(n) => match n {},
        }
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
    Phone(Adb),
    #[cfg(windows)]
    Window(window::GameWindow),
}

struct Shell {
    backend: Backend,
    ocr: Option<Ocr>,
    layout: Layout,
    notch_px: f32,
    sleep_mult: f32,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    hooks: Option<Arc<dyn Hooks>>,
    log: Option<std::fs::File>,
    debug: bool,
}

/// What the overlay wants to hear from a run.
pub trait Hooks: Send + Sync {
    /// Info/warn/error lines (and debug ones, ignored by the overlay).
    fn status(&self, level: LogLevel, msg: &str);
    /// Number of kioku in the result file after each save.
    fn progress(&self, kioku: usize);
    /// Around every click/scroll: `true` = let mouse input pass through the overlay window.
    fn input(&self, through: bool);
}

fn ts() -> String {
    let s = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    format!("{:02}:{:02}:{:02}Z", (s / 3600) % 24, (s / 60) % 60, s % 60)
}

fn perr(e: String) -> PlatformError {
    PlatformError::Other(e)
}

impl Shell {
    /// Stop check, and the pause point: while paused, wait here (stop still works).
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
}

impl Platform for Shell {
    fn capture(&mut self) -> PResult<Frame> {
        self.stopped()?;
        match &self.backend {
            Backend::Phone(adb) => adb.screencap().map_err(PlatformError::NoGame),
            #[cfg(windows)]
            Backend::Window(w) => w.capture().map_err(PlatformError::NoGame),
        }
    }

    fn ocr(&mut self, img: &Frame, req: &OcrRequest) -> PResult<String> {
        self.stopped()?;
        let o = self.ocr.as_ref().ok_or_else(|| perr("no OCR engine".into()))?;
        o.run(img, req).map_err(perr)
    }

    fn ocr_lines(&mut self, img: &Frame) -> PResult<Vec<TextLine>> {
        self.stopped()?;
        match self.ocr.as_ref() {
            #[cfg(windows)]
            Some(Ocr::Windows(w)) => Ok(w
                .lines(img)
                .map_err(perr)?
                .into_iter()
                .map(|(text, r)| TextLine { text, rect: PxRect { x0: r[0], y0: r[1], x1: r[2], y1: r[3] } })
                .collect()),
            _ => {
                let _ = img;
                Err(perr("line OCR not available".into()))
            }
        }
    }

    fn act(&mut self, action: Action) -> PResult<()> {
        self.stopped()?;
        let pause = (100.0 * self.sleep_mult) as u64;
        match &self.backend {
            #[cfg(windows)]
            Backend::Window(w) => {
                if let Some(h) = &self.hooks {
                    h.input(true);
                }
                let r = match action {
                    Action::Tap { x, y } => w.click(x, y),
                    Action::Scroll { x, y, notches, .. } => w.scroll(x, y, notches, pause, false),
                    Action::Back { .. } | Action::Fling { .. } => Err("not used by the crys reader".into()),
                };
                if let Some(h) = &self.hooks {
                    h.input(false);
                }
                r.map_err(perr)
            }
            Backend::Phone(adb) => {
                let _ = pause;
                match action {
                    Action::Tap { x, y } => adb.tap(x, y).map_err(perr),
                    Action::Back { .. } | Action::Fling { .. } => Err(perr("not used by the crys reader".into())),
                    Action::Scroll { x, y, notches, to_end } => {
                        for sw in crys_kernel::layout::phone_swipes(&self.layout, x, y, notches, to_end, self.notch_px) {
                            self.stopped()?;
                            adb.drag(sw.x, sw.y0, sw.y1, 800).map_err(perr)?;
                        }
                        Ok(())
                    }
                }
            }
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
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
    }

    fn log(&mut self, level: LogLevel, msg: &str) {
        let line = format!("{} {:?} {}", ts(), level, msg);
        if level != LogLevel::Debug || self.debug {
            println!("{line}");
        }
        if let Some(h) = &self.hooks {
            h.status(level, msg);
        }
        if let Some(f) = &mut self.log {
            let _ = writeln!(f, "{line}");
        }
    }

    fn save_screenshot(&mut self, frame: &Frame, tag: &str) -> PResult<()> {
        if let Some(parent) = Path::new(tag).parent() {
            std::fs::create_dir_all(parent).ok();
        }
        save_frame(frame, &PathBuf::from(format!("{tag}_{}.png", self.now_ms()))).map_err(perr)
    }

    fn layout(&mut self) -> PResult<Layout> {
        Ok(self.layout)
    }

    fn http_get(&mut self, url: &str) -> Option<String> {
        http_get(url)
    }
}

fn save_frame(f: &Frame, path: &Path) -> Result<(), String> {
    image::RgbaImage::from_raw(f.width, f.height, f.rgba.clone()).ok_or("bad frame")?.save(path).map_err(|e| e.to_string())
}

fn load_frame(path: &Path) -> Result<Frame, String> {
    let img = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?.to_rgba8();
    Ok(Frame::new(img.width(), img.height(), img.into_raw()))
}

// ------------------------------------------------------------------ helpers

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

fn phone_layout(a: &Args, f: &Frame, adb: Option<&Adb>) -> Layout {
    let (l, r) = a.safe.unwrap_or_else(|| {
        let inset = adb.and_then(|d| d.cutout_inset()).unwrap_or(0.0);
        (inset, inset)
    });
    Layout::new(f.width, f.height, Os::Mobile).with_safe_area(l, r)
}

fn regions(a: &Args) -> Result<Regions, String> {
    let mut r = crys_kernel::regions::crys();
    if let Some(p) = &a.regions_override {
        let src = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
        let n = r.apply_overrides(&src).map_err(|e| format!("{}: {e}", p.display()))?;
        println!("applied {n} region overrides from {}", p.display());
    }
    Ok(r)
}

fn open_log(a: &Args) -> Option<std::fs::File> {
    if !a.debug {
        return None;
    }
    std::fs::create_dir_all("debug/logs").ok();
    std::fs::File::create(format!("debug/logs/{}.txt", SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs())).ok()
}

fn new_shell(a: &Args, backend: Backend, layout: Layout, stop: Arc<AtomicBool>) -> Result<Shell, String> {
    let ocr = Ocr::new()?;
    if a.debug {
        println!("OCR: {}", ocr.name());
    }
    Ok(Shell {
        backend,
        ocr: Some(ocr),
        layout,
        notch_px: a.notch_px,
        sleep_mult: a.sleep,
        stop,
        pause: Arc::new(AtomicBool::new(false)),
        hooks: None,
        log: open_log(a),
        debug: a.debug,
    })
}

fn load_names(shell: &mut Shell) -> CrysNames {
    if let (Some(s), Some(ab)) = (shell.http_get(crys::STYLE_URL), shell.http_get(crys::ABILITY_URL)) {
        match CrysNames::from_master_lists(&s, &ab) {
            Ok(n) => return n,
            Err(e) => shell.log(LogLevel::Debug, &format!("Online name lists unreadable ({e}), using the bundled copy")),
        }
    } else {
        shell.log(LogLevel::Debug, "Could not download the latest name lists, using the bundled copy");
    }
    CrysNames::bundled()
}

fn check_version() {
    if VERSION == "vDEV" {
        return;
    }
    if let Some(u) = crate::newer_version() {
        println!("New version available: {}, you are on {VERSION}", u.latest);
        for c in &u.changes {
            println!("  new: {}", c.title);
        }
        println!("Get it on {}", u.url);
    }
}

/// my_crys.json, my_crys_2.json, ... sorted by number (v1 `find_crys_files`).
/// Where readings are saved (next to the exe, like the Autoplayer's crys farm reads).
pub const EXPORT_DIR: &str = "crys_export";

/// my_crys*.json in crys_export, and the older ones next to the exe (before 2026-12-24).
pub fn crys_files() -> Vec<(u32, PathBuf)> {
    let mut v: Vec<(u32, PathBuf)> = [EXPORT_DIR, "."]
        .iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let stem = name.strip_prefix("my_crys")?.strip_suffix(".json")?;
            let n = if stem.is_empty() { 1 } else { stem.strip_prefix('_')?.parse().ok()? };
            Some((n, e.path()))
        })
        .collect();
    v.sort();
    v
}

/// The next free name: my_crys.json, then my_crys_2.json, ...
pub fn new_result_name() -> PathBuf {
    std::fs::create_dir_all(EXPORT_DIR).ok();
    match crys_files().iter().map(|(n, _)| *n).max() {
        None => Path::new(EXPORT_DIR).join("my_crys.json"),
        Some(n) => Path::new(EXPORT_DIR).join(format!("my_crys_{}.json", n + 1)),
    }
}

pub fn load_result_file(p: &Path) -> serde_json::Map<String, serde_json::Value> {
    std::fs::read_to_string(p).map(|t| crys::load_result(&t)).unwrap_or_default()
}

/// Console mode: `--filename` (continued if it exists) or a new file.
fn choose_result_file(a: &Args) -> (PathBuf, serde_json::Map<String, serde_json::Value>) {
    let p = a.filename.as_ref().map(|f| PathBuf::from(if f.ends_with(".json") { f.clone() } else { format!("{f}.json") }));
    let p = p.unwrap_or_else(new_result_name);
    let loaded = load_result_file(&p);
    println!("Using {} ({} kioku already in it)", p.display(), loaded.len());
    (p, loaded)
}

/// Ctrl+Shift+Q (PC) / Ctrl+C (both) stop the run after the current step.
fn install_stop(stop: &Arc<AtomicBool>) {
    let s = stop.clone();
    ctrlc::set_handler(move || s.store(true, Ordering::Relaxed)).ok();
    watch_hotkey(stop);
}

/// Ctrl+Shift+Q sets `stop`; the watcher ends once `stop` is set (by it or anything else).
pub fn watch_hotkey(stop: &Arc<AtomicBool>) {
    #[cfg(windows)]
    {
        let s = stop.clone();
        std::thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                if window::hotkey_down('q') {
                    s.store(true, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
    }
    #[cfg(not(windows))]
    let _ = stop;
}

// ------------------------------------------------------------------ commands

/// How a read ended.
pub enum Outcome {
    Done(usize),
    Stopped(usize),
}

/// One full read into `file` (PC window, or the phone with `--phone`). Shared by the overlay and
/// the console mode. Progress is saved to `file` after every kioku.
pub fn read(
    a: &Args,
    file: &Path,
    existing: serde_json::Map<String, serde_json::Value>,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    hooks: Option<Arc<dyn Hooks>>,
) -> Result<Outcome, String> {
    let (backend, layout) = if a.phone {
        let adb = connect_phone(a)?;
        let f = adb.screencap()?;
        if f.height > f.width {
            return Err("The phone is in portrait. Open the game on a kioku screen (Crystalis tab) first.".into());
        }
        let l = phone_layout(a, &f, Some(&adb));
        (Backend::Phone(adb), l)
    } else {
        pc_backend(a)?
    };
    let mut shell = new_shell(a, backend, layout, stop)?;
    shell.pause = pause;
    shell.hooks = hooks.clone();
    shell.log(LogLevel::Debug, &format!("version {VERSION}, layout {}x{} safe {}/{}", layout.width, layout.height, layout.safe_left, layout.safe_right));
    let names = load_names(&mut shell);

    let opts = CrysOptions { skip_crys: a.skip_crys, sleep_multiplier: a.sleep, version: VERSION.into(), debug: a.debug };
    let file2 = file.to_path_buf();
    let hooks2 = hooks.clone();
    let save = move |m: &serde_json::Map<String, serde_json::Value>| {
        if let Err(e) = std::fs::write(&file2, crys::result_to_json(m)) {
            eprintln!("could not save {}: {e}", file2.display());
        }
        if let Some(h) = &hooks2 {
            h.progress(m.len());
        }
    };
    let mut reader = CrysReader::new(&mut shell, regions(a)?, names, opts, existing, save).map_err(|e| format!("{e:?}"))?;
    let res = reader.run();
    let n = reader.result.len();
    std::fs::write(file, crys::result_to_json(&reader.result)).map_err(|e| e.to_string())?;
    match res {
        Ok(()) => Ok(Outcome::Done(n)),
        Err(PlatformError::Stopped) => Ok(Outcome::Stopped(n)),
        Err(PlatformError::NoGame(m)) | Err(PlatformError::Other(m)) => Err(format!("{m} (progress saved to {})", file.display())),
    }
}

/// One reroll run (the crys reroller): rolls the open crys's boost effects with Auto Roll until
/// every target is perm-locked. Same window, OCR and phone handling as [`read`].
pub fn reroll(
    a: &Args,
    targets: Vec<crys_kernel::reroll::Target>,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    hooks: Option<Arc<dyn Hooks>>,
) -> Result<Outcome, String> {
    let (backend, layout) = if a.phone {
        let adb = connect_phone(a)?;
        let f = adb.screencap()?;
        if f.height > f.width {
            return Err("The phone is in portrait. Open the game on a crys's Boost Effect Roll first.".into());
        }
        let l = phone_layout(a, &f, Some(&adb));
        (Backend::Phone(adb), l)
    } else {
        pc_backend(a)?
    };
    let mut shell = new_shell(a, backend, layout, stop)?;
    shell.pause = pause;
    shell.hooks = hooks;
    shell.log(LogLevel::Debug, &format!("version {VERSION}, layout {}x{} safe {}/{}", layout.width, layout.height, layout.safe_left, layout.safe_right));
    let opts = crys_kernel::reroll::RerollOptions { targets, sleep_multiplier: a.sleep, debug: a.debug };
    let mut r = crys_kernel::reroll::Reroller::new(&mut shell, opts).map_err(|e| format!("{e:?}"))?;
    match r.run() {
        Ok(()) => Ok(Outcome::Done(0)),
        Err(PlatformError::Stopped) => Ok(Outcome::Stopped(0)),
        Err(PlatformError::NoGame(m)) | Err(PlatformError::Other(m)) => Err(m),
    }
}

/// Console mode (`--auto`, `--phone`).
fn cmd_read(a: &Args) -> Result<(), String> {
    println!("Reading all crys and subcrys, let the game be until this terminates naturally.");
    println!("    There are potentially hundreds or thousands of crys based on your active filter,");
    println!("    so this can take a long time (ca 4 sec per crys / up to 2 min per kioku).");
    println!("Press Ctrl+Shift+Q (or Ctrl+C) to stop early; kioku already read are saved.");
    check_version();
    let (file, existing) = choose_result_file(a);
    let stop = Arc::new(AtomicBool::new(false));
    install_stop(&stop);
    let r = read(a, &file, existing, stop.clone(), Arc::new(AtomicBool::new(false)), None);
    stop.store(true, Ordering::Relaxed); // ends the hotkey watcher
    match r? {
        Outcome::Done(n) => println!("Done, {n} kioku saved in {}", file.display()),
        Outcome::Stopped(n) => println!("Stopped, {n} kioku saved in {}", file.display()),
    }
    Ok(())
}

#[cfg(windows)]
fn pc_backend(a: &Args) -> Result<(Backend, Layout), String> {
    window::make_dpi_aware();
    let w = window::GameWindow::find(&a.target)?;
    let (_, _, cw, ch) = w.client_rect()?;
    let aspect = cw as f32 / ch.max(1) as f32;
    if (aspect - 16.0 / 9.0).abs() > 0.03 {
        return Err(format!("The game window is {cw}x{ch}, not 16:9. Set the game to a 16:9 window first."));
    }
    println!("Found \"{}\" ({cw}x{ch})", w.title());
    Ok((Backend::Window(w), Layout::new(cw, ch, Os::Pc)))
}

#[cfg(not(windows))]
fn pc_backend(_: &Args) -> Result<(Backend, Layout), String> {
    Err("Reading the PC game window only works on Windows. Use --phone.".into())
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
    let v = f.mean_rgb(PxRect { x0: 0.0, y0: 0.0, x1: f.width as f32, y1: f.height as f32 }).hsv().v;
    save_frame(&f, Path::new("phone_check.png"))?;
    println!("saved phone_check.png");
    if v < 0.02 {
        println!("RESULT: the screenshot is black. If the game is open, it blocks screen capture.");
    } else {
        println!("RESULT: capture works (mean brightness {v:.2}).");
    }
    match adb.cutout_inset() {
        Some(i) => println!("display cutout inset: {i} px (used as safe area; override with --safe L,R)"),
        None => println!("no display cutout reported (safe area 0; override with --safe L,R)"),
    }
    match Ocr::new() {
        Ok(o) => println!("OCR engine: {}", o.name()),
        Err(e) => println!("OCR engine: NONE ({e})"),
    }
    Ok(())
}

fn cmd_screenshot(a: &Args) -> Result<(), String> {
    let out = a.pos.first().cloned().unwrap_or_else(|| format!("screen_{}.png", SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()));
    let f = if a.phone {
        connect_phone(a)?.screencap()?
    } else {
        #[cfg(windows)]
        {
            window::make_dpi_aware();
            window::GameWindow::find(&a.target)?.capture()?
        }
        #[cfg(not(windows))]
        return Err("PC capture only works on Windows; use --phone".into());
    };
    save_frame(&f, Path::new(&out))?;
    println!("saved {out} ({}x{})", f.width, f.height);
    Ok(())
}

fn draw_overlay(f: &Frame, layout: &Layout, regions: &Regions) -> image::RgbaImage {
    let mut img = image::RgbaImage::from_raw(f.width, f.height, f.rgba.clone()).unwrap();
    let (w, h) = (img.width(), img.height());
    let names: Vec<String> = regions.names().map(String::from).collect();
    let mut boxes: Vec<(PxRect, bool, bool)> = vec![];
    for name in &names {
        let d = regions.def(name).unwrap();
        boxes.push((regions.rect(layout, name).unwrap(), d.verified, d.point.is_some()));
    }
    // grid columns the reader will actually visit
    let (_, gy) = regions.tap_point(layout, "crys_nr_0_0").unwrap();
    let row_step = regions.tap_point(layout, "crys_nr_0_1").unwrap().1 - gy;
    for x in crys::grid_columns(layout, regions) {
        for r in 0..4 {
            let y = gy + r as f32 * row_step;
            boxes.push((PxRect { x0: x, y0: y, x1: x, y1: y }, true, true));
        }
    }
    for (rc, verified, point) in boxes {
        let col = image::Rgba(if verified { [0, 255, 0, 255] } else { [255, 0, 255, 255] });
        let (x0, y0, x1, y1) = rc.clamp_px(w - 1, h - 1);
        let (x0, y0, x1, y1) = if point { (x0.saturating_sub(6), y0.saturating_sub(6), (x1 + 6).min(w - 1), (y1 + 6).min(h - 1)) } else { (x0, y0, x1, y1) };
        for t in 0..3 {
            for x in x0..=x1 {
                for y in [(y0 + t).min(h - 1), y1.saturating_sub(t)] {
                    img.put_pixel(x, y, col);
                }
            }
            for y in y0..=y1 {
                for x in [(x0 + t).min(w - 1), x1.saturating_sub(t)] {
                    img.put_pixel(x, y, col);
                }
            }
        }
    }
    img
}

fn cmd_overlay(a: &Args) -> Result<(), String> {
    let (f, layout) = match &a.image {
        Some(p) => {
            let f = load_frame(p)?;
            let l = if a.pc { Layout::new(f.width, f.height, Os::Pc) } else { phone_layout(a, &f, None) };
            (f, l)
        }
        None if a.phone => {
            let adb = connect_phone(a)?;
            let f = adb.screencap()?;
            let l = phone_layout(a, &f, Some(&adb));
            (f, l)
        }
        None => {
            let (b, l) = pc_backend(a)?;
            let mut s = new_shell(a, b, l, Arc::new(AtomicBool::new(false)))?;
            (s.capture().map_err(|e| format!("{e:?}"))?, l)
        }
    };
    let out = a.pos.first().cloned().unwrap_or_else(|| "overlay_crys.png".into());
    draw_overlay(&f, &layout, &regions(a)?).save(&out).map_err(|e| e.to_string())?;
    println!("saved {out} ({}x{}, safe {}/{})", layout.width, layout.height, layout.safe_left, layout.safe_right);
    Ok(())
}

/// Phone screen shapes to sweep, as landscape width per 1080 px of height (16:9 ... 22:9).
const LAYOUT_RATIOS: [(&str, f32); 10] = [
    ("16:9", 16.0 / 9.0),
    ("17:9", 17.0 / 9.0),
    ("18:9", 18.0 / 9.0),
    ("18.5:9", 18.5 / 9.0),
    ("19:9", 19.0 / 9.0),
    ("19.5:9", 19.5 / 9.0),
    ("20:9", 20.0 / 9.0),
    ("20.5:9", 20.5 / 9.0),
    ("21:9", 21.0 / 9.0),
    ("22:9", 22.0 / 9.0),
];

/// `layouts --phone [width ...]`: resize the phone's screen through common shapes (`wm size`,
/// the game re-lays itself out), and for each save the screenshot and an overlay of what the
/// reader would visit (grid columns included) into `layouts/`. Put the game on the Stock screen
/// (crys grid) first. The phone's own size is restored at the end.
fn cmd_layouts(a: &Args) -> Result<(), String> {
    let adb = connect_phone(a)?;
    let size = adb.shell("wm size")?;
    // "Physical size: 1080x2340" (portrait)
    let phys = size
        .lines()
        .find_map(|l| l.strip_prefix("Physical size:"))
        .and_then(|v| {
            let (w, h) = v.trim().split_once('x')?;
            Some((w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?))
        })
        .ok_or_else(|| format!("could not read the screen size from `wm size`: {size}"))?;
    let short = phys.0.min(phys.1);
    // "manual": wait for Enter after each resize (the user re-opens the screen themselves)
    let manual = a.pos.iter().any(|p| p == "manual");
    let pos: Vec<&String> = a.pos.iter().filter(|p| *p != "manual").collect();
    let widths: Vec<(String, u32)> = if pos.is_empty() {
        LAYOUT_RATIOS.iter().map(|(n, r)| (n.to_string(), ((short as f32 * r) / 4.0).round() as u32 * 4)).collect()
    } else {
        pos.iter().filter_map(|w| w.parse::<u32>().ok()).map(|w| (format!("{w}px"), w)).collect()
    };
    std::fs::create_dir_all("layouts").map_err(|e| e.to_string())?;
    let regs = regions(a)?;
    let mut summary = String::new();
    let stop = Arc::new(AtomicBool::new(false));
    install_stop(&stop);
    println!("Phone is {}x{}. Sweeping {} shapes; the screen will resize a few times.", phys.0, phys.1, widths.len());
    // keep the screen on while plugged in (a sleeping phone captured the lock screen)
    let _ = adb.shell("svc power stayon usb; input keyevent KEYCODE_WAKEUP");
    let mut result = Ok(());
    for (name, w) in &widths {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if let Err(e) = adb.shell(&format!("wm size {short}x{w}")) {
            result = Err(e);
            break;
        }
        // the game lays the grid out when the Stock screen opens: leave it and open it again
        std::thread::sleep(Duration::from_secs(3));
        if manual {
            print!("{name} ({short}x{w}): restart the game, open the Stock screen, then press Enter here... ");
            let _ = std::io::stdout().flush();
            let mut line = String::new();
            let _ = std::io::stdin().read_line(&mut line);
        } else if let Err(e) = reopen_stock(a, &adb, &regs) {
            result = Err(e);
            break;
        }
        let f = match adb.screencap() {
            Ok(f) => f,
            Err(e) => {
                result = Err(e);
                break;
            }
        };
        if f.height > f.width {
            println!("{name:>7}  the phone shows a portrait screen (asleep or the game closed?), skipped");
            continue;
        }
        let layout = phone_layout(a, &f, Some(&adb));
        let cols = crys::grid_columns(&layout, &regs).len();
        let tag = format!("{}x{}_safe{}", f.width, f.height, layout.safe_left.round() as i32);
        let raw = format!("layouts/{tag}.png");
        if let Ok(img) = image::RgbaImage::from_raw(f.width, f.height, f.rgba.clone()).ok_or(()) {
            let _ = img.save(&raw);
        }
        let _ = draw_overlay(&f, &layout, &regs).save(format!("layouts/{tag}_overlay.png"));
        let line = format!("{name:>7}  {tag:<22} predicted {cols} grid columns");
        println!("{line}");
        summary.push_str(&line);
        summary.push('\n');
    }
    let _ = adb.shell("wm size reset; svc power stayon false");
    println!("Screen size restored (if it isn't: adb shell wm size reset).");
    std::fs::write("layouts/summary.txt", &summary).map_err(|e| e.to_string())?;
    println!("Saved to layouts/. In each *_overlay.png the grid markers should sit on every crys column");
    println!("of the first row, and on nothing else.");
    result
}

/// Back from the Stock screen to the kioku screen and into Stock again (SET), with tap positions
/// for the screen as it is now.
fn reopen_stock(a: &Args, adb: &Adb, regs: &Regions) -> Result<(), String> {
    let tap = |name: &str| -> Result<(), String> {
        let f = adb.screencap()?;
        let l = phone_layout(a, &f, Some(adb));
        let (x, y) = regs.tap_point(&l, name).map_err(|e| format!("unknown region {}", e.0))?;
        adb.tap(x, y)
    };
    tap("crys_return_button")?;
    std::thread::sleep(Duration::from_secs(3));
    tap("crys_set_button")?;
    std::thread::sleep(Duration::from_secs(4));
    Ok(())
}

fn cmd_scroll(a: &Args) -> Result<(), String> {
    let adb = connect_phone(a)?;
    let notches: i32 = a.pos.first().and_then(|s| s.parse().ok()).ok_or("scroll <notches> [region]")?;
    let region = a.pos.get(1).cloned().unwrap_or_else(|| "crys_list_scroll".into());
    let f = adb.screencap()?;
    let layout = phone_layout(a, &f, Some(&adb));
    let (x, y) = regions(a)?.tap_point(&layout, &region).map_err(|e| format!("unknown region {}", e.0))?;
    let mut shell = new_shell(a, Backend::Phone(adb), layout, Arc::new(AtomicBool::new(false)))?;
    shell.act(Action::Scroll { x, y, notches, to_end: false }).map_err(|e| format!("{e:?}"))?;
    println!("scrolled {notches} notches at {region} ({x:.0},{y:.0}) = {:.0} px", notches as f32 * layout.len(a.notch_px));
    Ok(())
}

fn usage() -> String {
    include_str!("mod.rs").lines().take_while(|l| l.starts_with("//!")).map(|l| l.trim_start_matches("//!")).collect::<Vec<_>>().join("\n")
}

/// `link_raid_automation crys ...`: the crys reader's own command line.
pub fn main_with(args: Vec<String>) {
    let a = match parse_args_from(args) {
        Ok(a) => a,
        Err(e) => {
            console();
            eprintln!("{e}\n{}", usage());
            std::process::exit(2);
        }
    };
    let gui = a.cmd.is_none() && !a.auto && !a.phone;
    if !gui {
        console();
    } else if a.debug {
        // the overlay with a console beside it that shows every step
        #[cfg(windows)]
        unsafe {
            let _ = windows::Win32::System::Console::AllocConsole();
        }
    }
    let r = match a.cmd.as_deref() {
        None if gui => crate::app::run(crate::app::Mode::Crys, None, Some(a.clone())),
        None => cmd_read(&a),
        Some("check-phone") => cmd_check_phone(&a),
        Some("screenshot") => cmd_screenshot(&a),
        Some("overlay") => cmd_overlay(&a),
        Some("scroll") => cmd_scroll(&a),
        Some("layouts") => cmd_layouts(&a),
        _ => {
            println!("{}", usage());
            Ok(())
        }
    };
    if let Err(e) = r {
        eprintln!("An error occurred: {e}");
        std::process::exit(1);
    }
}

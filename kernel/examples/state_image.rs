//! Which screen the bot thinks a saved screenshot is (`RaidBot::current_state`), with Tesseract
//! standing in for Windows OCR / ML Kit: a dev helper for Linux, where neither exists (the apps
//! never use Tesseract; on Windows use `link_raid_automation state --phone --image shot.png --debug`).
//!   cargo run -p lra-kernel --example state_image -- shot.png [--phone] [--safe 110] [--join-level]
//! Needs `tesseract` on PATH. Every OCR read is printed (region crop -> text).
use lra_kernel::layout::{Layout, Platform as Os};
use lra_kernel::platform::{Action, LogLevel, OcrRequest, PResult, Platform};
use lra_kernel::raid::{state_name, Lists, RaidBot};
use lra_kernel::settings::Settings;
use lra_kernel::vision::Frame;
use std::process::Command;

struct Shot {
    frame: Frame,
    layout: Layout,
}

impl Platform for Shot {
    fn capture(&mut self) -> PResult<Frame> {
        Ok(self.frame.clone())
    }
    fn ocr(&mut self, img: &Frame, req: &OcrRequest) -> PResult<String> {
        let path = std::env::temp_dir().join("lra_ocr.png");
        image::RgbaImage::from_raw(img.width, img.height, img.rgba.clone()).unwrap().save(&path).unwrap();
        let mut c = Command::new("tesseract");
        c.arg(&path).arg("stdout").args(["--psm", "6"]);
        if let Some(w) = &req.whitelist {
            c.args(["-c", &format!("tessedit_char_whitelist={w}")]);
        }
        let out = c.output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        Ok(out)
    }
    fn act(&mut self, a: Action) -> PResult<()> {
        println!("  (would {a:?})");
        Ok(())
    }
    fn sleep(&mut self, _ms: u64) -> PResult<()> {
        Ok(())
    }
    fn now_ms(&self) -> i64 {
        1_795_000_000_000
    }
    fn log(&mut self, l: LogLevel, m: &str) {
        if l != LogLevel::Debug || m.contains(" > ") || m.starts_with("For ") || m.starts_with("eligible") {
            println!("  {m}");
        }
    }
    fn save_screenshot(&mut self, _f: &Frame, _t: &str) -> PResult<()> {
        Ok(())
    }
    fn layout(&mut self) -> PResult<Layout> {
        Ok(self.layout)
    }
    fn http_get(&mut self, _u: &str) -> Option<String> {
        None
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let img = image::open(&a[0]).unwrap().to_rgba8();
    let phone = a.iter().any(|x| x == "--phone");
    let safe: f32 = a.iter().position(|x| x == "--safe").and_then(|i| a.get(i + 1)?.parse().ok()).unwrap_or(0.0);
    let (w, h) = img.dimensions();
    let layout = Layout::new(w, h, if phone { Os::Mobile } else { Os::Pc }).with_safe_area(safe, safe);
    let mut p = Shot { frame: Frame::new(w, h, img.into_raw()), layout };
    let mut bot = RaidBot::new(&mut p, lra_kernel::regions::builtin(), Settings::default(), Lists::default(), vec![], "test").unwrap();
    if a.iter().any(|x| x == "--join-level") {
        println!("=> level {:?}", bot.join_level().unwrap());
        return;
    }
    let s = bot.current_state().unwrap();
    println!("=> {}", state_name(s));
}

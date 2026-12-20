//! Run the reroller's screen reading on a screenshot (Tesseract, no taps): the screen it sees,
//! the slots it reads and, on Auto Roll, where it finds each effect's label.
//!
//!   cargo run -p crys-kernel --example reroll_image -- shot.png [--phone --safe N] [--debug]
//!
//! Needs `tesseract` on PATH.

use crys_kernel::layout::{Layout, Platform as Os, PxRect};
use crys_kernel::platform::{Action, LogLevel, OcrRequest, PResult, Platform, TextLine};
use crys_kernel::reroll::{is_label, RerollOptions, Reroller, Screen, EFFECTS};
use crys_kernel::vision::Frame;
use std::process::Command;

struct Shot {
    frame: Frame,
    layout: Layout,
    debug: bool,
}

fn save(img: &Frame) -> std::path::PathBuf {
    let path = std::env::temp_dir().join("reroll_ocr.png");
    image::RgbaImage::from_raw(img.width, img.height, img.rgba.clone()).unwrap().save(&path).unwrap();
    path
}

impl Platform for Shot {
    fn capture(&mut self) -> PResult<Frame> {
        Ok(self.frame.clone())
    }
    fn ocr(&mut self, img: &Frame, _req: &OcrRequest) -> PResult<String> {
        let p = save(img);
        let out = Command::new("tesseract").arg(&p).arg("stdout").args(["--psm", "6"]).output();
        Ok(out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default())
    }
    fn ocr_lines(&mut self, img: &Frame) -> PResult<Vec<TextLine>> {
        // tesseract's tsv, words grouped into lines
        let p = save(img);
        let out = Command::new("tesseract").arg(&p).arg("stdout").args(["--psm", "11", "tsv"]).output().unwrap();
        let tsv = String::from_utf8_lossy(&out.stdout).to_string();
        let mut lines: Vec<(String, (i32, i32, i32), TextLine)> = vec![];
        for row in tsv.lines().skip(1) {
            let c: Vec<&str> = row.split('\t').collect();
            if c.len() < 12 || c[11].trim().is_empty() {
                continue;
            }
            let key = (c[2].parse().unwrap_or(0), c[3].parse().unwrap_or(0), c[4].parse().unwrap_or(0));
            let (x, y, w, h): (f32, f32, f32, f32) = (c[6].parse().unwrap(), c[7].parse().unwrap(), c[8].parse().unwrap(), c[9].parse().unwrap());
            if let Some(l) = lines.iter_mut().find(|l| l.1 == key) {
                l.2.text.push(' ');
                l.2.text.push_str(c[11]);
                l.2.rect = PxRect { x0: l.2.rect.x0.min(x), y0: l.2.rect.y0.min(y), x1: l.2.rect.x1.max(x + w), y1: l.2.rect.y1.max(y + h) };
            } else {
                lines.push((String::new(), key, TextLine { text: c[11].to_string(), rect: PxRect { x0: x, y0: y, x1: x + w, y1: y + h } }));
            }
        }
        Ok(lines.into_iter().map(|l| l.2).collect())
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
        if l != LogLevel::Debug || self.debug {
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
    let debug = a.iter().any(|x| x == "--debug");
    let safe: f32 = a.iter().position(|x| x == "--safe").and_then(|i| a.get(i + 1)?.parse().ok()).unwrap_or(0.0);
    let (w, h) = img.dimensions();
    let layout = Layout::new(w, h, if phone { Os::Mobile } else { Os::Pc }).with_safe_area(safe, safe);
    let mut p = Shot { frame: Frame::new(w, h, img.into_raw()), layout, debug };
    let opts = RerollOptions { targets: vec![], sleep_multiplier: 0.0, debug };
    let mut r = Reroller::new(&mut p, opts).unwrap();
    let s = r.screen().unwrap();
    println!("=> {s:?}");
    match s {
        Screen::Roll => {
            println!("slots: {:?}", r.read_slots().unwrap());
            println!("locked: {:?}", r.read_locks().unwrap());
        }
        Screen::AutoConfig => {
            for e in EFFECTS {
                match r.find_label(e).unwrap() {
                    Some((x, y)) => println!("  {:<20} tick at ({x:.0},{y:.0})", e.label()),
                    None => println!("  {:<20} not on screen", e.label()),
                }
            }
            let _ = is_label;
        }
        _ => {}
    }
}

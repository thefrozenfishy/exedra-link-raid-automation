//! Thin wrapper over the `adb` command line.

use lra_kernel::vision::Frame;
use std::process::{Command, Output, Stdio};

/// `screencap` without -p: u32 width, height, pixel format (1 = RGBA_8888, 2 = RGBX_8888),
/// plus a u32 colour space on Android 9+, then width*height*4 bytes of pixels.
pub fn parse_raw_screencap(b: &[u8]) -> Option<Frame> {
    let u = |i: usize| -> Option<u32> { Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?)) };
    let (w, h, fmt) = (u(0)?, u(4)?, u(8)?);
    let px = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if w == 0 || h == 0 || !(fmt == 1 || fmt == 2) {
        return None;
    }
    let header = b.len().checked_sub(px)?;
    if header != 12 && header != 16 {
        return None;
    }
    let mut rgba = b[header..].to_vec();
    if fmt == 2 {
        for p in rgba.chunks_exact_mut(4) {
            p[3] = 255;
        }
    }
    Some(Frame::new(w, h, rgba))
}

#[derive(Clone, Debug)]
pub struct Adb {
    pub exe: String,
    pub serial: Option<String>,
}

impl Adb {
    pub fn new(serial: Option<String>) -> Self {
        let exe = std::env::var("LRA_ADB").unwrap_or_else(|_| "adb".into());
        Adb { exe, serial }
    }

    fn cmd(&self) -> Command {
        let mut c = Command::new(&self.exe);
        if let Some(s) = &self.serial {
            c.args(["-s", s]);
        }
        c.stdin(Stdio::null());
        c
    }

    pub fn run(&self, args: &[&str]) -> Result<Output, String> {
        let out = self
            .cmd()
            .args(args)
            .output()
            .map_err(|e| format!("could not run '{}' ({e}). Is Android platform-tools installed and on PATH? (or set LRA_ADB)", self.exe))?;
        if !out.status.success() {
            return Err(format!(
                "adb {} failed: {}{}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim(),
                String::from_utf8_lossy(&out.stdout).trim()
            ));
        }
        Ok(out)
    }

    pub fn shell(&self, script: &str) -> Result<String, String> {
        let out = self.run(&["shell", script])?;
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// `adb devices`: serials in state "device".
    pub fn devices(&self) -> Result<Vec<String>, String> {
        let out = Command::new(&self.exe)
            .arg("devices")
            .output()
            .map_err(|e| format!("could not run '{}' ({e}). Install Android platform-tools and add it to PATH.", self.exe))?;
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .skip(1)
            .filter_map(|l| {
                let mut it = l.split_whitespace();
                match (it.next(), it.next()) {
                    (Some(s), Some("device")) => Some(s.to_string()),
                    _ => None,
                }
            })
            .collect())
    }

    /// Full-resolution screenshot. Raw pixels (no PNG encoding on the phone, which took ~4 s for
    /// 2340x1080); falls back to PNG if the raw format isn't recognised.
    pub fn screencap(&self) -> Result<Frame, String> {
        let out = self.run(&["exec-out", "screencap"])?;
        if let Some(f) = parse_raw_screencap(&out.stdout) {
            return Ok(f);
        }
        let out = self.run(&["exec-out", "screencap", "-p"])?;
        let img = image::load_from_memory_with_format(&out.stdout, image::ImageFormat::Png)
            .map_err(|e| format!("screencap returned no PNG ({e}); {} bytes", out.stdout.len()))?
            .to_rgba8();
        Ok(Frame::new(img.width(), img.height(), img.into_raw()))
    }

    pub fn tap(&self, x: f32, y: f32) -> Result<(), String> {
        self.shell(&format!("input tap {} {}", x.round(), y.round())).map(|_| ())
    }

    /// The Android back button (v1's right click).
    pub fn back(&self) -> Result<(), String> {
        self.shell("input keyevent 4").map(|_| ())
    }

    /// Drag the content from y0 to y1 with `input swipe` (available on every Android version),
    /// then a short tap at the end point: touching a Unity ScrollRect zeroes its velocity, so the
    /// list stops where the finger left it instead of coasting on.
    pub fn drag(&self, x: f32, y0: f32, y1: f32, swipe_ms: u32) -> Result<(), String> {
        let (x, y0, y1) = (x.round() as i32, y0.round() as i32, y1.round() as i32);
        let out = self.shell(&format!("input swipe {x} {y0} {x} {y1} {swipe_ms}; input swipe {x} {y1} {x} {y1} 120"))?;
        let o = out.to_lowercase();
        if o.contains("usage") || o.contains("error") || o.contains("exception") {
            return Err(format!("input swipe failed: {}", out.trim()));
        }
        Ok(())
    }

    /// Largest display-cutout inset in px, from `dumpsys`. Unity's safe area follows the cutout.
    /// [UNCERTAIN] the game mirrored a one-sided notch to both sides on the test phone.
    pub fn cutout_inset(&self) -> Option<f32> {
        let txt = self.shell("dumpsys window displays").ok()?;
        let mut best: Option<f32> = None;
        for line in txt.lines().filter(|l| l.contains("DisplayCutout") && l.contains("insets=Rect(")) {
            if let Some(rest) = line.split("insets=Rect(").nth(1) {
                let nums: Vec<f32> = rest
                    .split(|c: char| !c.is_ascii_digit())
                    .filter(|s| !s.is_empty())
                    .take(4)
                    .filter_map(|s| s.parse().ok())
                    .collect();
                if let Some(m) = nums.iter().cloned().reduce(f32::max) {
                    best = Some(best.map_or(m, |b: f32| b.max(m)));
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::parse_raw_screencap;

    fn raw(w: u32, h: u32, fmt: u32, header16: bool) -> Vec<u8> {
        let mut b = vec![];
        for v in [w, h, fmt] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        if header16 {
            b.extend_from_slice(&0u32.to_le_bytes());
        }
        for i in 0..w * h {
            b.extend_from_slice(&[i as u8, 2, 3, 0]);
        }
        b
    }

    #[test]
    fn parses_raw_screencap_headers() {
        for h16 in [false, true] {
            let f = parse_raw_screencap(&raw(3, 2, 1, h16)).unwrap();
            assert_eq!((f.width, f.height), (3, 2));
            assert_eq!(f.pixel(1, 0), [1, 2, 3, 0]);
        }
        assert_eq!(parse_raw_screencap(&raw(3, 2, 2, true)).unwrap().pixel(0, 0)[3], 255);
        assert!(parse_raw_screencap(&raw(3, 2, 4, true)).is_none()); // RGB_565: not handled
        assert!(parse_raw_screencap(b"\x89PNG\r\n\x1a\n...").is_none());
    }
}

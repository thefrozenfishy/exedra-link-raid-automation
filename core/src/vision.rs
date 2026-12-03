//! Frames, colour averages and HSV. Everything here is pure and testable.

use crate::layout::PxRect;

/// One captured frame, tightly packed RGBA8 (row stride = width * 4).
#[derive(Clone, Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

/// h in degrees 0..360, s and v 0..1 (Python `colorsys.rgb_to_hsv`, h scaled by 360).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsv {
    pub h: f32,
    pub s: f32,
    pub v: f32,
}

impl Rgb {
    pub fn hsv(self) -> Hsv {
        let (r, g, b) = (self.r, self.g, self.b);
        let maxc = r.max(g).max(b);
        let minc = r.min(g).min(b);
        let v = maxc;
        if minc == maxc {
            return Hsv { h: 0.0, s: 0.0, v };
        }
        let s = (maxc - minc) / maxc;
        let rc = (maxc - r) / (maxc - minc);
        let gc = (maxc - g) / (maxc - minc);
        let bc = (maxc - b) / (maxc - minc);
        let h = if r == maxc {
            bc - gc
        } else if g == maxc {
            2.0 + rc - bc
        } else {
            4.0 + gc - rc
        };
        let h = (h / 6.0).rem_euclid(1.0);
        Hsv { h: h * 360.0, s, v }
    }
}

impl Frame {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        assert_eq!(rgba.len(), (width * height * 4) as usize, "frame buffer size");
        Frame { width, height, rgba }
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]]
    }

    /// Mean colour of a rect, components 0..1. Empty rects give black.
    pub fn mean_rgb(&self, rect: PxRect) -> Rgb {
        let (x0, y0, x1, y1) = rect.clamp_px(self.width, self.height);
        let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
        for y in y0..y1 {
            for x in x0..x1 {
                let p = self.pixel(x, y);
                r += p[0] as u64;
                g += p[1] as u64;
                b += p[2] as u64;
                n += 1;
            }
        }
        if n == 0 {
            return Rgb { r: 0.0, g: 0.0, b: 0.0 };
        }
        let d = n as f32 * 255.0;
        Rgb { r: r as f32 / d, g: g as f32 / d, b: b as f32 / d }
    }

    /// Copy out a sub-image (for OCR / debug dumps).
    pub fn crop(&self, rect: PxRect) -> Frame {
        let (x0, y0, x1, y1) = rect.clamp_px(self.width, self.height);
        let (w, h) = (x1 - x0, y1 - y0);
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in y0..y1 {
            let s = ((y * self.width + x0) * 4) as usize;
            out.extend_from_slice(&self.rgba[s..s + (w * 4) as usize]);
        }
        Frame { width: w, height: h, rgba: out }
    }
}

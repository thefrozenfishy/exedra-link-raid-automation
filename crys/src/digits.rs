//! Reading numbers by matching glyphs against templates of the game's digit font
//! (v1 link raid tool: `get_nrs_in_img`, `normalize_glyph`, `_classify_glyph`).
//!
//! Exact and platform-independent: no OCR engine involved. Templates are embedded.

use crate::imgops::{self, Component};
use image::imageops::FilterType;
use image::{GrayImage, Luma, RgbImage};
use std::sync::OnceLock;

/// v1 `TEMPLATE_SIZE` (width, height).
pub const TEMPLATE_W: u32 = 40;
pub const TEMPLATE_H: u32 = 64;
/// v1 `_classify_glyph` min_score.
pub const MIN_SCORE: f32 = 0.5;

struct Template {
    digit: u8,
    px: Vec<f32>,
}

fn templates() -> &'static [Template] {
    static T: OnceLock<Vec<Template>> = OnceLock::new();
    T.get_or_init(|| {
        crate::digit_templates::TEMPLATES
            .iter()
            .map(|(d, bytes)| {
                let g = image::load_from_memory(bytes).expect("digit template").to_luma8();
                let g = if g.dimensions() == (TEMPLATE_W, TEMPLATE_H) {
                    g
                } else {
                    imgops::resize_gray(&g, TEMPLATE_W, TEMPLATE_H, FilterType::Triangle)
                };
                Template { digit: *d, px: g.pixels().map(|p| p.0[0] as f32).collect() }
            })
            .collect()
    })
}

/// v1 `normalize_glyph`: tight-crop the foreground, scale to 64 px tall keeping the aspect
/// (capped at 40 wide), centre on a 40x64 black canvas.
pub fn normalize_glyph(g: &GrayImage) -> GrayImage {
    let (w, h) = g.dimensions();
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (x, y, p) in g.enumerate_pixels() {
        if p.0[0] > 0 {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    let mut canvas = GrayImage::new(TEMPLATE_W, TEMPLATE_H);
    if x1 <= x0 || y1 <= y0 {
        return canvas;
    }
    let tight = image::imageops::crop_imm(g, x0, y0, x1 - x0, y1 - y0).to_image();
    let scale = TEMPLATE_H as f32 / tight.height() as f32;
    let new_w = ((tight.width() as f32 * scale).round() as u32).clamp(1, TEMPLATE_W);
    // [APPROXIMATION] cv2.INTER_AREA
    let resized = imgops::resize_gray(&tight, new_w, TEMPLATE_H, FilterType::Triangle);
    image::imageops::replace(&mut canvas, &resized, ((TEMPLATE_W - new_w) / 2) as i64, 0);
    canvas
}

/// cv2.matchTemplate(TM_CCOEFF_NORMED) of two equal-size images = Pearson correlation.
fn ccoeff_normed(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len() as f32;
    let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
    let (mut num, mut da, mut db) = (0.0f32, 0.0f32, 0.0f32);
    for (x, y) in a.iter().zip(b) {
        let (p, q) = (x - ma, y - mb);
        num += p * q;
        da += p * p;
        db += q * q;
    }
    if da == 0.0 || db == 0.0 {
        return 0.0;
    }
    num / (da.sqrt() * db.sqrt())
}

/// Best digit for a normalised 40x64 glyph, with its score. None below [`MIN_SCORE`].
pub fn classify(norm: &GrayImage) -> (Option<u8>, f32) {
    let px: Vec<f32> = norm.pixels().map(|p| p.0[0] as f32).collect();
    let mut best = (None, -1.0f32);
    for t in templates() {
        let s = ccoeff_normed(&px, &t.px);
        if s > best.1 {
            best = (Some(t.digit), s);
        }
    }
    if best.1 < MIN_SCORE {
        (None, best.1)
    } else {
        best
    }
}

/// v1 `_binarize_bright_text`: Otsu, CLAHE-less fallback skipped [APPROXIMATION],
/// then make the text the white side.
pub fn binarize_bright_text(gray: &GrayImage) -> GrayImage {
    let mut bw = imgops::otsu(gray);
    let white = bw.pixels().filter(|p| p.0[0] == 255).count();
    if white * 2 > (bw.width() * bw.height()) as usize {
        bw = imgops::invert(&bw);
    }
    bw
}

/// v1 `_segment_glyphs`: components at least 30 % of the tallest, left to right, each cut
/// out with 15 px padding (clipped halfway to its neighbours).
pub fn segment_glyphs(bw: &GrayImage) -> Vec<GrayImage> {
    let comps = imgops::components(bw);
    let max_h = comps.iter().map(|c| c.height).max().unwrap_or(0);
    let mut comps: Vec<Component> = comps.into_iter().filter(|c| c.height as f32 >= max_h as f32 * 0.3).collect();
    comps.sort_by_key(|c| c.left);
    let (w, h) = bw.dimensions();
    let mut out = vec![];
    for (i, c) in comps.iter().enumerate() {
        let left = if i == 0 { 0 } else { (comps[i - 1].left + comps[i - 1].width + c.left) / 2 };
        let right = if i == comps.len() - 1 { w } else { (c.left + c.width + comps[i + 1].left) / 2 };
        let x0 = left.max(c.left.saturating_sub(15));
        let x1 = right.min(c.left + c.width + 15);
        let y0 = c.top.saturating_sub(15);
        let y1 = h.min(c.top + c.height + 15);
        if x1 <= x0 || y1 <= y0 {
            // Overlapping components (noise on a busy screen) leave no room for this one. Before
            // this check the box came out reversed and the release build asked for ~370 GB,
            // which killed the app without a word (Android log just stops at a level read).
            continue;
        }
        // keep only this component's pixels inside the box (neighbours may poke in)
        let mut g = GrayImage::new(x1 - x0, y1 - y0);
        for y in y0..y1 {
            for x in x0..x1 {
                if bw.get_pixel(x, y).0[0] != 0 {
                    g.put_pixel(x - x0, y - y0, Luma([255]));
                }
            }
        }
        out.push(g);
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct DigitRead {
    pub text: String,
    pub scores: Vec<f32>,
    /// Every glyph left to right: best digit (None below MIN_SCORE) and its score.
    pub glyphs: Vec<(Option<u8>, f32)>,
    /// Some glyph scored below [`MIN_SCORE`] and was dropped.
    pub unsure: bool,
}

impl DigitRead {
    /// The trailing run of glyphs that match a digit with at least `min` confidence.
    /// For labels like "Lvl. 4": the letters score low, the number high.
    pub fn trailing_number(&self, min: f32) -> Option<u32> {
        let mut digits = String::new();
        for (d, s) in self.glyphs.iter().rev() {
            match d {
                Some(d) if *s >= min => digits.insert(0, char::from(b'0' + d)),
                _ => break,
            }
        }
        digits.parse().ok()
    }

    pub fn value(&self) -> Option<u32> {
        if self.text.is_empty() {
            None
        } else {
            self.text.parse().ok()
        }
    }
}

/// v1 `get_nrs_in_img`: upscale x8 (cubic), binarise bright text, segment, classify.
pub fn read_digits(img: &RgbImage) -> DigitRead {
    let gray = imgops::to_gray(img);
    let up = imgops::resize_gray(&gray, gray.width() * 8, gray.height() * 8, FilterType::CatmullRom);
    read_digits_bw(&binarize_bright_text(&up))
}

/// Classify every glyph of an already binarised (text = 255) image.
pub fn read_digits_bw(bw: &GrayImage) -> DigitRead {
    let mut r = DigitRead { text: String::new(), scores: vec![], glyphs: vec![], unsure: false };
    for g in segment_glyphs(bw) {
        let fg = g.pixels().filter(|p| p.0[0] != 0).count() as f32 / (g.width() * g.height()).max(1) as f32;
        if fg > 0.97 {
            continue; // solid blob, v1 discards it
        }
        let (d, s) = classify(&normalize_glyph(&g));
        r.scores.push(s);
        r.glyphs.push((d, s));
        match d {
            Some(d) => r.text.push(char::from(b'0' + d)),
            None => r.unsure = true,
        }
    }
    r
}

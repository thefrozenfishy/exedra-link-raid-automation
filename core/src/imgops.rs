//! The OpenCV / PIL operations the v1 tools use, on `image` buffers.
//!
//! v1 pixel constants (pads, gaps, min glyph area, the 2x/8x upscales) were tuned on a
//! ~1024x576 client. [`crop_v1`] rescales any crop to that size first so the constants
//! keep their meaning on a 2340x1080 phone.

use crate::layout::{Layout, PxRect};
use crate::vision::Frame;
use image::imageops::FilterType;
use image::{GrayImage, Luma, RgbImage};

/// Client height the v1 tools were tuned at.
pub const V1_HEIGHT: f32 = 576.0;

pub fn frame_to_rgb(f: &Frame) -> RgbImage {
    let mut out = RgbImage::new(f.width, f.height);
    for (i, px) in out.pixels_mut().enumerate() {
        px.0 = [f.rgba[i * 4], f.rgba[i * 4 + 1], f.rgba[i * 4 + 2]];
    }
    out
}

pub fn gray_to_frame(g: &GrayImage) -> Frame {
    let mut rgba = Vec::with_capacity((g.width() * g.height() * 4) as usize);
    for p in g.pixels() {
        rgba.extend_from_slice(&[p.0[0], p.0[0], p.0[0], 255]);
    }
    Frame::new(g.width(), g.height(), rgba)
}

/// Crop `rect` and scale it to v1 size (576p UI scale).
pub fn crop_v1(frame: &Frame, layout: &Layout, rect: PxRect) -> RgbImage {
    let crop = frame_to_rgb(&frame.crop(rect));
    let k = (V1_HEIGHT / 1080.0) / layout.scale();
    if (k - 1.0).abs() < 0.03 || crop.width() == 0 || crop.height() == 0 {
        return crop;
    }
    let (w, h) = (((crop.width() as f32) * k).round().max(1.0) as u32, ((crop.height() as f32) * k).round().max(1.0) as u32);
    // Downscaling (phone -> 576p): area-like filter. [APPROXIMATION of cv2.INTER_AREA]
    image::imageops::resize(&crop, w, h, if k < 1.0 { FilterType::Triangle } else { FilterType::CatmullRom })
}

/// The crop for OCR: the same size as [`crop_v1`] times `zoom` (v1's 576p scale), but resized in
/// one step from the screen's own pixels. Going through `crop_v1` first shrinks a 1080p phone crop
/// to about half and then enlarges it again, which blurred small text enough for Windows OCR to read
/// "y" as "v" ("Partv", "Plavable"). On PC (already 576p) this is exactly `crop_v1` then `zoom`x.
pub fn crop_for_ocr(frame: &Frame, layout: &Layout, rect: PxRect, zoom: u32) -> RgbImage {
    let crop = frame_to_rgb(&frame.crop(rect));
    let k = (V1_HEIGHT / 1080.0) / layout.scale();
    if crop.width() == 0 || crop.height() == 0 {
        return crop;
    }
    let (w, h) = if (k - 1.0).abs() < 0.03 {
        (crop.width(), crop.height())
    } else {
        (((crop.width() as f32) * k).round().max(1.0) as u32, ((crop.height() as f32) * k).round().max(1.0) as u32)
    };
    image::imageops::resize(&crop, w * zoom, h * zoom, FilterType::Triangle)
}

/// cv2.COLOR_RGB2GRAY weights.
pub fn to_gray(img: &RgbImage) -> GrayImage {
    let mut g = GrayImage::new(img.width(), img.height());
    for (x, y, p) in img.enumerate_pixels() {
        let v = 0.299 * p.0[0] as f32 + 0.587 * p.0[1] as f32 + 0.114 * p.0[2] as f32;
        g.put_pixel(x, y, Luma([v.round().clamp(0.0, 255.0) as u8]));
    }
    g
}

pub fn resize_gray(g: &GrayImage, w: u32, h: u32, filter: FilterType) -> GrayImage {
    image::imageops::resize(g, w.max(1), h.max(1), filter)
}

/// cv2.GaussianBlur(ksize=(3,3), sigma=0) uses sigma 0.8.
pub fn blur3(g: &GrayImage) -> GrayImage {
    imageproc::filter::gaussian_blur_f32(g, 0.8)
}

pub fn blur(g: &GrayImage, sigma: f32) -> GrayImage {
    imageproc::filter::gaussian_blur_f32(g, sigma)
}

/// Linear contrast stretch: the `lo`..`hi` quantiles of the pixel values become 0..255.
pub fn stretch(g: &GrayImage, lo: f32, hi: f32) -> GrayImage {
    let mut hist = [0u32; 256];
    for p in g.pixels() {
        hist[p.0[0] as usize] += 1;
    }
    let n = g.pixels().len().max(1) as f32;
    let quantile = |q: f32| {
        let mut acc = 0u32;
        for (v, c) in hist.iter().enumerate() {
            acc += c;
            if acc as f32 >= q * n {
                return v as f32;
            }
        }
        255.0
    };
    let (a, b) = (quantile(lo), quantile(hi));
    if b <= a {
        return g.clone();
    }
    let mut out = g.clone();
    for p in out.pixels_mut() {
        p.0[0] = (((p.0[0] as f32 - a) * 255.0 / (b - a)).clamp(0.0, 255.0)) as u8;
    }
    out
}

/// cv2.threshold(..., THRESH_BINARY + THRESH_OTSU) -> 0/255.
pub fn otsu(g: &GrayImage) -> GrayImage {
    let t = imageproc::contrast::otsu_level(g);
    let mut out = g.clone();
    for p in out.pixels_mut() {
        p.0[0] = if p.0[0] > t { 255 } else { 0 };
    }
    out
}

/// v1 `prepare_variants`: 2x linear upscale, 3x3 blur, Otsu. Returns (bw, gray).
pub fn prepare_variants(img: &RgbImage) -> (GrayImage, GrayImage) {
    let g = to_gray(img);
    let g = resize_gray(&g, g.width() * 2, g.height() * 2, FilterType::Triangle);
    let g = blur3(&g);
    (otsu(&g), g)
}

/// 255 where max(R,G,B) >= thresh.
pub fn brightness_mask(img: &RgbImage, thresh: u8) -> GrayImage {
    let mut m = GrayImage::new(img.width(), img.height());
    for (x, y, p) in img.enumerate_pixels() {
        let v = p.0[0].max(p.0[1]).max(p.0[2]);
        m.put_pixel(x, y, Luma([if v >= thresh { 255 } else { 0 }]));
    }
    m
}

pub fn invert(g: &GrayImage) -> GrayImage {
    let mut out = g.clone();
    for p in out.pixels_mut() {
        p.0[0] = 255 - p.0[0];
    }
    out
}

/// Pad with a constant value on all sides.
pub fn pad(g: &GrayImage, n: u32, value: u8) -> GrayImage {
    let mut out = GrayImage::from_pixel(g.width() + 2 * n, g.height() + 2 * n, Luma([value]));
    image::imageops::replace(&mut out, g, n as i64, n as i64);
    out
}

/// Sub-image [x0, x1) of columns.
pub fn cols(g: &GrayImage, x0: u32, x1: u32) -> GrayImage {
    image::imageops::crop_imm(g, x0, 0, x1.saturating_sub(x0).max(1), g.height()).to_image()
}

/// cv2.connectedComponentsWithStats stats row (8-connectivity), background excluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Component {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
    pub area: u32,
}

/// Components of non-zero pixels, in label order (raster order of first pixel, like OpenCV).
pub fn components(mask: &GrayImage) -> Vec<Component> {
    let (w, h) = mask.dimensions();
    let mut seen = vec![false; (w * h) as usize];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if seen[i] || mask.get_pixel(x, y).0[0] == 0 {
                continue;
            }
            seen[i] = true;
            stack.push((x, y));
            let (mut x0, mut y0, mut x1, mut y1, mut area) = (x, y, x, y, 0u32);
            while let Some((cx, cy)) = stack.pop() {
                area += 1;
                x0 = x0.min(cx);
                y0 = y0.min(cy);
                x1 = x1.max(cx);
                y1 = y1.max(cy);
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let (nx, ny) = (cx as i32 + dx, cy as i32 + dy);
                        if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                            continue;
                        }
                        let j = (ny as u32 * w + nx as u32) as usize;
                        if !seen[j] && mask.get_pixel(nx as u32, ny as u32).0[0] != 0 {
                            seen[j] = true;
                            stack.push((nx as u32, ny as u32));
                        }
                    }
                }
            }
            out.push(Component { left: x0, top: y0, width: x1 - x0 + 1, height: y1 - y0 + 1, area });
        }
    }
    out
}

/// `g` with an `m` px margin all round, in its border colour (median of the top and bottom rows),
/// so text that runs close to the crop's edges gets some room.
pub fn pad_gray(g: &GrayImage, m: u32) -> GrayImage {
    let mut edge: Vec<u8> = vec![];
    for x in 0..g.width() {
        edge.push(g.get_pixel(x, 0).0[0]);
        if g.height() > 1 {
            edge.push(g.get_pixel(x, g.height() - 1).0[0]);
        }
    }
    edge.sort_unstable();
    let bg = edge.get(edge.len() / 2).copied().unwrap_or(0);
    let mut out = GrayImage::from_pixel(g.width() + 2 * m, g.height() + 2 * m, image::Luma([bg]));
    image::imageops::replace(&mut out, g, m as i64, m as i64);
    out
}

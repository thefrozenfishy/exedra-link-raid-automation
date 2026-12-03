//! Throws odd images and rects at the image code the bot runs every tick; any panic is a bug.
use image::{imageops::FilterType, Luma, Rgb, RgbImage};
use lra_kernel::layout::{Layout, Platform, PxRect};
use lra_kernel::{digits, imgops, vision};
fn main() {
    let mut seed = 12345u64;
    let mut rnd = move || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed };
    let mut bad = 0;
    for case in 0..2500u32 {
        let w = (rnd() % 60) as u32; let h = (rnd() % 40) as u32;
        let mode = rnd() % 6;
        let mut img = RgbImage::new(w, h);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let v = match mode { 0 => 0, 1 => 255, 2 => (rnd() % 256) as u8, 3 => if rnd()%2==0 {0} else {255}, 4 => if (x / 3 + y / 5) % 2 == 0 { 250 } else { 10 }, _ => 128 };
            *p = Rgb([v, v, v]);
        }
        let r = std::panic::catch_unwind(|| {
            digits::read_digits(&img);
            let g = imgops::to_gray(&img);
            let mut up = imgops::resize_gray(&g, g.width() * 8, g.height() * 8, FilterType::CatmullRom);
            for p in up.pixels_mut() { *p = Luma([if p.0[0] > 170 { 255 } else { 0 }]); }
            digits::read_digits_bw(&up);
            imgops::otsu(&imgops::resize_gray(&g, g.width() * 2, g.height() * 2, FilterType::Triangle));
            imgops::blur3(&g);
        });
        if r.is_err() { println!("PANIC digits case {case} {w}x{h} mode {mode}"); bad += 1; }
    }
    // crops: rects partly or fully outside, empty, reversed; PC and phone layouts
    let frame = vision::Frame::new(1024, 576, vec![90; 1024 * 576 * 4]);
    for (fw, fh, plat) in [(1024u32, 576u32, Platform::Pc), (2340, 1080, Platform::Mobile)] {
        let layout = Layout::new(fw, fh, plat);
        let frame = if fw == 1024 { frame.clone() } else { vision::Frame::new(fw, fh, vec![90; (fw * fh * 4) as usize]) };
        for _ in 0..600 {
            let f = |r: u64| (r % 3000) as f32 - 500.0;
            let rect = PxRect { x0: f(rnd()), y0: f(rnd()), x1: f(rnd()), y1: f(rnd()) };
            let r = std::panic::catch_unwind(|| {
                let c = imgops::crop_v1(&frame, &layout, rect);
                digits::read_digits(&c);
                frame.mean_rgb(rect);
                frame.mean_rgb(vision::difficulty_sample_rect(&layout, rect));
                frame.crop(rect);
            });
            if r.is_err() { println!("PANIC crop {rect:?} on {fw}x{fh}"); bad += 1; break; }
        }
    }
    println!("{bad} panics");
}

//! Draw every region onto a screenshot to eyeball the layout mapping.
//! cargo run --example overlay -- <image> <pc|mobile> <safe_left> <safe_right> <out.png>
use lra_kernel::layout::{Layout, Platform};
use lra_kernel::regions::Regions;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut img = image::open(&a[1]).unwrap().to_rgba8();
    let os = if a[2] == "pc" { Platform::Pc } else { Platform::Mobile };
    let l = Layout::new(img.width(), img.height(), os).with_safe_area(a[3].parse().unwrap(), a[4].parse().unwrap());
    let r = Regions::builtin();
    let only: Option<Vec<String>> = a.get(6).map(|s| s.split(',').map(String::from).collect());
    for name in r.names() {
        if let Some(o) = &only { if !o.iter().any(|n| n == name) { continue; } }
        let d = r.def(name).unwrap();
        let col = if d.verified { [0, 255, 0, 255] } else { [255, 0, 255, 255] };
        let rows = d.count.max(1);
        for i in 0..rows {
            let rc = r.row(&l, name, i).unwrap();
            let (x0, y0, x1, y1) = rc.clamp_px(img.width() - 1, img.height() - 1);
            let (x1, y1) = (x1.max(x0 + 6), y1.max(y0 + 6));
            for t in 0..3u32 {
                for x in x0..=x1.min(img.width() - 1) {
                    for y in [y0 + t, y1.saturating_sub(t)] { if y < img.height() { img.put_pixel(x, y, image::Rgba(col)); } }
                }
                for y in y0..=y1.min(img.height() - 1) {
                    for x in [x0 + t, x1.saturating_sub(t)] { if x < img.width() { img.put_pixel(x, y, image::Rgba(col)); } }
                }
            }
        }
    }
    img.save(&a[5]).unwrap();
}

use lra_kernel::layout::{Layout, Platform};
use lra_kernel::regions::Regions;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (w, h, inset): (u32, u32, f32) = (a[1].parse().unwrap(), a[2].parse().unwrap(), a[3].parse().unwrap());
    let l = Layout::new(w, h, Platform::Mobile).with_safe_area(inset, inset);
    let r = Regions::builtin();
    for n in &a[4..] { println!("{n} {:?}", r.rect(&l, n).ok().or_else(|| r.tap_point(&l, n).ok().map(|(x,y)| lra_kernel::layout::PxRect{x0:x,y0:y,x1:x,y1:y}))); }
}

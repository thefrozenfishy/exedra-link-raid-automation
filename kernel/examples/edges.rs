//! Which heights along the left/right screen edges no region touches (where the Android bubble may sit).
use lra_kernel::layout::{Layout, Platform};
use lra_kernel::regions::Regions;
fn main() {
    for (w, h, inset) in [(2340u32, 1080u32, 110.0f32), (1920, 1080, 0.0), (2400, 1080, 0.0), (2960, 1440, 140.0)] {
        let l = Layout::new(w, h, Platform::Mobile).with_safe_area(inset, inset);
        let r = Regions::builtin();
        let band = 170.0 * h as f32 / 1080.0; // bubble 50dp ~ 150 px at 1080p + margin
        let mut used_l = vec![false; 100];
        let mut used_r = vec![false; 100];
        // only regions the bot reads or taps: every "name" quoted in raid.rs, the crys element
        // buttons, and the battle header's difficulty
        let src = include_str!("../src/raid.rs");
        let names: Vec<String> = r
            .names()
            .map(String::from)
            .filter(|n| src.contains(&format!("\"{n}\"")) || n.starts_with("crys_") && n.ends_with("_button") || n == "current_difficulty")
            .collect();
        for n in &names {
            let d = r.def(n).unwrap();
            let rects: Vec<_> = if d.point.is_some() {
                let (x, y) = r.tap_point(&l, n).unwrap();
                vec![(x - 40.0, y - 40.0, x + 40.0, y + 40.0)]
            } else {
                (0..d.count.max(1)).map(|i| { let q = if d.count > 1 { r.row(&l, n, i).unwrap() } else { r.rect(&l, n).unwrap() }; (q.x0, q.y0, q.x1, q.y1) }).collect()
            };
            for (x0, y0, x1, y1) in rects {
                for i in 0..100 {
                    let (a, b) = (i as f32 / 100.0 * h as f32, (i + 1) as f32 / 100.0 * h as f32);
                    if y1 > a && y0 < b {
                        if x0 < band { used_l[i] = true; }
                        if x1 > w as f32 - band { used_r[i] = true; }
                    }
                }
            }
        }
        let show = |u: &Vec<bool>| u.iter().map(|b| if *b { '#' } else { '.' }).collect::<String>();
        println!("{w}x{h} inset {inset}\n L {}\n R {}", show(&used_l), show(&used_r));
    }
}

//! The link raid's colour rules from v1, on top of the shared frame / colour code.

pub use exedra_core::vision::*;

use crate::layout::{Layout, PxRect};

/// v1 `get_color_diff_range` sample box: from the region's centre, 10 px right, 10 up / 5 down
/// at 576p (the size the v1 tool was tuned at), scaled to this layout.
pub fn difficulty_sample_rect(layout: &Layout, region: PxRect) -> PxRect {
    let k = layout.len(1080.0 / 576.0); // one 576p pixel in screen px
    let (mx, my) = (region.x0 + (region.width() / 2.0).floor(), region.y0 + (region.height() / 2.0).floor());
    PxRect { x0: mx, y0: my - 10.0 * k, x1: mx + 10.0 * k, y1: my + 5.0 * k }
}

/// v1 `_translate_hsv_to_difficulty_range`: difficulty band from the level badge colour.
/// Returns None where v1 returned {0} (unrecognised colour).
pub fn difficulty_band(c: Hsv) -> Option<std::ops::RangeInclusive<u8>> {
    let Hsv { h, s, v } = c;
    if 230.0 < h && h < 250.0 && s < 0.05 {
        return Some(17..=20); // white
    }
    if 30.0 < h && h < 70.0 && s < 0.15 && 0.65 > v && v > 0.25 {
        return Some(1..=4); // gray
    }
    if (h > 330.0 || h < 50.0) && s < 0.1 && v < 0.3 {
        return Some(1..=4); // black
    }
    if (h < 20.0 || h > 340.0) && s > 0.3 {
        return Some(9..=12); // red
    }
    if 80.0 < h && h < 160.0 && s > 0.15 {
        return Some(5..=8); // green
    }
    if 230.0 < h && h < 320.0 && s > 0.15 {
        return Some(13..=16); // purple
    }
    None
}

/// v1 `is_boss_dead`: the boss HP region goes dark.
pub fn is_boss_dead(mean: Rgb) -> bool {
    mean.hsv().v < 0.1
}

/// v1 `has_gold_crys_drop` per-slot test.
pub fn is_gold_crys(mean: Rgb) -> bool {
    0.65 > mean.g && mean.g > 0.55 && 0.35 > mean.b && mean.b >= 0.23
}

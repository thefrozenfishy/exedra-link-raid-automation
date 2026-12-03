//! Maps reference coordinates (the v1 tool's 16:9 fractions) onto any screen.
//!
//! The game positions UI with Unity anchors inside a safe area (`SafeArea`,
//! `ScreenAspectRange` in the client). Measured on a 2340x1080 phone against a
//! 1024x576 PC capture of the Backup Requests screen, every element follows
//!
//! ```text
//! x_px = safe_left + ax * safe_width + (x_ref - ax * REF_W) * scale
//! ```
//!
//! with `scale = height / REF_H` and `ax` the element's horizontal anchor
//! (0 = left safe edge, 0.5 = centred 16:9 block, 1 = right safe edge).
//! Vertical placement did not change on that phone (both are 1080 tall after
//! scaling), except bottom-anchored buttons that sit above the PC-only
//! key-hint bar, which is what `mobile_dy` covers.

use serde::{Deserialize, Serialize};

pub const REF_W: f32 = 1920.0;
pub const REF_H: f32 = 1080.0;
pub const REF_ASPECT: f32 = REF_W / REF_H;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Pc,
    Mobile,
}

#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct PxRect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl PxRect {
    pub fn center(&self) -> (f32, f32) {
        ((self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0)
    }
    pub fn width(&self) -> f32 {
        self.x1 - self.x0
    }
    pub fn height(&self) -> f32 {
        self.y1 - self.y0
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }
    /// Integer pixel bounds clamped to a `w`x`h` frame, with x0 <= x1 and y0 <= y1 (a rect off
    /// the frame or reversed comes out empty instead of underflowing in the caller).
    pub fn clamp_px(&self, w: u32, h: u32) -> (u32, u32, u32, u32) {
        let c = |v: f32, m: u32| v.round().clamp(0.0, m as f32) as u32;
        let (x0, y0) = (c(self.x0, w), c(self.y0, h));
        (x0, y0, c(self.x1, w).max(x0), c(self.y1, h).max(y0))
    }
}

/// The screen shapes the tools have been tested on: landscape width/height from 16:9 (PC, tablets
/// in 16:9) to 22:9 (the crys reader's `layouts` sweep; phones like 2340x1080 = 19.5:9 and
/// 2412x1080 = 20.1:9 run both tools). Narrower screens (foldables unfolded, ~4:3 tablets) are
/// letterboxed by a guess ([`Layout::scale`]) that nobody has checked.
pub const TESTED_ASPECT: (f32, f32) = (16.0 / 9.0, 22.0 / 9.0);

/// Whether a `w`x`h` screen (either orientation) is one of the [`TESTED_ASPECT`] shapes.
pub fn aspect_tested(w: u32, h: u32) -> bool {
    let (long, short) = (w.max(h) as f32, w.min(h).max(1) as f32);
    let a = long / short;
    a >= TESTED_ASPECT.0 - 0.02 && a <= TESTED_ASPECT.1 + 0.03
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub width: u32,
    pub height: u32,
    /// Safe-area insets in screen pixels (left/right). 0 on PC.
    pub safe_left: f32,
    pub safe_right: f32,
    pub platform: Platform,
}

/// Reference positions (REF px) of the two header landmarks used for calibration.
/// Top-left corner of the back arrow and of the menu grid on the Backup Requests /
/// Link Raid headers, from the PC capture.
pub const LANDMARK_BACK_REF_X: f32 = 34.0;
pub const LANDMARK_MENU_REF_X: f32 = 1800.0;

impl Layout {
    pub fn new(width: u32, height: u32, platform: Platform) -> Self {
        Layout { width, height, safe_left: 0.0, safe_right: 0.0, platform }
    }

    pub fn with_safe_area(mut self, left: f32, right: f32) -> Self {
        self.safe_left = left;
        self.safe_right = right;
        self
    }

    /// UI scale factor (screen px per reference px).
    /// [MEASURED] height-matched for aspect >= 16:9.
    /// [UNCERTAIN] narrower screens (tablets) assumed to match width instead.
    pub fn scale(&self) -> f32 {
        let aspect = self.width as f32 / self.height as f32;
        if aspect >= REF_ASPECT - 0.01 {
            self.height as f32 / REF_H
        } else {
            self.width as f32 / REF_W
        }
    }

    fn y_offset(&self) -> f32 {
        // Letterbox for narrower-than-16:9 screens. [UNCERTAIN]
        (self.height as f32 - REF_H * self.scale()).max(0.0) / 2.0
    }

    pub fn safe_width(&self) -> f32 {
        self.width as f32 - self.safe_left - self.safe_right
    }

    /// Reference x (0..REF_W) to screen x for anchor `ax`.
    pub fn map_x(&self, x_ref: f32, ax: f32) -> f32 {
        self.safe_left + ax * self.safe_width() + (x_ref - ax * REF_W) * self.scale()
    }

    fn dx(&self, mobile_dx: f32) -> f32 {
        if self.platform == Platform::Mobile { mobile_dx * self.scale() } else { 0.0 }
    }

    /// Reference y (0..REF_H) to screen y.
    pub fn map_y(&self, y_ref: f32, mobile_dy: f32) -> f32 {
        let dy = if self.platform == Platform::Mobile { mobile_dy } else { 0.0 };
        self.y_offset() + (y_ref + dy) * self.scale()
    }

    /// Fractions of the reference canvas (the v1 `0.23 * client_width` style) to a screen rect.
    pub fn rect(&self, f: [f32; 4], ax: f32, mobile_dy: f32) -> PxRect {
        self.rect_dxdy(f, ax, 0.0, mobile_dy)
    }

    /// Like [`Layout::rect`] with an extra horizontal shift (ref px) applied only on mobile.
    pub fn rect_dxdy(&self, f: [f32; 4], ax: f32, mobile_dx: f32, mobile_dy: f32) -> PxRect {
        let dx = self.dx(mobile_dx);
        PxRect {
            x0: self.map_x(f[0] * REF_W, ax) + dx,
            y0: self.map_y(f[1] * REF_H, mobile_dy),
            x1: self.map_x(f[2] * REF_W, ax) + dx,
            y1: self.map_y(f[3] * REF_H, mobile_dy),
        }
    }

    pub fn point(&self, f: [f32; 2], ax: f32, mobile_dy: f32) -> (f32, f32) {
        (self.map_x(f[0] * REF_W, ax), self.map_y(f[1] * REF_H, mobile_dy))
    }

    /// Length in reference px to screen px (for the v1 "10 px" style offsets, which were at 576p).
    pub fn len(&self, ref_px: f32) -> f32 {
        ref_px * self.scale()
    }

    /// Derive safe-area insets from where the header landmarks were found on screen
    /// (x of the back arrow's and the menu grid's top-left corner, in screen px).
    pub fn calibrate_from_landmarks(mut self, back_x: f32, menu_x: f32) -> Self {
        let s = self.scale();
        self.safe_left = (back_x - LANDMARK_BACK_REF_X * s).max(0.0);
        self.safe_right = (self.width as f32 - (menu_x + (REF_W - LANDMARK_MENU_REF_X) * s)).max(0.0);
        self
    }
}

/// One finger drag on a phone, top to bottom or the reverse. The Android shell either just drags
/// (link raid lists: a tap at the end could hit a Join button) or drags and then holds the finger
/// still at the end point (crys reader: the list stops instead of coasting, with no tap).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swipe {
    pub x: f32,
    pub y0: f32,
    pub y1: f32,
}

/// v1 wheel notches on the join / joined lists as phone swipes. [UNVERIFIED on mobile]
///
/// Positive notches = wheel down = the finger moves up. The drag is centred on the wheel point
/// `(x, y)` (v1 `scroll_location`, low in the list) and kept between 18 % and 92 % of the
/// height, so it never starts on the header or the bottom buttons. `notch_ref_px` is the list
/// distance of one wheel notch in reference px (tune with a recording). `to_end`: one swipe over
/// the whole band; the caller checks the list (v1 `is_scroll_at_bottom`) and asks again.
pub fn list_swipes(layout: &Layout, x: f32, y: f32, notches: i32, to_end: bool, notch_ref_px: f32) -> Vec<Swipe> {
    let h = layout.height as f32;
    let (top, bottom) = (0.18 * h, 0.92 * h);
    let band = bottom - top;
    let total = if to_end { band } else { (notches.unsigned_abs() as f32 * layout.len(notch_ref_px)).min(band * 6.0) };
    let mut out = vec![];
    let mut left = total;
    while left > 1.0 && out.len() < 20 {
        let d = left.min(band);
        // centre the drag on y, shifted to fit the band
        let y_hi = (y + d / 2.0).min(bottom).max(top + d);
        let y_lo = y_hi - d;
        let (y0, y1) = if notches > 0 { (y_hi, y_lo) } else { (y_lo, y_hi) };
        out.push(Swipe { x, y0, y1 });
        left -= d;
    }
    out
}

/// The crys reader's wheel scroll as phone swipes (Stock grid, detail panel). [MEASURED on
/// SM-S942B, 2026-11-28]
///
/// `(x, y)` is v1's wheel point: the very top of the list, level with the kioku screen's tab
/// bar. Swipes starting on the tabs or below the list (the Stock screen's Save button row starts
/// at ~0.86 h) are ignored by the game, so every swipe stays between 6 % of the height below the
/// wheel point and 0.84 h. Positive notches = wheel down = finger moves up.
/// `to_end`: only the top/bottom matters, so one swipe over the whole band; the caller checks the
/// screen and asks again if needed. Otherwise the distance is `notches * notch_ref_px` (scaled),
/// split into swipes of at most 0.35 h.
pub fn phone_swipes(layout: &Layout, x: f32, y: f32, notches: i32, to_end: bool, notch_ref_px: f32) -> Vec<Swipe> {
    let h = layout.height as f32;
    let top = y + 0.06 * h;
    let bottom = 0.84 * h;
    let band = (bottom - top).max(20.0);
    let (mut remaining, max_step) = if to_end {
        (-(notches.signum() as f32) * band, band)
    } else {
        (-(notches as f32) * layout.len(notch_ref_px), (0.35 * h).min(band))
    };
    let mut out = vec![];
    while remaining.abs() > 1.0 && out.len() < 20 {
        let d = remaining.clamp(-max_step, max_step);
        // finger down (d > 0): start at the top; finger up: end at the top
        let (y0, y1) = if d > 0.0 { (top, top + d) } else { (top - d, top) };
        out.push(Swipe { x, y0, y1 });
        remaining -= d;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::aspect_tested;

    #[test]
    fn tested_shapes() {
        assert!(aspect_tested(1920, 1080)); // 16:9 PC
        assert!(aspect_tested(1080, 2340)); // 19.5:9 phone, portrait numbers
        assert!(aspect_tested(2412, 1080));
        assert!(aspect_tested(2376, 968)); // a fold's outer screen (~22:9)
        assert!(!aspect_tested(2176, 1812)); // a fold unfolded (~6:5)
        assert!(!aspect_tested(2560, 1600)); // 16:10 tablet
        assert!(!aspect_tested(3200, 1080)); // wider than 22:9
    }
}

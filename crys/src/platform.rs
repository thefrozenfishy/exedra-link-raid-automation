//! What a shell must provide. The kernel drives the bot loop and calls these.
//!
//! PC (shells/cli): PrintWindow capture, SendInput clicks / wheel, Windows OCR; phone over adb.
//! Android (shells/android): AccessibilityService screenshots + gestures, ML Kit OCR.

use crate::layout::{Layout, PxRect};
use crate::vision::Frame;
use serde::{Deserialize, Serialize};

/// One recognised line of text with its box in frame pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextLine {
    pub text: String,
    pub rect: PxRect,
}

/// How to read an image (block of text or a single line; engines may ignore it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OcrMode {
    /// psm 6: a block of text
    Block,
    /// psm 7: a single line
    Line,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OcrRequest {
    pub mode: OcrMode,
    /// Allowed characters, if the engine supports it.
    pub whitelist: Option<String>,
}

impl OcrRequest {
    pub fn block() -> Self {
        OcrRequest { mode: OcrMode::Block, whitelist: None }
    }
    pub fn digits(mode: OcrMode) -> Self {
        OcrRequest { mode, whitelist: Some("0123456789".into()) }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Action {
    /// Tap / left click at screen px.
    Tap { x: f32, y: f32 },
    /// Scroll a list at (x, y) by v1 `scroll(clicks)` notches: positive = wheel down
    /// (towards the end of the list), negative = wheel up.
    /// PC: mouse wheel. Mobile: slow swipe of `notches * px_per_notch` (finger moves up for positive).
    /// `to_end`: the caller only wants to reach the top/bottom of the list (v1 used "enough"
    /// notches for that), so a phone may simply swipe further; overshooting is harmless.
    Scroll { x: f32, y: f32, notches: i32, to_end: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Debug)]
pub enum PlatformError {
    /// User pressed stop (Ctrl+Shift+Q / overlay stop). The bot unwinds cleanly.
    Stopped,
    /// Game window / screen not available right now.
    NoGame(String),
    Other(String),
}

pub type PResult<T> = Result<T, PlatformError>;

pub trait Platform {
    /// Grab the current game frame. Blocks while paused; returns `Stopped` once stopped.
    fn capture(&mut self) -> PResult<Frame>;

    /// Recognise text in an image the kernel already cropped and pre-processed.
    /// Engines without a page-mode or whitelist (ML Kit) ignore those hints; the kernel
    /// filters the text itself.
    fn ocr(&mut self, img: &Frame, req: &OcrRequest) -> PResult<String>;

    /// Recognise every text line with its box (in `img` pixels). Optional: without it the kernel
    /// falls back to reading fixed regions.
    fn ocr_lines(&mut self, _img: &Frame) -> PResult<Vec<TextLine>> {
        Err(PlatformError::Other("line OCR not supported".into()))
    }

    fn act(&mut self, action: Action) -> PResult<()>;

    /// Sleep `ms` (already multiplied by sleep_multiplier). Returns `Stopped` early if stopped.
    fn sleep(&mut self, ms: u64) -> PResult<()>;

    /// Wall clock, ms since unix epoch (UTC).
    fn now_ms(&self) -> i64;

    fn log(&mut self, level: LogLevel, msg: &str);

    /// Save a screenshot for the user (daily reward, gold drops, ...). `tag` is a folder name.
    fn save_screenshot(&mut self, frame: &Frame, tag: &str) -> PResult<()>;

    /// Screen geometry (size, safe area, platform). Re-queried after rotations / window resizes.
    fn layout(&mut self) -> PResult<Layout>;

    /// HTTP GET for the boss schedule / community list. None if offline.
    fn http_get(&mut self, url: &str) -> Option<String>;
}

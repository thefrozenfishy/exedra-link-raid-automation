//! What a shell must provide. The kernel drives the bot loop and calls these.
//!
//! PC shell: PrintWindow capture, SendInput clicks / wheel, Windows.Media.Ocr.
//! Android shell: AccessibilityService screenshots + dispatchGesture, ML Kit OCR.

use crate::layout::{Layout, PxRect};
use crate::vision::Frame;
use serde::{Deserialize, Serialize};

/// One recognised line of text with its box in frame pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextLine {
    pub text: String,
    pub rect: PxRect,
}

/// How to read an image. Mirrors the Tesseract page-segmentation modes v1 used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OcrMode {
    /// psm 6: a block of text
    Block,
    /// psm 7: a single line
    Line,
    /// psm 8: a single word
    Word,
    /// psm 10: a single character
    Char,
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
    /// Fast drag from (x, y0) to (x, y1) (v1 `fling`).
    Fling { x: f32, y0: f32, y1: f32 },
    /// v1 right-click at (x, y), which the game treats as "back". Android: GLOBAL_ACTION_BACK
    /// (the position is ignored).
    Back { x: f32, y: f32 },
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

    /// Save a screenshot for the user (daily reward, gold drops, ...). `tag` is a folder name: the
    /// file is `<tag>/<time>.png`. A `tag` ending in `.png` is the file itself (folders included),
    /// replaced if it exists (debug step screenshots).
    fn save_screenshot(&mut self, frame: &Frame, tag: &str) -> PResult<()>;

    /// Screen geometry (size, safe area, platform). Re-queried after rotations / window resizes.
    fn layout(&mut self) -> PResult<Layout>;

    /// HTTP GET for the boss schedule / community list. None if offline.
    fn http_get(&mut self, url: &str) -> Option<String>;

    /// A small text file the user can edit too (the PvP no-fight list, the PvP log): PC keeps it
    /// next to the exe, Android in the app's storage. None if it doesn't exist (or can't be kept).
    fn load_text(&mut self, _name: &str) -> Option<String> {
        None
    }

    /// Write such a file (whole content).
    fn save_text(&mut self, _name: &str, _text: &str) -> PResult<()> {
        Ok(())
    }

    /// Run the crys reader on the open Stock screen and wait for it (v1 `run_crys_reader`):
    /// PC starts `<exe> --auto --filename <name>`. Default: not available on this platform.
    fn run_crys_reader(&mut self, _exe: &str, _name: &str) -> PResult<()> {
        Err(PlatformError::Other("the crys reader can't be started from here".into()))
    }
}

impl std::fmt::Display for PlatformError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlatformError::Stopped => write!(f, "stopped"),
            PlatformError::NoGame(m) | PlatformError::Other(m) => write!(f, "{m}"),
        }
    }
}

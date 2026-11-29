//! Exedra link raid automation kernel.
//!
//! Everything that decides *what* to do lives here, meant to be shared by a Windows exe and an
//! Android app: screen layout (Unity safe-area anchors), named regions, settings, colour rules,
//! name matching, digit templates and the bot loop ([`raid`]). Its sibling is the crys reader's
//! kernel (exedra-crys-reader/kernel), which has the same layout model and a working Android app.
//! The shells only capture frames, run OCR, and perform taps/scrolls via [`platform::Platform`].

mod digit_templates;
pub mod digits;
pub mod form;
pub mod imgops;
pub mod layout;
pub mod names;
pub mod platform;
pub mod raid;
pub mod regions;
pub mod settings;
pub mod vision;

pub use layout::{Layout, Platform as Os, PxRect};
pub use platform::{Action, Platform, TextLine};
pub use regions::Regions;
pub use settings::Settings;
pub use vision::Frame;

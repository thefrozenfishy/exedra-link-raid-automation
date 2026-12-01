//! Exedra tools core: what the link raid bot (`kernel/`) and the crys reader (`crys/`) share.
//!
//! Screen layout (Unity safe-area anchors), named regions, frames and colour averages, image ops,
//! the digit templates and the [`platform::Platform`] interface that the shells (Windows exe,
//! Android app) implement with capture, OCR and taps / scrolls.

mod digit_templates;
pub mod digits;
pub mod imgops;
pub mod layout;
pub mod platform;
pub mod regions;
pub mod vision;

pub use layout::{Layout, Platform as Os, PxRect};
pub use platform::{Action, Platform, TextLine};
pub use regions::Regions;
pub use vision::Frame;

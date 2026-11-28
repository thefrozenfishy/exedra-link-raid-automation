//! Crys reader kernel: everything that decides *what* to do, shared by the Windows exe
//! (`shells/cli`) and the Android app (`shells/android`): screen layout (Unity safe-area anchors),
//! regions, digit templates, colour checks, name matching and the reading loop.
//! The shells only capture frames, run OCR and perform taps/scrolls via [`platform::Platform`].

pub mod crys;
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

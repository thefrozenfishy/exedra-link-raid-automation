//! Crys reader kernel: the reading loop ([`crys`]), its regions and name matching, shared by the
//! Windows exe and the Android app. Screen layout, frames, image ops, digits and the platform
//! interface come from `exedra-core` (re-exported below under their old paths), which the link
//! raid bot uses too. The shells only capture frames, run OCR and perform taps/scrolls via
//! [`platform::Platform`].

pub use exedra_core::{digits, imgops, layout, platform, vision};
pub mod crys;
pub mod reroll;
pub mod regions;

pub use layout::{Layout, Platform as Os, PxRect};
pub use platform::{Action, Platform, TextLine};
pub use regions::Regions;
pub use vision::Frame;

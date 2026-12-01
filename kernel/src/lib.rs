//! Exedra link raid automation kernel.
//!
//! Everything the link raid bot decides lives here, shared by the Windows exe and the Android app:
//! settings, its regions and colour rules, name matching and the bot loop ([`raid`]). Screen
//! layout, frames, image ops, digits and the platform interface come from `exedra-core` (re-exported
//! below under their old paths), which the crys reader (`crys/`) uses too. The shells only capture
//! frames, run OCR, and perform taps/scrolls via [`platform::Platform`].

pub use exedra_core::{digits, imgops, layout, platform};
pub mod form;
pub mod names;
pub mod raid;
pub mod regions;
pub mod settings;
pub mod vision;

pub use layout::{Layout, Platform as Os, PxRect};
pub use platform::{Action, Platform, TextLine};
pub use regions::Regions;
pub use settings::Settings;
pub use vision::Frame;

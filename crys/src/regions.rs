//! The crys reader's regions (`regions_crys.toml`).

pub use exedra_core::regions::*;

const REGIONS_CRYS_TOML: &str = include_str!("regions_crys.toml");

/// The built-in crys reader regions.
pub fn crys() -> Regions {
    Regions::parse(REGIONS_CRYS_TOML).expect("built-in regions_crys.toml is valid")
}

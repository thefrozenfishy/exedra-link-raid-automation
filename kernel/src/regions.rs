//! The link raid's regions (`regions.toml`, generated from the v1 tool).

pub use exedra_core::regions::*;

const REGIONS_TOML: &str = include_str!("regions.toml");

/// The built-in link raid regions.
pub fn builtin() -> Regions {
    Regions::parse(REGIONS_TOML).expect("built-in regions.toml is valid")
}

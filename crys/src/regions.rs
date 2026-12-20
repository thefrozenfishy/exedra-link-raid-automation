//! The crys reader's regions (`regions_crys.toml`).

pub use exedra_core::regions::*;

const REGIONS_CRYS_TOML: &str = include_str!("regions_crys.toml");

/// The built-in crys reader regions.
pub fn crys() -> Regions {
    Regions::parse(REGIONS_CRYS_TOML).expect("built-in regions_crys.toml is valid")
}

const REGIONS_REROLL_TOML: &str = include_str!("regions_reroll.toml");

/// The built-in crys reroller regions (Boost Effect screens).
pub fn reroll() -> Regions {
    Regions::parse(REGIONS_REROLL_TOML).expect("built-in regions_reroll.toml is valid")
}

//! Named screen regions, loaded from `regions.toml` (generated from the v1 tool).

use crate::layout::{Layout, PxRect};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const REGIONS_TOML: &str = include_str!("regions.toml");

fn default_ax() -> f32 {
    0.5
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RegionDef {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point: Option<[f32; 2]>,
    #[serde(default = "default_ax")]
    pub ax: f32,
    #[serde(default)]
    pub mobile_dy: f32,
    /// Extra horizontal shift (ref px) on mobile, for elements that move inside their container.
    #[serde(default)]
    pub mobile_dx: f32,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub pc_only: bool,
    /// Repeated rows: index i shifts y by `step_y * i` (fraction of height).
    #[serde(default)]
    pub step_y: f32,
    #[serde(default)]
    pub count: u32,
}

#[derive(Clone, Debug)]
pub struct Regions {
    defs: BTreeMap<String, RegionDef>,
}

#[derive(Debug)]
pub struct UnknownRegion(pub String);

impl Regions {
    pub fn builtin() -> Self {
        Self::parse(REGIONS_TOML).expect("built-in regions.toml is valid")
    }

    /// Merge a user override file (same format). Lets anchors be tuned on a new
    /// phone without rebuilding. Fields not given in the override keep their value.
    pub fn apply_overrides(&mut self, src: &str) -> Result<usize, toml::de::Error> {
        let table: toml::Table = toml::from_str(src)?;
        let mut n = 0;
        for (name, v) in table {
            let mut base = match self.defs.get(&name) {
                Some(d) => toml::Value::try_from(d.clone()).expect("RegionDef serialises").as_table().cloned().unwrap(),
                None => toml::Table::new(),
            };
            if let toml::Value::Table(t) = v {
                base.extend(t);
            }
            let def: RegionDef = toml::Value::Table(base).try_into()?;
            self.defs.insert(name, def);
            n += 1;
        }
        Ok(n)
    }

    pub fn parse(src: &str) -> Result<Self, toml::de::Error> {
        Ok(Regions { defs: toml::from_str(src)? })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.defs.keys().map(|s| s.as_str())
    }

    pub fn def(&self, name: &str) -> Option<&RegionDef> {
        self.defs.get(name)
    }

    fn get(&self, name: &str) -> Result<&RegionDef, UnknownRegion> {
        self.defs.get(name).ok_or_else(|| UnknownRegion(name.to_string()))
    }

    /// Screen rect of a region. Point regions get a zero-size rect.
    pub fn rect(&self, layout: &Layout, name: &str) -> Result<PxRect, UnknownRegion> {
        self.row(layout, name, 0)
    }

    /// Screen rect of row `i` of a repeated region.
    pub fn row(&self, layout: &Layout, name: &str, i: u32) -> Result<PxRect, UnknownRegion> {
        let d = self.get(name)?;
        let dy = d.step_y * i as f32;
        let f = match (d.rect, d.point) {
            (Some(r), _) => [r[0], r[1] + dy, r[2], r[3] + dy],
            (None, Some(p)) => [p[0], p[1] + dy, p[0], p[1] + dy],
            _ => return Err(UnknownRegion(name.to_string())),
        };
        Ok(layout.rect_dxdy(f, d.ax, d.mobile_dx, d.mobile_dy))
    }

    /// Where to tap for a region: the point, or the centre of the rect.
    pub fn tap_point(&self, layout: &Layout, name: &str) -> Result<(f32, f32), UnknownRegion> {
        Ok(self.rect(layout, name)?.center())
    }

    /// Battle header difficulty label; its x depends on the boss name width
    /// (v1 `boss_to_offset`). [UNVERIFIED on mobile]
    pub fn current_difficulty(&self, layout: &Layout, boss_offset: f32) -> PxRect {
        layout.rect([boss_offset, 0.06, boss_offset + 0.02, 0.11], 0.5, 0.0)
    }
}

/// v1 `boss_to_offset`: x fraction where the difficulty number starts in the battle header.
pub fn boss_to_offset(boss: &str) -> f32 {
    match boss.trim().to_lowercase().as_str() {
        "sandbox" => 0.45,
        "spindle" => 0.452,
        "horse" => 0.387,
        "wheel" => 0.36,
        "ai" => 0.407,
        "kumo" => 0.432,
        "walpy" => 0.46,
        "yagi" => 0.438,
        "birdcage" => 0.45,
        "darkness" => 0.45,
        "dessert" => 0.455,
        _ => 0.36,
    }
}

//! Named screen regions of the crys reader, loaded from `regions_crys.toml`.

use crate::layout::{Layout, PxRect};
use serde::Deserialize;
use std::collections::BTreeMap;

const REGIONS_CRYS_TOML: &str = include_str!("regions_crys.toml");

fn default_ax() -> f32 {
    0.5
}

#[derive(Clone, Debug, Deserialize, serde::Serialize)]
pub struct RegionDef {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point: Option<[f32; 2]>,
    /// Horizontal Unity anchor inside the safe area: 0 left edge, 0.5 centred 16:9 block, 1 right edge.
    #[serde(default = "default_ax")]
    pub ax: f32,
    /// Position checked on a phone capture.
    #[serde(default)]
    pub verified: bool,
}

#[derive(Clone, Debug)]
pub struct Regions {
    defs: BTreeMap<String, RegionDef>,
}

#[derive(Debug)]
pub struct UnknownRegion(pub String);

impl Regions {
    pub fn crys() -> Self {
        Self::parse(REGIONS_CRYS_TOML).expect("built-in regions_crys.toml is valid")
    }

    pub fn parse(src: &str) -> Result<Self, toml::de::Error> {
        Ok(Regions { defs: toml::from_str(src)? })
    }

    /// Merge a user override file (same format), to tune anchors on a new phone without
    /// rebuilding. Fields not given keep their value.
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

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.defs.keys().map(|s| s.as_str())
    }

    pub fn def(&self, name: &str) -> Option<&RegionDef> {
        self.defs.get(name)
    }

    /// Screen rect of a region. Point regions get a zero-size rect.
    pub fn rect(&self, layout: &Layout, name: &str) -> Result<PxRect, UnknownRegion> {
        let d = self.defs.get(name).ok_or_else(|| UnknownRegion(name.to_string()))?;
        let f = match (d.rect, d.point) {
            (Some(r), _) => r,
            (None, Some(p)) => [p[0], p[1], p[0], p[1]],
            _ => return Err(UnknownRegion(name.to_string())),
        };
        Ok(layout.rect(f, d.ax))
    }

    /// Where to tap for a region: the point, or the centre of the rect.
    pub fn tap_point(&self, layout: &Layout, name: &str) -> Result<(f32, f32), UnknownRegion> {
        Ok(self.rect(layout, name)?.center())
    }
}

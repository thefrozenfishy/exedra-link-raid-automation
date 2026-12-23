//! Crys reroller: rolls a crystalis's three boost effects with the game's Auto Roll until the
//! targets the user set are perm-locked. This module is the part that needs no screen: the boost
//! effect table (from the game's master data), reading a slot's text into an effect and tier,
//! which targets to roll for next, and which rolled slots to lock.
//!
//! How a run goes (the screens are in `reroll_screens`): on the Boost Effect Roll screen the three
//! slots are read; any slot that fits a target and isn't locked yet is perm-locked; otherwise
//! Auto Roll opens, which forgets its conditions every time, so they are set again: rarity S
//! (tiers 9 and 10) and the effects of the highest-priority group still missing, max rolls (500),
//! Roll. The game stops on the first S roll of a ticked effect, or after 500 rolls; then the slots
//! are read again. S covers two tiers, so a stop doesn't mean a fit: a 4.5% crit rate is S, but
//! not a 5% target, and isn't locked.

/// The ten boost effects (`selectionAbilityEffectId` 31..40).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Effect {
    MaxHp,
    Atk,
    Def,
    Spd,
    CritRate,
    CritDmg,
    BreakEffect,
    HpRecovery,
    DebuffHit,
    DebuffRes,
}

pub const EFFECTS: [Effect; 10] = [
    Effect::MaxHp,
    Effect::Atk,
    Effect::Def,
    Effect::Spd,
    Effect::CritRate,
    Effect::CritDmg,
    Effect::BreakEffect,
    Effect::HpRecovery,
    Effect::DebuffHit,
    Effect::DebuffRes,
];

impl Effect {
    /// As the Auto Roll conditions list it.
    pub fn label(self) -> &'static str {
        match self {
            Effect::MaxHp => "Max HP",
            Effect::Atk => "ATK",
            Effect::Def => "DEF",
            Effect::Spd => "SPD",
            Effect::CritRate => "Critical Rate",
            Effect::CritDmg => "Critical DMG",
            Effect::BreakEffect => "Break Effect",
            Effect::HpRecovery => "HP Recovery Amount",
            Effect::DebuffHit => "Debuff Hit Rate",
            Effect::DebuffRes => "Debuff RES",
        }
    }

    /// For settings files.
    pub fn key(self) -> &'static str {
        match self {
            Effect::MaxHp => "max_hp",
            Effect::Atk => "atk",
            Effect::Def => "def",
            Effect::Spd => "spd",
            Effect::CritRate => "crit_rate",
            Effect::CritDmg => "crit_dmg",
            Effect::BreakEffect => "break_effect",
            Effect::HpRecovery => "hp_recovery",
            Effect::DebuffHit => "debuff_hit",
            Effect::DebuffRes => "debuff_res",
        }
    }

    pub fn from_key(k: &str) -> Option<Effect> {
        EFFECTS.iter().copied().find(|e| e.key() == k)
    }

    /// Rarest first: the old reroller's permalock order (crit before break effect before SPD
    /// before the flat stats; HP recovery last). Targets are rolled for one group at a time.
    pub fn priority(self) -> u8 {
        match self {
            Effect::CritRate | Effect::CritDmg => 0,
            Effect::BreakEffect => 1,
            Effect::Spd => 2,
            Effect::MaxHp | Effect::DebuffRes | Effect::DebuffHit => 3,
            Effect::Def | Effect::Atk => 4,
            Effect::HpRecovery => 9,
        }
    }

    /// The values of this effect, tier (`rarity`) 1..10 ascending. SPD has 4: tiers 1, 2, 8, 10.
    pub fn tiers(self) -> impl Iterator<Item = &'static (Effect, u8, f32, &'static str)> {
        TIERS.iter().filter(move |t| t.0 == self)
    }

    /// The description of this effect at `tier`, if it has that tier.
    pub fn describe(self, tier: u8) -> Option<&'static str> {
        self.tiers().find(|t| t.1 == tier).map(|t| t.3)
    }
}

/// The lowest tier the game's rarity S covers.
pub const S_MIN_TIER: u8 = 9;

/// `getSelectionAbilityMstList` (selectionAbilityType 2, en-Latn, 2026-12-20): effect, tier
/// (`rarity`), value, description.
pub static TIERS: &[(Effect, u8, f32, &str)] = &[
    (Effect::MaxHp, 1, 40.0_f32, "Max HP +40"),
    (Effect::MaxHp, 2, 82.0_f32, "Max HP +82"),
    (Effect::MaxHp, 3, 124.0_f32, "Max HP +124"),
    (Effect::MaxHp, 4, 166.0_f32, "Max HP +166"),
    (Effect::MaxHp, 5, 208.0_f32, "Max HP +208"),
    (Effect::MaxHp, 6, 251.0_f32, "Max HP +251"),
    (Effect::MaxHp, 7, 293.0_f32, "Max HP +293"),
    (Effect::MaxHp, 8, 335.0_f32, "Max HP +335"),
    (Effect::MaxHp, 9, 377.0_f32, "Max HP +377"),
    (Effect::MaxHp, 10, 420.0_f32, "Max HP +420"),
    (Effect::Atk, 1, 6.0_f32, "ATK +6"),
    (Effect::Atk, 2, 7.0_f32, "ATK +7"),
    (Effect::Atk, 3, 8.0_f32, "ATK +8"),
    (Effect::Atk, 4, 9.0_f32, "ATK +9"),
    (Effect::Atk, 5, 10.0_f32, "ATK +10"),
    (Effect::Atk, 6, 12.0_f32, "ATK +12"),
    (Effect::Atk, 7, 15.0_f32, "ATK +15"),
    (Effect::Atk, 8, 20.0_f32, "ATK +20"),
    (Effect::Atk, 9, 30.0_f32, "ATK +30"),
    (Effect::Atk, 10, 60.0_f32, "Increases ATK by 60."),
    (Effect::Def, 1, 5.0_f32, "DEF +5"),
    (Effect::Def, 2, 6.0_f32, "DEF +6"),
    (Effect::Def, 3, 7.0_f32, "DEF +7"),
    (Effect::Def, 4, 8.0_f32, "DEF +8"),
    (Effect::Def, 5, 9.0_f32, "DEF +9"),
    (Effect::Def, 6, 10.0_f32, "DEF +10"),
    (Effect::Def, 7, 11.0_f32, "DEF +11"),
    (Effect::Def, 8, 15.0_f32, "DEF +15"),
    (Effect::Def, 9, 23.0_f32, "DEF +23"),
    (Effect::Def, 10, 45.0_f32, "DEF +45"),
    (Effect::Spd, 1, 1.0_f32, "Increases SPD by 1."),
    (Effect::Spd, 2, 2.0_f32, "Increases SPD by 2."),
    (Effect::Spd, 8, 3.0_f32, "Increases SPD by 3."),
    (Effect::Spd, 10, 4.0_f32, "Increases SPD by 4."),
    (Effect::CritRate, 1, 0.5_f32, "Increases critical rate by 0.5%."),
    (Effect::CritRate, 2, 1.0_f32, "Increases critical rate by 1%."),
    (Effect::CritRate, 3, 1.5_f32, "Increases critical rate by 1.5%."),
    (Effect::CritRate, 4, 2.0_f32, "Increases critical rate by 2%."),
    (Effect::CritRate, 5, 2.5_f32, "Increases critical rate by 2.5%."),
    (Effect::CritRate, 6, 3.0_f32, "Increases critical rate by 3%."),
    (Effect::CritRate, 7, 3.5_f32, "Increases critical rate by 3.5%."),
    (Effect::CritRate, 8, 4.0_f32, "Increases critical rate by 4%."),
    (Effect::CritRate, 9, 4.5_f32, "Increases critical rate by 4.5%."),
    (Effect::CritRate, 10, 5.0_f32, "Increases critical rate by 5%."),
    (Effect::CritDmg, 1, 0.9_f32, "Increases critical DMG by 0.9%."),
    (Effect::CritDmg, 2, 1.8_f32, "Increases critical DMG by 1.8%."),
    (Effect::CritDmg, 3, 2.7_f32, "Increases critical DMG by 2.7%."),
    (Effect::CritDmg, 4, 3.6_f32, "Increases critical DMG by 3.6%."),
    (Effect::CritDmg, 5, 4.5_f32, "Increases critical DMG by 4.5%."),
    (Effect::CritDmg, 6, 5.4_f32, "Increases critical DMG by 5.4%."),
    (Effect::CritDmg, 7, 6.3_f32, "Increases critical DMG by 6.3%."),
    (Effect::CritDmg, 8, 7.2_f32, "Increases critical DMG by 7.2%."),
    (Effect::CritDmg, 9, 8.1_f32, "Increases critical DMG by 8.1%."),
    (Effect::CritDmg, 10, 10.0_f32, "Increases critical DMG by 10%."),
    (Effect::BreakEffect, 1, 5.0_f32, "Increases break effect by 5%."),
    (Effect::BreakEffect, 2, 5.2_f32, "Increases break effect by 5.2%."),
    (Effect::BreakEffect, 3, 5.4_f32, "Increases break effect by 5.4%."),
    (Effect::BreakEffect, 4, 5.6_f32, "Increases break effect by 5.6%."),
    (Effect::BreakEffect, 5, 5.8_f32, "Increases break effect by 5.8%."),
    (Effect::BreakEffect, 6, 6.0_f32, "Increases break effect by 6%."),
    (Effect::BreakEffect, 7, 6.2_f32, "Increases break effect by 6.2%."),
    (Effect::BreakEffect, 8, 6.4_f32, "Increases break effect by 6.4%."),
    (Effect::BreakEffect, 9, 6.6_f32, "Increases break effect by 6.6%."),
    (Effect::BreakEffect, 10, 12.0_f32, "Increases break effect by 12%."),
    (Effect::HpRecovery, 1, 1.0_f32, "Increases HP recovery amount by 1%."),
    (Effect::HpRecovery, 2, 1.2_f32, "Increases HP recovery amount by 1.2%."),
    (Effect::HpRecovery, 3, 1.5_f32, "Increases HP recovery amount by 1.5%."),
    (Effect::HpRecovery, 4, 2.0_f32, "Increases HP recovery amount by 2%."),
    (Effect::HpRecovery, 5, 2.5_f32, "Increases HP recovery amount by 2.5%."),
    (Effect::HpRecovery, 6, 3.0_f32, "Increases HP recovery amount by 3%."),
    (Effect::HpRecovery, 7, 3.5_f32, "Increases HP recovery amount by 3.5%."),
    (Effect::HpRecovery, 8, 4.0_f32, "Increases HP recovery amount by 4%."),
    (Effect::HpRecovery, 9, 4.5_f32, "Increases HP recovery amount by 4.5%."),
    (Effect::HpRecovery, 10, 8.0_f32, "Increases HP recovery amount by 8%."),
    (Effect::DebuffHit, 1, 1.0_f32, "Increases debuff hit rate by 1%."),
    (Effect::DebuffHit, 2, 1.2_f32, "Increases debuff hit rate by 1.2%."),
    (Effect::DebuffHit, 3, 1.5_f32, "Increases debuff hit rate by 1.5%."),
    (Effect::DebuffHit, 4, 2.0_f32, "Increases debuff hit rate by 2%."),
    (Effect::DebuffHit, 5, 2.5_f32, "Increases debuff hit rate by 2.5%."),
    (Effect::DebuffHit, 6, 3.0_f32, "Increases debuff hit rate by 3%."),
    (Effect::DebuffHit, 7, 3.5_f32, "Increases debuff hit rate by 3.5%."),
    (Effect::DebuffHit, 8, 4.0_f32, "Increases debuff hit rate by 4%."),
    (Effect::DebuffHit, 9, 4.5_f32, "Increases debuff hit rate by 4.5%."),
    (Effect::DebuffHit, 10, 8.0_f32, "Increases debuff hit rate by 8%."),
    (Effect::DebuffRes, 1, 1.0_f32, "Increases debuff RES by 1%."),
    (Effect::DebuffRes, 2, 1.2_f32, "Increases debuff RES by 1.2%."),
    (Effect::DebuffRes, 3, 1.5_f32, "Increases debuff RES by 1.5%."),
    (Effect::DebuffRes, 4, 2.0_f32, "Increases debuff RES by 2%."),
    (Effect::DebuffRes, 5, 2.5_f32, "Increases debuff RES by 2.5%."),
    (Effect::DebuffRes, 6, 3.0_f32, "Increases debuff RES by 3%."),
    (Effect::DebuffRes, 7, 3.5_f32, "Increases debuff RES by 3.5%."),
    (Effect::DebuffRes, 8, 4.0_f32, "Increases debuff RES by 4%."),
    (Effect::DebuffRes, 9, 4.5_f32, "Increases debuff RES by 4.5%."),
    (Effect::DebuffRes, 10, 8.0_f32, "Increases Debuff RES by 8%."),
];

/// What a slot reads: its effect and tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rolled {
    pub effect: Effect,
    pub tier: u8,
}

/// A slot's text read into an effect and tier: the effect from its words, the tier from the
/// value. OCR noise is allowed for: a dropped decimal point ("45%" for 4.5%), stray characters.
/// "???" (never rolled) and anything unreadable give None.
pub fn parse_slot(text: &str) -> Option<Rolled> {
    let t = text.to_lowercase();
    let words: String = t.chars().filter(|c| c.is_ascii_alphabetic()).collect();
    let effect = if words.contains("critical") || words.contains("crit") {
        if words.contains("dmg") || words.contains("drng") || words.contains("dng") {
            Effect::CritDmg
        } else {
            Effect::CritRate
        }
    } else if words.contains("break") {
        Effect::BreakEffect
    } else if words.contains("recovery") || words.contains("recov") {
        Effect::HpRecovery
    } else if words.contains("hitrate") || (words.contains("debuff") && words.contains("hit")) {
        Effect::DebuffHit
    } else if words.contains("res") && words.contains("debuff") {
        Effect::DebuffRes
    } else if words.contains("spd") {
        Effect::Spd
    } else if words.contains("hp") {
        Effect::MaxHp
    } else if words.contains("atk") {
        Effect::Atk
    } else if words.contains("def") {
        Effect::Def
    } else {
        return None;
    };
    // the number: the last run of digits (with a decimal point in it)
    let mut nums: Vec<String> = vec![];
    let mut cur = String::new();
    for c in t.chars() {
        if c.is_ascii_digit() || (c == '.' && !cur.is_empty() && !cur.contains('.')) {
            cur.push(c);
        } else if !cur.is_empty() {
            nums.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        nums.push(cur);
    }
    // The top HP recovery roll (8%) doesn't fit its slot: the game cuts it to "Increases HP
    // recovery amount by …" (2026-12-21 screenshot), the others fit. So cut off with no number
    // is the 8%.
    if effect == Effect::HpRecovery && nums.is_empty() {
        let tail: String = t.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '…')).collect();
        if tail.ends_with('…') || tail.ends_with("..") || tail.ends_with("by") {
            return Some(Rolled { effect, tier: 10 });
        }
    }
    let raw = nums.last()?.trim_end_matches('.');
    let v: f32 = raw.parse().ok()?;
    let find = |v: f32| effect.tiers().find(|t| (t.2 - v).abs() < 1e-3).map(|t| t.1);
    // as read, then with a dropped decimal point put back ("45" -> 4.5, "81" -> 8.1)
    let tier = find(v).or_else(|| if raw.contains('.') { None } else { find(v / 10.0) })?;
    Some(Rolled { effect, tier })
}

/// What the user rolls for: an effect at this tier or better (9 = any S, 10 = the top value).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub effect: Effect,
    pub min_tier: u8,
}

impl Target {
    pub fn fits(&self, r: Rolled) -> bool {
        r.effect == self.effect && r.tier >= self.min_tier
    }
}

/// One of the crys's three slots: what it reads and whether it is perm-locked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub rolled: Option<Rolled>,
    pub locked: bool,
}

/// The targets not yet met by a locked slot.
pub fn missing(targets: &[Target], slots: &[Slot]) -> Vec<Target> {
    targets
        .iter()
        .copied()
        .filter(|t| !slots.iter().any(|s| s.locked && s.rolled.is_some_and(|r| t.fits(r))))
        .collect()
}

/// Every target is in a slot now, locked or not: done (the last one needs no lock, and with
/// the other two locked the game may not allow locking the third).
pub fn all_met(targets: &[Target], slots: &[Slot]) -> bool {
    targets.iter().all(|t| slots.iter().any(|s| s.rolled.is_some_and(|r| t.fits(r))))
}

/// Unlocked slots that fit a missing target of the highest priority still missing, each target
/// at most once (best tier first when two slots fit the same one). A rolled target of a lower
/// priority is not locked while a rarer one is missing: locking SPD +4 before crit rate 5%
/// takes a slot and the lock items for the whole crit hunt (the old reroller's rule too).
pub fn to_lock(targets: &[Target], slots: &[Slot]) -> Vec<usize> {
    let miss = missing(targets, slots);
    let Some(top) = miss.iter().map(|t| t.effect.priority()).min() else { return vec![] };
    let mut out = vec![];
    for t in miss.into_iter().filter(|t| t.effect.priority() == top) {
        let best = slots
            .iter()
            .enumerate()
            .filter(|(i, s)| !s.locked && !out.contains(i) && s.rolled.is_some_and(|r| t.fits(r)))
            .max_by_key(|(_, s)| s.rolled.map(|r| r.tier));
        if let Some((i, _)) = best {
            out.push(i);
        }
    }
    out.sort_unstable();
    out
}

/// The effects to tick in Auto Roll: the missing targets of the highest priority. Empty when
/// all targets are locked, or when no slot is left to roll (all three locked).
pub fn next_group(targets: &[Target], slots: &[Slot]) -> Vec<Effect> {
    if slots.iter().filter(|s| s.locked).count() >= 3 {
        return vec![];
    }
    let miss = missing(targets, slots);
    let Some(top) = miss.iter().map(|t| t.effect.priority()).min() else { return vec![] };
    let mut g: Vec<Effect> = miss.iter().filter(|t| t.effect.priority() == top).map(|t| t.effect).collect();
    g.dedup();
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(effect: Effect, tier: u8) -> Option<Rolled> {
        Some(Rolled { effect, tier })
    }

    #[test]
    fn table() {
        assert_eq!(TIERS.len(), 94);
        assert_eq!(Effect::Spd.tiers().map(|t| t.1).collect::<Vec<_>>(), vec![1, 2, 8, 10]);
        assert_eq!(Effect::CritRate.describe(10), Some("Increases critical rate by 5%."));
        for e in EFFECTS {
            assert_eq!(e.tiers().last().unwrap().1, 10, "{e:?}");
            assert_eq!(Effect::from_key(e.key()), Some(e));
        }
    }

    #[test]
    fn slots_read() {
        assert_eq!(parse_slot("Increases critical rate by 4.5%."), r(Effect::CritRate, 9));
        assert_eq!(parse_slot("Increases critical rate by 45%"), r(Effect::CritRate, 9));
        assert_eq!(parse_slot("Increases critical DMG by 10%."), r(Effect::CritDmg, 10));
        assert_eq!(parse_slot("Increases critical DMG by 8.1%."), r(Effect::CritDmg, 9));
        assert_eq!(parse_slot("Max HP +40"), r(Effect::MaxHp, 1));
        assert_eq!(parse_slot("Max HP +420"), r(Effect::MaxHp, 10));
        assert_eq!(parse_slot("ATK +9"), r(Effect::Atk, 4));
        assert_eq!(parse_slot("Increases ATK by 60."), r(Effect::Atk, 10));
        assert_eq!(parse_slot("DEF +45"), r(Effect::Def, 10));
        assert_eq!(parse_slot("Increases SPD by 4."), r(Effect::Spd, 10));
        assert_eq!(parse_slot("Increases SPD by 3."), r(Effect::Spd, 8));
        assert_eq!(parse_slot("Increases debuff RES by 1.5%."), r(Effect::DebuffRes, 3));
        assert_eq!(parse_slot("Increases Debuff RES by 8%."), r(Effect::DebuffRes, 10));
        assert_eq!(parse_slot("Increases debuff hit rate by 4.5%."), r(Effect::DebuffHit, 9));
        assert_eq!(parse_slot("Increases HP recovery amount by 2%."), r(Effect::HpRecovery, 4));
        // the 8% is cut off by the game
        assert_eq!(parse_slot("Increases HP recovery amount by …"), r(Effect::HpRecovery, 10));
        assert_eq!(parse_slot("Increases HP recovery amount by ..."), r(Effect::HpRecovery, 10));
        assert_eq!(parse_slot("Increases HP recovery amount by"), r(Effect::HpRecovery, 10));
        assert_eq!(parse_slot("Increases HP recovery"), None);
        assert_eq!(parse_slot("Increases break effect by 12%."), r(Effect::BreakEffect, 10));
        assert_eq!(parse_slot("???"), None);
        assert_eq!(parse_slot("Increases critical rate by 7%."), None);
    }

    #[test]
    fn plan() {
        let cr5 = Target { effect: Effect::CritRate, min_tier: 10 };
        let cd10 = Target { effect: Effect::CritDmg, min_tier: 10 };
        let spd4 = Target { effect: Effect::Spd, min_tier: 10 };
        let targets = [cr5, cd10, spd4];
        let open = |rolled| Slot { rolled, locked: false };
        let locked = |rolled| Slot { rolled, locked: true };
        // nothing yet: crit rate and crit DMG first
        let s = [open(r(Effect::MaxHp, 1)), open(r(Effect::CritRate, 9)), open(r(Effect::DebuffRes, 4))];
        assert_eq!(next_group(&targets, &s), vec![Effect::CritRate, Effect::CritDmg]);
        // 4.5% is S but not the 5% asked for: not locked
        assert!(to_lock(&targets, &s).is_empty());
        // 5% rolled: lock it
        let s = [open(r(Effect::MaxHp, 1)), open(r(Effect::CritRate, 10)), open(r(Effect::DebuffRes, 4))];
        assert_eq!(to_lock(&targets, &s), vec![1]);
        // locked: crit DMG left in the top group
        let s = [open(r(Effect::MaxHp, 1)), locked(r(Effect::CritRate, 10)), open(r(Effect::DebuffRes, 4))];
        assert_eq!(next_group(&targets, &s), vec![Effect::CritDmg]);
        // both crits locked: SPD
        let s = [locked(r(Effect::CritDmg, 10)), locked(r(Effect::CritRate, 10)), open(r(Effect::Atk, 4))];
        assert_eq!(next_group(&targets, &s), vec![Effect::Spd]);
        // two fits in one roll: both locked
        let s = [open(r(Effect::CritDmg, 10)), open(r(Effect::CritRate, 10)), open(r(Effect::Atk, 4))];
        assert_eq!(to_lock(&targets, &s), vec![0, 1]);
        // SPD +4 rolled while crit rate 5% is missing: not locked yet (2026-12-20 run)
        let s = [open(r(Effect::Atk, 8)), open(r(Effect::MaxHp, 5)), open(r(Effect::Spd, 10))];
        assert!(to_lock(&targets, &s).is_empty());
        assert_eq!(next_group(&targets, &s), vec![Effect::CritRate, Effect::CritDmg]);
        // ... nor with crit DMG still missing after crit rate is locked
        let s = [locked(r(Effect::CritRate, 10)), open(r(Effect::MaxHp, 5)), open(r(Effect::Spd, 10))];
        assert!(to_lock(&targets, &s).is_empty());
        // both crits locked: now SPD +4 is locked
        let s = [locked(r(Effect::CritRate, 10)), locked(r(Effect::CritDmg, 10)), open(r(Effect::Spd, 10))];
        assert_eq!(to_lock(&targets, &s), vec![2]);
        // two locked and the third rolled: done, without locking it (2026-12-20 run)
        let s = [locked(r(Effect::CritRate, 10)), locked(r(Effect::CritDmg, 10)), open(r(Effect::Spd, 10))];
        assert!(all_met(&targets, &s));
        // a target missing: not done
        let s = [locked(r(Effect::CritRate, 10)), locked(r(Effect::CritDmg, 10)), open(r(Effect::Spd, 8))];
        assert!(!all_met(&targets, &s));
        // all done
        let s = [locked(r(Effect::CritDmg, 10)), locked(r(Effect::CritRate, 10)), locked(r(Effect::Spd, 10))];
        assert!(next_group(&targets, &s).is_empty() && missing(&targets, &s).is_empty());
        // "any S" crit rate takes 4.5%
        let any = [Target { effect: Effect::CritRate, min_tier: 9 }];
        assert_eq!(to_lock(&any, &[open(r(Effect::CritRate, 9))]), vec![0]);
    }
}

// ---------------------------------------------------------------- the run

use crate::imgops;
use crate::layout::{Layout, PxRect};
use crate::platform::{Action, LogLevel, OcrRequest, PResult, Platform, PlatformError, TextLine};
use crate::regions::Regions;
use crate::vision::Frame;
use image::imageops::FilterType;

/// What the reroller runs with.
#[derive(Clone, Debug)]
pub struct RerollOptions {
    pub targets: Vec<Target>,
    pub sleep_multiplier: f32,
    pub debug: bool,
}

/// The screens the reroller works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// "Boost Effect Roll": the crys's three slots, locks, Auto Roll
    Roll,
    /// "Boost Effect Auto Roll": rarity and effect conditions, number of rolls
    AutoConfig,
    /// "Drawing": auto rolling ("Auto Roll: 426 / 500")
    Drawing,
    /// "Roll Results": the auto roll stopped (a match, or out of rolls)
    Results,
    Unknown,
}

/// The conditions list's label text for an effect, normalised (letters only, lower case).
fn label_key(e: Effect) -> String {
    e.label().to_lowercase().chars().filter(|c| c.is_ascii_alphabetic()).collect()
}

/// A conditions line that holds this effect's label (letters compared, so checkbox glyphs and
/// stray marks around it don't matter; no label's letters contain another's).
pub fn is_label(text: &str, e: Effect) -> bool {
    // "Ma×HP": OCR's multiplication sign for an x
    let t: String = text.to_lowercase().replace(['×', '✕', '✗'], "x").chars().filter(|c| c.is_ascii_alphabetic()).collect();
    let k = label_key(e);
    if t.contains(&k) {
        // "Effect" (the heading) is not "Break Effect", "Critical Rate" not "Debuff Hit Rate"
        return true;
    }
    // one misread letter in a long label
    if k.len() >= 8 && t.len() >= k.len() && (0..=t.len() - k.len()).any(|i| sequence_ratio(&t[i..i + k.len()], &k) >= 0.88) {
        return true;
    }
    // "Max HP" (5 letters): one letter lost, added or misread ("mahp", "maxhr", "maxihp"), but only
    // as the whole line, so no other label's letters can pass
    k.len() >= 5 && k.len() < 8 && t.len() + 1 >= k.len() && t.len() <= k.len() + 1 && sequence_ratio(&t, &k) >= 0.8
}

/// Lines the OCR split on one row ("Max" | "HP") put back together, left to right.
pub fn join_same_row(mut lines: Vec<TextLine>) -> Vec<TextLine> {
    lines.sort_by(|a, b| a.rect.y0.total_cmp(&b.rect.y0));
    let mut out: Vec<TextLine> = vec![];
    for l in lines {
        let cy = (l.rect.y0 + l.rect.y1) / 2.0;
        if let Some(p) = out.last_mut() {
            let (py0, py1) = (p.rect.y0, p.rect.y1);
            if cy > py0 && cy < py1 {
                if l.rect.x0 < p.rect.x0 {
                    p.text = format!("{} {}", l.text, p.text);
                } else {
                    p.text = format!("{} {}", p.text, l.text);
                }
                p.rect = PxRect { x0: p.rect.x0.min(l.rect.x0), y0: py0.min(l.rect.y0), x1: p.rect.x1.max(l.rect.x1), y1: py1.max(l.rect.y1) };
                continue;
            }
        }
        out.push(l);
    }
    out
}

/// difflib-style similarity, as in the crys reader.
fn sequence_ratio(a: &str, b: &str) -> f64 {
    crate::crys::sequence_ratio(a, b)
}

/// After this many looks at a screen it doesn't know, the run stops.
const MAX_UNKNOWN: u32 = 20;

pub struct Reroller<'a, P: Platform> {
    p: &'a mut P,
    layout: Layout,
    regions: Regions,
    opts: RerollOptions,
    frame: Option<Frame>,
    /// slots this run perm-locked (in case a lock doesn't read on screen)
    locked: [bool; 3],
    /// the effects ticked at the next Auto Roll
    group: Vec<Effect>,
    batches: u32,
    unknown: u32,
}

impl<'a, P: Platform> Reroller<'a, P> {
    pub fn new(p: &'a mut P, opts: RerollOptions) -> PResult<Self> {
        let layout = p.layout()?;
        Ok(Reroller {
            p,
            layout,
            regions: crate::regions::reroll(),
            opts,
            frame: None,
            locked: [false; 3],
            group: vec![],
            batches: 0,
            unknown: 0,
        })
    }

    fn log(&mut self, level: LogLevel, msg: impl AsRef<str>) {
        self.p.log(level, msg.as_ref());
    }

    fn sleep(&mut self, secs: f32) -> PResult<()> {
        self.frame = None;
        self.p.sleep((secs * self.opts.sleep_multiplier * 1000.0) as u64)
    }

    fn frame(&mut self) -> PResult<&Frame> {
        if self.frame.is_none() {
            self.frame = Some(self.p.capture()?);
        }
        Ok(self.frame.as_ref().unwrap())
    }

    fn rect(&self, name: &str) -> PxRect {
        self.regions.rect(&self.layout, name).unwrap_or_else(|e| panic!("unknown reroll region {}", e.0))
    }

    fn tap_at(&mut self, label: &str, x: f32, y: f32) -> PResult<()> {
        self.log(LogLevel::Debug, format!("click {label} ({x:.0},{y:.0})"));
        self.p.act(Action::Tap { x, y })?;
        self.frame = None;
        Ok(())
    }

    fn tap(&mut self, name: &str) -> PResult<()> {
        let (x, y) = self.rect(name).center();
        self.tap_at(name, x, y)
    }

    /// A region's text, read Otsu black-and-white and grey at twice the size.
    fn read_variants(&mut self, name: &str) -> PResult<Vec<String>> {
        let r = self.rect(name);
        let layout = self.layout;
        let img = imgops::crop_for_ocr(self.frame()?, &layout, r, 2);
        let g = imgops::to_gray(&img);
        let mut out = vec![];
        for (v, tag) in [(imgops::otsu(&g), "bw"), (g, "gray")] {
            let f = imgops::gray_to_frame(&imgops::pad(&v, 10, v.get_pixel(0, 0).0[0]));
            if self.opts.debug {
                self.p.save_screenshot(&f, &format!("debug/reroll/{name}_{tag}"))?;
            }
            out.push(self.p.ocr(&f, &OcrRequest::block())?.replace('\n', " ").trim().to_string());
        }
        self.log(LogLevel::Debug, format!("{name} > {out:?}"));
        Ok(out)
    }

    /// A region's text: the longer of the two reads.
    fn read(&mut self, name: &str) -> PResult<String> {
        let alnum = |t: &String| t.chars().filter(|c| c.is_alphanumeric()).count();
        Ok(self.read_variants(name)?.into_iter().max_by_key(alnum).unwrap_or_default())
    }

    /// A button's label (letters, lower case): light text on a light button, so the brightest
    /// 15% of the crop is taken as the text (Otsu and plain grey read nothing there).
    fn read_button(&mut self, name: &str) -> PResult<String> {
        let r = self.rect(name);
        let layout = self.layout;
        let g = imgops::to_gray(&imgops::crop_for_ocr(self.frame()?, &layout, r, 2));
        let mut vals: Vec<u8> = g.pixels().map(|p| p.0[0]).collect();
        if vals.is_empty() {
            return Ok(String::new());
        }
        vals.sort_unstable();
        let t = vals[(vals.len() as f32 * 0.85) as usize];
        let mut bw = g.clone();
        for p in bw.pixels_mut() {
            p.0[0] = if p.0[0] > t { 0 } else { 255 };
        }
        let f = imgops::gray_to_frame(&imgops::pad(&bw, 10, 255));
        let raw = self.p.ocr(&f, &OcrRequest::block())?;
        let out: String = raw.to_lowercase().chars().filter(|c| c.is_ascii_alphabetic()).collect();
        self.log(LogLevel::Debug, format!("{name} > {raw:?}"));
        Ok(out)
    }

    /// A slot: the first read that is a boost effect.
    fn read_rolled(&mut self, name: &str) -> PResult<Option<Rolled>> {
        Ok(self.read_variants(name)?.iter().find_map(|t| parse_slot(t)))
    }

    /// Every text line in a region, boxes in screen px (small windows upscaled first).
    fn lines(&mut self, name: &str) -> PResult<Vec<TextLine>> {
        let r = self.rect(name);
        let f = self.frame()?.crop(r);
        let k = if self.layout.height < 800 { 2u32 } else { 1 };
        let img = if k == 1 {
            f
        } else {
            let rgba = image::RgbaImage::from_raw(f.width, f.height, f.rgba).expect("frame");
            let up = image::imageops::resize(&rgba, f.width * k, f.height * k, FilterType::CatmullRom);
            Frame::new(up.width(), up.height(), up.into_raw())
        };
        let mut lines = self.p.ocr_lines(&img)?;
        let kf = k as f32;
        for l in &mut lines {
            l.rect = PxRect { x0: r.x0 + l.rect.x0 / kf, y0: r.y0 + l.rect.y0 / kf, x1: r.x0 + l.rect.x1 / kf, y1: r.y0 + l.rect.y1 / kf };
        }
        if self.opts.debug {
            let found: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
            self.log(LogLevel::Debug, format!("{name} lines: {found:?}"));
        }
        Ok(lines)
    }

    /// Which screen this is, by its title.
    pub fn screen(&mut self) -> PResult<Screen> {
        let t: String = self.read("title_box")?.to_lowercase().chars().filter(|c| c.is_ascii_alphabetic()).collect();
        if t.contains("boost") || t.contains("effect") {
            return Ok(if t.contains("auto") { Screen::AutoConfig } else { Screen::Roll });
        }
        // the centred titles ("Drawing", "Roll Results") are in a decorative font that OCRs as
        // noise; the line under the slots reads cleanly
        let l: String = self.read("result_line")?.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        if l.contains("autoroll") {
            return Ok(Screen::Drawing);
        }
        if l.contains("obtained") || l.contains("specified") {
            return Ok(Screen::Results);
        }
        // the rolls ran out without a match: no message, "Back" and "Auto Roll Again"
        if self.read_button("results_right_button")?.contains("again") {
            return Ok(Screen::Results);
        }
        Ok(Screen::Unknown)
    }

    /// The three slots of the Boost Effect Roll screen.
    pub fn read_slots(&mut self) -> PResult<[Option<Rolled>; 3]> {
        let mut out = [None; 3];
        for (i, o) in out.iter_mut().enumerate() {
            *o = self.read_rolled(&format!("slot_{i}"))?;
        }
        Ok(out)
    }

    /// Which slots are perm-locked: the next roll shows their own value instead of "???".
    pub fn read_locks(&mut self) -> PResult<[bool; 3]> {
        let mut out = [false; 3];
        for (i, o) in out.iter_mut().enumerate() {
            *o = self.read_rolled(&format!("next_slot_{i}"))?.is_some();
        }
        Ok(out)
    }

    /// Perm-lock slot `i`: tap its Perm icon (no dialog: the cost just adds the lock items), then
    /// check the slot's next value shows it, tapping once more if not.
    fn perm_lock(&mut self, i: usize) -> PResult<()> {
        for attempt in 0..2 {
            self.tap(&format!("perm_{i}"))?;
            self.sleep(1.0)?;
            if self.read_locks()?[i] {
                self.locked[i] = true;
                return Ok(());
            }
            if attempt == 0 {
                self.log(LogLevel::Debug, format!("slot {} doesn't show as locked yet, tapping Perm again", i + 1));
            }
        }
        Err(PlatformError::Other(format!("Could not perm-lock slot {} (out of Enduring Drop Locks?)", i + 1)))
    }

    /// Where to tap to tick `e` in the Auto Roll conditions: its column's checkbox, at the
    /// height of its label. None when the label isn't in view.
    pub fn find_label(&mut self, e: Effect) -> PResult<Option<(f32, f32)>> {
        let mut seen = vec![];
        for (col, tick) in [("conditions_left", "tick_left"), ("conditions_right", "tick_right")] {
            let lines = join_same_row(self.lines(col)?);
            if let Some(l) = lines.iter().find(|l| is_label(&l.text, e)) {
                let x = self.rect(tick).center().0;
                return Ok(Some((x, (l.rect.y0 + l.rect.y1) / 2.0)));
            }
            seen.extend(lines.into_iter().map(|l| l.text));
        }
        self.log(LogLevel::Debug, format!("\"{}\" not among the conditions read: {seen:?}", e.label()));
        Ok(None)
    }

    /// Set up Auto Roll for `group`: rarity S, the effects, the most rolls, Roll.
    fn start_auto_roll(&mut self) -> PResult<()> {
        let group = self.group.clone();
        if group.is_empty() {
            self.log(LogLevel::Warn, "Auto Roll is open with nothing to roll for: back");
            let (x, y) = self.rect("title_box").center();
            return self.p.act(Action::Back { x, y });
        }
        self.sleep(0.5)?;
        self.tap("rarity_s")?;
        self.sleep(0.3)?;
        // Max HP / ATK / DEF / SPD show before scrolling: tick what's in view, then scroll to the
        // end of the list for the rest
        let mut left: Vec<Effect> = vec![];
        for e in &group {
            match self.find_label(*e)? {
                Some((x, y)) => {
                    self.tap_at(&format!("tick {}", e.label()), x, y)?;
                    self.sleep(0.3)?;
                }
                None => left.push(*e),
            }
        }
        if !left.is_empty() {
            let (x, y) = self.rect("conditions_scroll").center();
            self.p.act(Action::Scroll { x, y, notches: 10, to_end: true })?;
            self.sleep(1.0)?;
            for e in &left {
                let Some((x, y)) = self.find_label(*e)? else {
                    return Err(PlatformError::Other(format!("Auto Roll: \"{}\" not found in the conditions", e.label())));
                };
                self.tap_at(&format!("tick {}", e.label()), x, y)?;
                self.sleep(0.3)?;
            }
        }
        self.tap("auto_max")?;
        self.sleep(0.5)?;
        let count = self.read("auto_count")?;
        self.batches += 1;
        let names: Vec<&str> = group.iter().map(|e| e.label()).collect();
        self.log(LogLevel::Info, format!("Auto roll {}: S {} ({count})", self.batches, names.join(" / ")));
        self.tap("auto_go")?;
        self.sleep(2.0)
    }

    /// Roll until every target is in a slot (or the user stops it).
    pub fn run(&mut self) -> PResult<()> {
        let names: Vec<String> = self.opts.targets.iter().map(|t| t.effect.describe(t.min_tier).unwrap_or("?").to_string()).collect();
        self.log(LogLevel::Info, format!("Rolling for: {}", names.join(", ")));
        loop {
            self.frame = None;
            let screen = self.screen()?;
            if screen != Screen::Unknown {
                self.unknown = 0;
            }
            match screen {
                Screen::Roll => {
                    let rolled = self.read_slots()?;
                    let shown = self.read_locks()?;
                    let slots: Vec<Slot> = (0..3).map(|i| Slot { rolled: rolled[i], locked: shown[i] || self.locked[i] }).collect();
                    let shown: Vec<String> = slots
                        .iter()
                        .map(|s| {
                            let d = s.rolled.and_then(|r| r.effect.describe(r.tier)).unwrap_or("???");
                            if s.locked { format!("{d} (locked)") } else { d.to_string() }
                        })
                        .collect();
                    self.log(LogLevel::Info, format!("Slots: {}", shown.join(" | ")));
                    if all_met(&self.opts.targets, &slots) {
                        self.log(LogLevel::Info, "All targets hit, done");
                        return Ok(());
                    }
                    let lock = to_lock(&self.opts.targets, &slots);
                    if !lock.is_empty() {
                        for i in lock {
                            let d = slots[i].rolled.and_then(|r| r.effect.describe(r.tier)).unwrap_or("?");
                            self.log(LogLevel::Info, format!("Perm locking slot {}: {d}", i + 1));
                            self.perm_lock(i)?;
                        }
                        continue;
                    }
                    self.group = next_group(&self.opts.targets, &slots);
                    if self.group.is_empty() {
                        self.log(LogLevel::Warn, "Targets are missing but no slot is left to roll, stopping");
                        return Ok(());
                    }
                    self.tap("auto_roll_button")?;
                    self.sleep(1.5)?;
                }
                Screen::AutoConfig => self.start_auto_roll()?,
                Screen::Drawing => self.sleep(1.5)?,
                Screen::Results => {
                    let line = self.read("result_line")?;
                    let mut got = vec![];
                    for i in 0..3 {
                        let r = self.read_rolled(&format!("result_slot_{i}"))?;
                        got.push(r.and_then(|r| r.effect.describe(r.tier)).unwrap_or("?").to_string());
                    }
                    self.log(LogLevel::Info, format!("Auto roll stopped: {} ({line})", got.join(" | ")));
                    // out of rolls with no match: "Auto Roll Again" (same conditions); after a
                    // match: "Back" to the slots
                    if self.read_button("results_right_button")?.contains("again") {
                        self.batches += 1;
                        self.log(LogLevel::Info, format!("No match in 500 rolls, Auto Roll Again ({})", self.batches));
                        self.tap("results_right_button")?;
                        self.sleep(2.0)?;
                    } else {
                        self.tap("results_back")?;
                        self.sleep(1.5)?;
                    }
                }
                Screen::Unknown => {
                    self.unknown += 1;
                    if self.unknown >= MAX_UNKNOWN {
                        return Err(PlatformError::Other(
                            "Not on the Boost Effect screens: open a crys's Boost Effect Roll and start again".into(),
                        ));
                    }
                    self.sleep(1.0)?;
                }
            }
        }
    }
}

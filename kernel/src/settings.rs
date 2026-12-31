//! Settings shared by both shells. Stored as JSON; the v1 `.ini` can be imported.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Internal value for the EX level, treated as above 20 (v1 `EX_HOST_DIFF`).
pub const EX_DIFF: u8 = 21;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub default_team: String,
    /// e.g. "4,8-12,ex"
    pub join_diff: String,
    pub host_diff: String,
    pub auto_host: bool,
    pub first_host_of_the_day_diff: String,
    pub debug_mode: bool,
    pub document_daily_reward: bool,
    pub refill_lp: bool,
    /// LP refills a day at most (the game allows 10).
    pub lp_refills: u32,
    /// PC only: window title of the game.
    pub exe_name: String,
    pub join_friends: bool,
    pub ignore_hates: bool,
    pub join_community: bool,
    pub only_join_friends_and_community: bool,
    pub join_friends_and_community_max_difficulty: String,
    pub automatically_turn_on_auto: bool,
    pub boss: String,
    pub use_online_boss: bool,
    pub sleep_multiplier: f32,
    pub continue_past_new_day: bool,
}

/// LP refills (rings) the game allows a day.
pub const LP_REFILLS_A_DAY: u32 = 10;
/// QP refills (Magical Cubes) the game allows a day.
pub const QP_REFILLS_A_DAY: u32 = 8;

impl Default for General {
    fn default() -> Self {
        General {
            default_team: "LR Auto".into(),
            join_diff: "4-8".into(),
            host_diff: "4".into(),
            auto_host: true,
            first_host_of_the_day_diff: "8".into(),
            debug_mode: false,
            document_daily_reward: true,
            refill_lp: false,
            lp_refills: 10,
            exe_name: "MadokaExedra".into(),
            join_friends: false,
            ignore_hates: false,
            join_community: false,
            only_join_friends_and_community: false,
            join_friends_and_community_max_difficulty: String::new(),
            automatically_turn_on_auto: false,
            boss: "Wheel".into(),
            use_online_boss: true,
            sleep_multiplier: 1.0,
            continue_past_new_day: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crystalis {
    pub swap_to_crys_farm_after_link_raid: bool,
    pub swap_to_link_raid_after_crys_farm: bool,
    pub document_crys_when_out_of_qp: bool,
    pub crys_reader_exe_name: String,
    pub document_ex_drops: bool,
    pub document_gold_drops: bool,
    pub team: String,
    pub element: Element,
    pub refill_qp: bool,
    /// QP refills a day at most (the game allows 8).
    pub qp_refills: u32,
}

impl Default for Crystalis {
    fn default() -> Self {
        Crystalis {
            swap_to_crys_farm_after_link_raid: true,
            swap_to_link_raid_after_crys_farm: true,
            document_crys_when_out_of_qp: true,
            crys_reader_exe_name: "crys_reader.exe".into(),
            document_ex_drops: true,
            document_gold_drops: true,
            team: "Crys Farm".into(),
            element: Element::Aqua,
            refill_qp: false,
            qp_refills: 8,
        }
    }
}

/// [chores]: the daily chores done once at the daily reset (see raid/chores.rs).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chores {
    pub daily_chores: bool,
    /// 5 skips of the top Kioku upgrade quest (50 QP)
    pub kioku_exp_qp: bool,
    /// add today's QP with Magical Cubes (never with Magica Stones)
    pub qp_cubes: bool,
    /// "Link raid" or "Crys farming"
    pub after_chores: String,
    /// the day's free PvP plays (Player Match)
    pub pvp: bool,
    /// "135", "90" or "45": the opponents' points tag to look for
    pub pvp_target: String,
    /// no allowed opponent at the target (after 5 refreshes): try the next lower tag, else stop
    pub pvp_lower: bool,
    /// note each result in pvp_log.txt and add players it lost to to the no-fight list
    pub pvp_avoid_losses: bool,
    /// fight an opponent whose name doesn't read (it can't be checked against the list)
    pub pvp_fight_unreadable: bool,
    /// play the event quests' free plays (the next uncleared battle of each event)
    pub events: bool,
    /// the team for them; empty: the kill team
    pub event_team: String,
}

impl Default for Chores {
    fn default() -> Self {
        Chores {
            daily_chores: false,
            kioku_exp_qp: true,
            qp_cubes: true,
            after_chores: "Link raid".into(),
            pvp: false,
            pvp_target: "135".into(),
            pvp_lower: true,
            pvp_avoid_losses: true,
            pvp_fight_unreadable: true,
            events: true,
            event_team: String::new(),
        }
    }
}

impl Chores {
    /// The points tags to try, best first: the target, then lower ones if allowed.
    pub fn pvp_tiers(&self) -> Vec<u32> {
        let t: u32 = self.pvp_target.trim().parse().unwrap_or(135);
        let all = [135u32, 90, 45];
        let from = all.iter().position(|&x| x == t).unwrap_or(0);
        if self.pvp_lower { all[from..].to_vec() } else { vec![all[from]] }
    }

    pub fn then_crys_farming(&self) -> bool {
        self.after_chores.replace(' ', "").eq_ignore_ascii_case("crysfarming")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Element {
    Flame,
    Aqua,
    Forest,
    Light,
    Dark,
    Void,
}

impl Element {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_lowercase().as_str() {
            "flame" => Element::Flame,
            "aqua" => Element::Aqua,
            "forest" => Element::Forest,
            "light" => Element::Light,
            "dark" => Element::Dark,
            "void" => Element::Void,
            _ => return None,
        })
    }
    /// Region name of the element's button on the crystalis stage list.
    pub fn button_region(self) -> &'static str {
        match self {
            Element::Flame => "crys_flame_button",
            Element::Aqua => "crys_aqua_button",
            Element::Forest => "crys_forest_button",
            Element::Light => "crys_light_button",
            Element::Dark => "crys_dark_button",
            Element::Void => "crys_void_button",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub general: General,
    /// Difficulty ("1".."20", "ex") -> team name. Empty values are ignored.
    pub team_overrides: BTreeMap<String, String>,
    pub crystalis: Crystalis,
    pub chores: Chores,
}

#[derive(Debug, PartialEq)]
pub struct SettingsError(pub String);

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// "ex" -> 21, "7" -> 7.
pub fn parse_diff(text: &str) -> Option<u8> {
    let t = text.trim().to_lowercase();
    if t == "ex" {
        return Some(EX_DIFF);
    }
    t.parse::<u8>().ok().filter(|d| (1..=20).contains(d))
}

/// "4,8-12,ex" -> [4, 8, 9, 10, 11, 12, 21] (order kept like v1).
pub fn parse_diff_list(spec: &str) -> Result<Vec<u8>, SettingsError> {
    let mut out = Vec::new();
    for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        if let Some((a, b)) = part.split_once('-') {
            let (a, b) = (parse_diff(a), parse_diff(b));
            match (a, b) {
                (Some(a), Some(b)) if a <= b => out.extend(a..=b),
                _ => return Err(SettingsError(format!("bad difficulty range '{part}'"))),
            }
        } else {
            out.push(parse_diff(part).ok_or_else(|| SettingsError(format!("bad difficulty '{part}'")))?);
        }
    }
    if out.is_empty() {
        return Err(SettingsError("join_diff is empty".into()));
    }
    Ok(out)
}

/// v1 team-name comparison key: spaces removed, lowercase.
pub fn team_key(name: &str) -> String {
    name.replace(' ', "").to_lowercase()
}

/// Settings resolved into what the bot needs (v1 module-level globals).
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub levels_to_find: Vec<u8>,
    pub join_max_difficulty: u8,
    pub host_diff: u8,
    pub first_host_diff: u8,
    /// Difficulty 1..=21 -> team key.
    pub teams: BTreeMap<u8, String>,
    pub default_team: String,
    pub other_team: String,
    pub kill_team: String,
    pub crys_team: String,
}

impl Settings {
    pub fn from_json(s: &str) -> Result<Self, SettingsError> {
        serde_json::from_str(s).map_err(|e| SettingsError(e.to_string()))
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("settings serialise")
    }

    /// Import the v1 `link-raid-automation-settings.ini`. Unknown keys are ignored,
    /// missing keys keep their defaults.
    pub fn from_legacy_ini(src: &str) -> Result<Self, SettingsError> {
        let mut s = Settings::default();
        let mut section = String::new();
        for raw in src.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim().to_lowercase();
                continue;
            }
            let Some((k, v)) = line.split_once('=').or_else(|| line.split_once(':')) else { continue };
            let (k, v) = (k.trim().to_lowercase(), v.trim().to_string());
            s.set_legacy(&section, &k, v)?;
        }
        Ok(s)
    }

    fn set_legacy(&mut self, section: &str, key: &str, v: String) -> Result<(), SettingsError> {
        let b = |v: &str| -> Result<bool, SettingsError> {
            match v.to_lowercase().as_str() {
                "1" | "yes" | "true" | "on" => Ok(true),
                "0" | "no" | "false" | "off" => Ok(false),
                _ => Err(SettingsError(format!("[{section}] {key}: not a boolean '{v}'"))),
            }
        };
        let n = |v: &str, max: u32| -> Result<u32, SettingsError> {
            match v.trim().parse::<u32>() {
                Ok(x) if (1..=max).contains(&x) => Ok(x),
                _ => Err(SettingsError(format!("[{section}] {key}: not a number from 1 to {max} '{v}'"))),
            }
        };
        let g = &mut self.general;
        match (section, key) {
            ("general", "default_team") => g.default_team = v,
            ("general", "join_diff") => g.join_diff = v,
            ("general", "host_diff") => g.host_diff = v,
            ("general", "auto_host") => g.auto_host = b(&v)?,
            ("general", "first_host_of_the_day_diff") => g.first_host_of_the_day_diff = v,
            ("general", "debug_mode") => g.debug_mode = b(&v)?,
            ("general", "document_daily_reward") => g.document_daily_reward = b(&v)?,
            ("general", "refill_lp") => g.refill_lp = b(&v)?,
            ("general", "lp_refills") => g.lp_refills = n(&v, LP_REFILLS_A_DAY)?,
            ("general", "exe_name") => g.exe_name = v,
            ("general", "join_friends") => g.join_friends = b(&v)?,
            ("general", "ignore_hates") => g.ignore_hates = b(&v)?,
            ("general", "join_community") => g.join_community = b(&v)?,
            ("general", "only_join_friends_and_community") => g.only_join_friends_and_community = b(&v)?,
            ("general", "join_friends_and_community_max_difficulty") => g.join_friends_and_community_max_difficulty = v,
            ("general", "automatically_turn_on_auto") => g.automatically_turn_on_auto = b(&v)?,
            ("general", "boss") => g.boss = v,
            ("general", "use_online_boss") => g.use_online_boss = b(&v)?,
            ("general", "sleep_multiplier") => {
                g.sleep_multiplier = v.parse().map_err(|_| SettingsError(format!("sleep_multiplier: '{v}'")))?
            }
            ("general", "continue_past_new_day") => g.continue_past_new_day = b(&v)?,
            ("team_overrides", k) => {
                if !v.is_empty() {
                    self.team_overrides.insert(k.to_string(), v);
                }
            }
            ("crystalis", "swap_to_crys_farm_after_link_raid") => self.crystalis.swap_to_crys_farm_after_link_raid = b(&v)?,
            ("crystalis", "swap_to_link_raid_after_crys_farm") => self.crystalis.swap_to_link_raid_after_crys_farm = b(&v)?,
            ("crystalis", "document_crys_when_out_of_qp") => self.crystalis.document_crys_when_out_of_qp = b(&v)?,
            ("crystalis", "crys_reader_exe_name") => self.crystalis.crys_reader_exe_name = v,
            ("crystalis", "document_ex_drops") => self.crystalis.document_ex_drops = b(&v)?,
            ("crystalis", "document_gold_drops") => self.crystalis.document_gold_drops = b(&v)?,
            ("crystalis", "team") => self.crystalis.team = v,
            ("crystalis", "element") => {
                self.crystalis.element = Element::parse(&v)
                    .ok_or_else(|| SettingsError(format!("element must be one of flame, aqua, forest, light, dark, void (got '{v}')")))?
            }
            ("crystalis", "refill_qp") => self.crystalis.refill_qp = b(&v)?,
            ("crystalis", "qp_refills") => self.crystalis.qp_refills = n(&v, QP_REFILLS_A_DAY)?,
            ("chores", "daily_chores") => self.chores.daily_chores = b(&v)?,
            ("chores", "kioku_exp_qp") => self.chores.kioku_exp_qp = b(&v)?,
            ("chores", "qp_cubes") => self.chores.qp_cubes = b(&v)?,
            ("chores", "after_chores") => self.chores.after_chores = v,
            ("chores", "pvp") => self.chores.pvp = b(&v)?,
            ("chores", "pvp_target") => self.chores.pvp_target = v,
            ("chores", "pvp_lower") => self.chores.pvp_lower = b(&v)?,
            ("chores", "pvp_avoid_losses") => self.chores.pvp_avoid_losses = b(&v)?,
            ("chores", "pvp_fight_unreadable") => self.chores.pvp_fight_unreadable = b(&v)?,
            ("chores", "events") => self.chores.events = b(&v)?,
            ("chores", "event_team") => self.chores.event_team = v,
            _ => {} // [crisis] (removed from the game), [tff]/[test] dev flags and unknown keys
        }
        Ok(())
    }

    /// Validate and compute the derived values (v1 module globals, same rules).
    pub fn resolve(&self) -> Result<Resolved, SettingsError> {
        let g = &self.general;
        let levels_to_find = parse_diff_list(&g.join_diff)?;
        let join_max_difficulty =
            parse_diff(&g.join_friends_and_community_max_difficulty).unwrap_or(*levels_to_find.last().unwrap());
        let host_diff = parse_diff(&g.host_diff)
            .ok_or_else(|| SettingsError("host_diff must be a number between 1 and 20, or 'ex'".into()))?;
        let first_host_diff = parse_diff(&g.first_host_of_the_day_diff).unwrap_or(host_diff);

        let default_team = team_key(&g.default_team);
        let mut teams: BTreeMap<u8, String> = (1..=EX_DIFF).map(|d| (d, default_team.clone())).collect();
        for (k, v) in &self.team_overrides {
            if v.trim().is_empty() {
                continue;
            }
            let d = parse_diff(k).ok_or_else(|| SettingsError(format!("team_overrides: bad key '{k}'")))?;
            teams.insert(d, team_key(v));
        }
        // v1: highest difficulty whose team differs from the default.
        let other_team = (1..=EX_DIFF).rev().map(|d| &teams[&d]).find(|t| **t != default_team).cloned().unwrap_or(default_team.clone());
        let kill_team = if default_team == teams[&4] { other_team.clone() } else { default_team.clone() };

        Ok(Resolved {
            levels_to_find,
            join_max_difficulty,
            host_diff,
            first_host_diff,
            teams,
            other_team,
            kill_team,
            default_team,
            crys_team: team_key(&self.crystalis.team),
        })
    }
}

/// v1 writes `link-raid-automation-settings.ini` back on every start with every missing key
/// filled in from the defaults (configparser: sections general, team_overrides, crystalis
/// first, then any others; keys lowercased; `key = value`). Same here: existing values,
/// extra keys and extra sections ([tff] ...) are kept as they are.
pub fn complete_legacy_ini(src: &str) -> String {
    let d = Settings::default();
    let b = |v: bool| if v { "true" } else { "false" }.to_string();
    let g = &d.general;
    let defaults: Vec<(&str, Vec<(String, String)>)> = vec![
        (
            "general",
            vec![
                ("default_team", g.default_team.clone()),
                ("join_diff", g.join_diff.clone()),
                ("host_diff", g.host_diff.clone()),
                ("auto_host", b(g.auto_host)),
                ("first_host_of_the_day_diff", g.first_host_of_the_day_diff.clone()),
                ("debug_mode", b(g.debug_mode)),
                ("document_daily_reward", b(g.document_daily_reward)),
                ("refill_lp", b(g.refill_lp)),
                ("lp_refills", g.lp_refills.to_string()),
                ("exe_name", g.exe_name.clone()),
                ("join_friends", b(g.join_friends)),
                ("ignore_hates", b(g.ignore_hates)),
                ("join_community", b(g.join_community)),
                ("only_join_friends_and_community", b(g.only_join_friends_and_community)),
                ("join_friends_and_community_max_difficulty", g.join_friends_and_community_max_difficulty.clone()),
                ("automatically_turn_on_auto", b(g.automatically_turn_on_auto)),
                ("boss", g.boss.clone()),
                ("use_online_boss", b(g.use_online_boss)),
                ("sleep_multiplier", "1".into()),
                ("continue_past_new_day", b(g.continue_past_new_day)),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        ),
        (
            "team_overrides",
            (1..=20).map(|i| i.to_string()).chain(["ex".to_string()]).map(|k| (k, String::new())).collect(),
        ),
        (
            "crystalis",
            vec![
                ("swap_to_crys_farm_after_link_raid", b(d.crystalis.swap_to_crys_farm_after_link_raid)),
                ("swap_to_link_raid_after_crys_farm", b(d.crystalis.swap_to_link_raid_after_crys_farm)),
                ("document_crys_when_out_of_qp", b(d.crystalis.document_crys_when_out_of_qp)),
                ("crys_reader_exe_name", d.crystalis.crys_reader_exe_name.clone()),
                ("document_ex_drops", b(d.crystalis.document_ex_drops)),
                ("document_gold_drops", b(d.crystalis.document_gold_drops)),
                ("team", d.crystalis.team.clone()),
                ("element", "aqua".into()),
                ("refill_qp", b(d.crystalis.refill_qp)),
                ("qp_refills", d.crystalis.qp_refills.to_string()),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        ),
        (
            "chores",
            vec![
                ("daily_chores", b(d.chores.daily_chores)),
                ("kioku_exp_qp", b(d.chores.kioku_exp_qp)),
                ("qp_cubes", b(d.chores.qp_cubes)),
                ("after_chores", d.chores.after_chores.clone()),
                ("pvp", b(d.chores.pvp)),
                ("pvp_target", d.chores.pvp_target.clone()),
                ("pvp_lower", b(d.chores.pvp_lower)),
                ("pvp_avoid_losses", b(d.chores.pvp_avoid_losses)),
                ("pvp_fight_unreadable", b(d.chores.pvp_fight_unreadable)),
                ("events", b(d.chores.events)),
                ("event_team", d.chores.event_team.clone()),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        ),
    ];
    // the file as it is: sections in order, keys in order
    let mut have: Vec<(String, Vec<(String, String)>)> = vec![];
    for raw in src.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let name = line[1..line.len() - 1].trim().to_string();
            if !have.iter().any(|(n, _)| *n == name) {
                have.push((name, vec![]));
            }
            continue;
        }
        let Some((k, v)) = line.split_once('=').or_else(|| line.split_once(':')) else { continue };
        if have.is_empty() {
            continue; // configparser rejects keys before a section; v1 would not start
        }
        let (k, v) = (k.trim().to_lowercase(), v.trim().to_string());
        let sec = &mut have.last_mut().unwrap().1;
        match sec.iter_mut().find(|(kk, _)| *kk == k) {
            Some(e) => e.1 = v,
            None => sec.push((k, v)),
        }
    }
    let mut out = String::new();
    let mut write = |name: &str, keys: &[(String, String)]| {
        out += &format!("[{name}]\n");
        for (k, v) in keys {
            if v.is_empty() {
                out += &format!("{k} = \n");
            } else {
                out += &format!("{k} = {v}\n");
            }
        }
        out += "\n";
    };
    for (name, defs) in &defaults {
        // v1: {**defaults, **existing}: default keys first in default order, then extra keys
        let existing = have.iter().find(|(n, _)| n == name).map(|(_, k)| k.clone()).unwrap_or_default();
        let mut keys: Vec<(String, String)> = defs
            .iter()
            .map(|(k, v)| (k.clone(), existing.iter().find(|(kk, _)| kk == k).map(|e| e.1.clone()).unwrap_or(v.clone())))
            .collect();
        keys.extend(existing.into_iter().filter(|(k, _)| !defs.iter().any(|(dk, _)| dk == k)));
        write(name, &keys);
    }
    for (name, keys) in &have {
        // crisis was removed from the game, so its section goes too
        if !defaults.iter().any(|(n, _)| n == name) && !name.eq_ignore_ascii_case("crisis") {
            write(name, keys);
        }
    }
    out
}

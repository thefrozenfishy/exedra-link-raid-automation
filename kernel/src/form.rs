//! The settings screen, described once for both apps (Windows and, later, Android): pages, and
//! for each setting its ini key, label, help text and what kind of input it takes. Help texts
//! are the README's.
//!
//! The settings stay in v1's `link-raid-automation-settings.ini` (the Python version and the new
//! apps share it). [`ini_get`] / [`ini_set`] read and change one value; every write goes through
//! [`complete_legacy_ini`], so the file keeps v1's layout, extra keys and sections.

use crate::settings::{complete_legacy_ini, parse_diff, parse_diff_list, Element};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bool,
    /// Free text (team names, exe name).
    Text,
    /// Free text that may be left empty (team overrides).
    OptText,
    /// 1..20 or "ex".
    Diff,
    /// Like [`Kind::Diff`], may be empty.
    OptDiff,
    /// "4,8-12,ex".
    DiffList,
    /// One of a fixed list (shown as buttons / a dropdown).
    Choice(&'static [&'static str]),
    /// sleep_multiplier: a number >= 0.5.
    Speed,
}

#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub page: Page,
    pub section: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: Kind,
    /// Only shown when this bool setting (same section) is on.
    pub needs: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    LinkRaid,
    Joining,
    Teams,
    Crys,
    Chores,
    Other,
}

impl Page {
    pub const ALL: [Page; 6] = [Page::LinkRaid, Page::Joining, Page::Teams, Page::Crys, Page::Chores, Page::Other];

    pub fn title(self) -> &'static str {
        match self {
            Page::LinkRaid => "Link raid",
            Page::Joining => "Who to join",
            Page::Teams => "Teams per level",
            Page::Crys => "Crys farming",
            Page::Chores => "Daily chores",
            Page::Other => "Other",
        }
    }

    pub fn intro(self) -> &'static str {
        match self {
            Page::LinkRaid => "Hosts whenever it can, otherwise joins the first battle in your range. Also plays the next Tower floor and retries Score Attack.",
            Page::Joining => "Friends (friends.txt and your union) and community members are joined up to the max difficulty below, even outside your range.",
            Page::Teams => "Use another team than the default for some levels. Leave empty to use the default team.",
            Page::Crys => "Swaps between crys farming and link raid when QP or LP runs out, so both are farmed to the end.",
            Page::Chores => "On the home screen it does what has a red dot: the Magia Box, PvP, missions and gift box. Once a game day (after the reset, or when Bulk Skip has its red dot) also the bulk skip, the QP chores and the event quests. Then it goes back to farming.",
            Page::Other => "",
        }
    }
}

pub const BOSSES: &[&str] = &["Sandbox", "Wheel", "Spindle", "Horse", "AI", "Kumo", "Walpy", "Yagi", "Birdcage", "Darkness", "Dessert", "Chairperson"];
pub const AFTER_CHORES: &[&str] = &["Link raid", "Crys farming"];
pub const PVP_TARGETS: &[&str] = &["135", "90", "45"];
pub const LP_REFILLS: &[&str] = &["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"];
pub const QP_REFILLS: &[&str] = &["1", "2", "3", "4", "5", "6", "7", "8"];
/// The PvP no-fight list, a text file like friends.txt (shown on the Daily chores page).
pub const PVP_NO_FIGHT_FILE: &str = "pvp_no_fight.txt";
/// One line per PvP match: time, opponent, points tag, won / lost.
pub const PVP_LOG_FILE: &str = "pvp_log.txt";
pub const ELEMENTS: &[&str] = &["flame", "aqua", "forest", "light", "dark", "void"];

const TEAM_NOTE: &str = "Must match a team name you have. Capitalised words without numbers read best.";

const fn f(page: Page, section: &'static str, key: &'static str, label: &'static str, help: &'static str, kind: Kind) -> Field {
    Field { page, section, key, label, help, kind, needs: None }
}

const fn fn_(page: Page, section: &'static str, key: &'static str, label: &'static str, help: &'static str, kind: Kind, needs: &'static str) -> Field {
    Field { page, section, key, label, help, kind, needs: Some(needs) }
}

/// Every setting except the per-level teams (see [`team_fields`]), in screen order.
pub const FIELDS: &[Field] = &[
    // Link raid
    f(Page::LinkRaid, "general", "default_team", "Team", TEAM_NOTE, Kind::Text),
    f(Page::LinkRaid, "general", "join_diff", "Levels to join", "e.g. \"4,8-12\" = 4 and 8 to 12. Use ex for the EX level: \"4,ex\" or \"18-ex\".", Kind::DiffList),
    f(Page::LinkRaid, "general", "auto_host", "Host battles", "Host whenever possible. Off = only join.", Kind::Bool),
    fn_(Page::LinkRaid, "general", "host_diff", "Host level", "1-20, or ex for the EX level.", Kind::Diff, "auto_host"),
    fn_(Page::LinkRaid, "general", "first_host_of_the_day_diff", "First host of the day", "The first hosted battle of the day uses this level instead.", Kind::Diff, "auto_host"),
    f(Page::LinkRaid, "general", "refill_lp", "Refill LP", "Refill LP with rings when it runs out.", Kind::Bool),
    fn_(Page::LinkRaid, "general", "lp_refills", "Rings a day", "The game allows 10 a day and its refill window shows how many are left; the tool stops refilling once it has used this many today.", Kind::Choice(LP_REFILLS), "refill_lp"),
    f(Page::LinkRaid, "general", "automatically_turn_on_auto", "Turn on full auto", "Switches a battle to full auto when it is on manual or semi-auto.", Kind::Bool),
    f(Page::LinkRaid, "general", "use_online_boss", "Get the boss from the schedule", "Looks up the current link raid boss online. When the boss changes, the bot stops at the next Link Raid screen so you can redo your teams; crystalis farming keeps going until then.", Kind::Bool),
    f(Page::LinkRaid, "general", "boss", "Boss", "Used when the schedule is off or can't be fetched; tells the tool where the level is shown.", Kind::Choice(BOSSES)),
    // Who to join
    f(Page::Joining, "general", "join_friends", "Join friends", "Always join when one of the top 3 players is in friends.txt or your union.", Kind::Bool),
    f(Page::Joining, "general", "join_community", "Join the community", "Always join when one of the top 3 players is on the community list.", Kind::Bool),
    f(Page::Joining, "general", "join_friends_and_community_max_difficulty", "Max level for friends and community", "Empty = the highest level in \"Levels to join\".", Kind::OptDiff),
    f(Page::Joining, "general", "only_join_friends_and_community", "Only join friends and community", "Skip every other battle.", Kind::Bool),
    f(Page::Joining, "general", "ignore_hates", "Skip players in hates.txt", "Unless a friend or community member is in the same battle.", Kind::Bool),
    // Crys farming
    f(Page::Crys, "crystalis", "swap_to_crys_farm_after_link_raid", "Crys farm when out of LP", "", Kind::Bool),
    f(Page::Crys, "crystalis", "swap_to_link_raid_after_crys_farm", "Link raid when out of QP", "", Kind::Bool),
    f(Page::Crys, "crystalis", "team", "Team", TEAM_NOTE, Kind::Text),
    f(Page::Crys, "crystalis", "element", "Element", "Which element stage to farm.", Kind::Choice(ELEMENTS)),
    f(Page::Crys, "crystalis", "refill_qp", "Refill QP", "Refill QP with Magical Cubes when it runs out.", Kind::Bool),
    fn_(Page::Crys, "crystalis", "qp_refills", "Cubes a day", "The game allows 8 a day and its refill window shows how many are left; the tool stops refilling once it has used this many today.", Kind::Choice(QP_REFILLS), "refill_qp"),
    f(Page::Crys, "crystalis", "document_ex_drops", "Screenshot EX drops", "", Kind::Bool),
    f(Page::Crys, "crystalis", "document_gold_drops", "Screenshot gold drops", "", Kind::Bool),
    f(Page::Crys, "crystalis", "document_crys_when_out_of_qp", "Read all crys when out of QP", "Runs the crys reader (built into this app) before swapping. Send the result to the Toolbox from the crys reader.", Kind::Bool),
    // Daily chores
    f(Page::Chores, "chores", "daily_chores", "Do the daily chores", "At the daily reset: Magia Box, bulk skip, missions and gift box.", Kind::Bool),
    fn_(Page::Chores, "chores", "kioku_exp_qp", "Spend 50 QP on kioku EXP", "5 skips of the Kioku upgrade quest.", Kind::Bool, "daily_chores"),
    fn_(Page::Chores, "chores", "qp_cubes", "Max out QP with cubes", "Adds today's QP with Magical Cubes, only as many as you have: never with Magica Stones.", Kind::Bool, "daily_chores"),
    fn_(Page::Chores, "chores", "events", "Play the event quests", "Once a day after the other chores, or right away when the tool starts on the event quests: each event with free plays left (the number top right) plays its next battle until they're used up. Events with all 15 battles cleared are skipped (the bulk skip does those).", Kind::Bool, "daily_chores"),
    fn_(Page::Chores, "chores", "event_team", "Team for the event quests", "Empty: your strongest link raid team.", Kind::OptText, "events"),
    fn_(Page::Chores, "chores", "after_chores", "Then go to", "What to farm after the chores.", Kind::Choice(AFTER_CHORES), "daily_chores"),
    fn_(Page::Chores, "chores", "pvp", "Play the 5 free PvP matches", "Player Match, before the missions are claimed. Off: play them yourself.", Kind::Bool, "daily_chores"),
    fn_(Page::Chores, "chores", "pvp_target", "PvP opponents worth", "Picks an opponent with this \"+N points upon win\" tag.", Kind::Choice(PVP_TARGETS), "pvp"),
    fn_(Page::Chores, "chores", "pvp_lower", "Go lower when stuck", "No allowed opponent at that tag after 5 refreshes: try the next lower one. Off: stop, and play the rest yourself.", Kind::Bool, "pvp"),
    fn_(Page::Chores, "chores", "pvp_fight_unreadable", "Fight players it can't read", "When an opponent's name doesn't read it can't be checked against the no-fight list. On: fight them anyway. Off: treat them as no-fight.", Kind::Bool, "pvp"),
    fn_(Page::Chores, "chores", "pvp_avoid_losses", "Avoid players it lost to", "Logs every match in pvp_log.txt and adds players it lost to to the no-fight list.", Kind::Bool, "pvp"),
    // Other
    f(Page::Other, "general", "sleep_multiplier", "Speed", "Raise it if your PC or phone is slow and loading screens take longer than the tool waits.", Kind::Speed),
    f(Page::Other, "general", "continue_past_new_day", "Continue past the daily reset", "Clicks through the reset and login rewards and goes back to farming.", Kind::Bool),
    f(Page::Other, "general", "document_daily_reward", "Screenshot the daily reward", "", Kind::Bool),
    f(Page::Other, "general", "debug_mode", "Debug mode", "A detailed log, and one screenshot of each screen it recognises: debug/steps/<resolution>/<screen>.png (on a phone: Pictures/LinkRaid/debug/steps), replaced every run. Compare a PC run with a phone run there.", Kind::Bool),
    f(Page::Other, "general", "exe_name", "Game window name (PC)", "Change if you renamed the game or use an emulator.", Kind::Text),
];

/// The "Teams per level" page: [team_overrides] 1..20 and ex.
pub fn team_fields() -> Vec<(&'static str, String)> {
    const KEYS: [&str; 21] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17", "18", "19", "20", "ex"];
    KEYS.iter().map(|k| (*k, if *k == "ex" { "EX".to_string() } else { format!("Lvl. {k}") })).collect()
}

/// A value the ini can't hold or v1 would reject, in words for the screen.
pub fn check(kind: Kind, v: &str) -> Result<(), String> {
    let v = v.trim();
    match kind {
        Kind::Bool => match v.to_lowercase().as_str() {
            "1" | "yes" | "true" | "on" | "0" | "no" | "false" | "off" => Ok(()),
            _ => Err("on or off".into()),
        },
        Kind::Text => if v.is_empty() { Err("can't be empty".into()) } else { Ok(()) },
        Kind::OptText => Ok(()),
        Kind::Diff => parse_diff(v).map(|_| ()).ok_or_else(|| "a level 1-20 or ex".into()),
        Kind::OptDiff => if v.is_empty() { Ok(()) } else { check(Kind::Diff, v) },
        Kind::DiffList => match parse_diff_list(v) {
            Ok(l) if !l.is_empty() => Ok(()),
            Ok(_) => Err("at least one level".into()),
            Err(e) => Err(e.0),
        },
        Kind::Choice(opts) => {
            let k = v.replace(' ', "").to_lowercase();
            if opts.iter().any(|o| o.replace(' ', "").to_lowercase() == k)
                || (opts == ELEMENTS && Element::parse(v).is_some())
            {
                Ok(())
            } else {
                Err(format!("one of {}", opts.join(", ")))
            }
        }
        Kind::Speed => match v.parse::<f32>() {
            Ok(x) if x >= 0.5 && x <= 10.0 => Ok(()),
            _ => Err("a number from 0.5 to 10".into()),
        },
    }
}

/// The value of `[section] key` in an ini (after filling in defaults, so every known key exists).
pub fn ini_get(src: &str, section: &str, key: &str) -> String {
    let full = complete_legacy_ini(src);
    let mut cur = "";
    for line in full.lines() {
        let l = line.trim();
        if l.starts_with('[') && l.ends_with(']') {
            cur = &l[1..l.len() - 1];
            continue;
        }
        if cur.eq_ignore_ascii_case(section) {
            if let Some((k, v)) = l.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    return v.trim().to_string();
                }
            }
        }
    }
    String::new()
}

/// The ini with `[section] key` set to `value` (added if missing), completed like v1 writes it.
pub fn ini_set(src: &str, section: &str, key: &str, value: &str) -> String {
    let full = complete_legacy_ini(src);
    let mut out = Vec::new();
    let (mut cur, mut done) = (String::new(), false);
    let lines: Vec<&str> = full.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let l = line.trim();
        if l.starts_with('[') && l.ends_with(']') {
            cur = l[1..l.len() - 1].to_string();
        } else if !done && cur.eq_ignore_ascii_case(section) {
            if let Some((k, _)) = l.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    out.push(format!("{key} = {}", value.trim()));
                    done = true;
                    continue;
                }
            }
        }
        out.push(line.to_string());
        // end of the wanted section without the key: add it there
        let next_is_section = lines.get(i + 1).is_none_or(|n| n.trim().starts_with('['));
        if !done && cur.eq_ignore_ascii_case(section) && next_is_section {
            let at = if l.is_empty() { out.len() - 1 } else { out.len() };
            out.insert(at, format!("{key} = {}", value.trim()));
            done = true;
        }
    }
    let mut text = out.join("\n") + "\n";
    if !done {
        text += &format!("[{section}]\n{key} = {}\n", value.trim());
    }
    complete_legacy_ini(&text)
}

/// Settings that only mean something on PC (the game window, the crys reader exe); the Android
/// app hides them. On a phone, read crys with the crys reader app instead.
pub fn pc_only(f: &Field) -> bool {
    matches!(f.key, "exe_name" | "document_crys_when_out_of_qp")
}

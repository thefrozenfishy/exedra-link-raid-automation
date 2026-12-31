//! The daily chores ([chores] in the settings, the "Daily chores" page): once a day, right after
//! the daily reset, from the hub. New in the Rust port (2026-12-20, from a PC 1024x576 recording
//! of doing them by hand; the regions are in regions.toml under "daily chores").
//!
//! 1. the hub's Magia Box "Claim"
//! 2. Bulk Skip (the hub's skip icon): every event quest with skips left, then its results
//! 3. Upgrade Quests (optional): QP from Magical Cubes, never more than the cubes you have, so no
//!    Magica Stones are spent; then 5 skips of the Kioku quest at its current (top) rank (50 QP)
//! 4. PvP (optional): the free Player Match plays, against opponents with the chosen points tag
//!    and not on the no-fight list (pvp.rs below)
//! 5. Missions: Claim All on every tab, Daily again last ("clear all daily missions"), Monthly
//! 6. Gift Box: Claim All
//! 7. back to the hub, then link raid (the normal hub step) or crys farming
//!
//! It only starts when the bot saw the login rewards (they only come at a reset), and at most once
//! per game day, so the kioku EXP isn't bought again on a restart or a "return to title".
//!
//! Every step checks the screen it expects by its title before tapping on it, and skips the step
//! (with a log line) when that screen doesn't show: a missed tap then costs a step, not a misclick.

use super::*;
use crate::form::{PVP_LOG_FILE, PVP_NO_FIGHT_FILE};
use crate::names::{normalize_list_name, parse_name_list};

/// The game day turns at 20:00 UTC (the missions say "Updates daily at 21:00" in CET).
const RESET_UTC_HOUR: i64 = 20;
/// How long "tap to continue" goes on before giving up on a screen.
const CONTINUE_TAPS: u32 = 40;
/// Skips of the Kioku quest: 10 QP each.
const KIOKU_SKIPS: u32 = 5;

/// Game day number for a unix time in ms.
pub fn game_day(now_ms: i64) -> i64 {
    (now_ms / 1000 - RESET_UTC_HOUR * 3600).div_euclid(86_400)
}

/// "add8/8" -> (8, 8): the Add QP dialog's count.
pub fn parse_fraction(t: &str) -> Option<(u32, u32)> {
    let t = normalize_1_and_0(t);
    let (a, b) = t.split_once('/')?;
    let a: String = a.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
    let b: String = b.chars().take_while(|c| c.is_ascii_digit()).collect();
    Some((a.parse().ok()?, b.parse().ok()?))
}

/// The first number in a read of a number alone ("296"; l/i/o count as 1 and 0).
pub fn first_number(t: &str) -> Option<u32> {
    let t = normalize_1_and_0(t);
    let d: String = t.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == ',').filter(|c| *c != ',').collect();
    d.parse().ok()
}

impl<'a, P: Platform> RaidBot<'a, P> {
    /// The login rewards showed: the chores are due at the next hub, unless done this game day.
    pub(super) fn note_reset(&mut self) {
        if !self.s.chores.daily_chores {
            return;
        }
        let day = game_day(self.p.now_ms());
        if self.chores_done_day != Some(day) && !self.chores_due {
            self.info("Daily reset: doing the daily chores at the hub");
            self.chores_due = true;
        }
    }

    /// On the hub: the red dot on the Bulk Skip (daily multiplay) icon means today's skips are
    /// unused, so the chores are due even when the bot never saw the login rewards (started after
    /// the reset, or a reset while the game was closed). Once per game day: if a chore failed and
    /// the dot stays, the bot doesn't loop.
    pub(super) fn chores_dot(&mut self) -> PResult<bool> {
        if !self.s.chores.daily_chores {
            return Ok(false);
        }
        let now = self.p.now_ms();
        // the QP chores (bulk skip, QP from cubes, kioku EXP) once a game day: by the reset, or
        // the red dot on Bulk Skip (today's skips unused)
        let qp = self.chores_due
            || (self.chores_done_day != Some(game_day(now)) && self.red_dot("hub_bulk_skip_dot")?);
        // the rest whenever its own red dot is lit (2026-12-30: "if I open any pvp screen and
        // start I want it to actually play the pvp"), at most every half hour each, so a dot that
        // stays (all opponents on the no-fight list) doesn't loop
        let dot = |bot: &mut Self, i: usize, region: &str, on: bool| -> PResult<bool> {
            if !on || bot.chores_tried[i].is_some_and(|t| now.saturating_sub(t) < 30 * 60 * 1000) {
                return Ok(false);
            }
            bot.red_dot(region)
        };
        let pvp_on = self.s.chores.pvp;
        let w = Want {
            qp,
            magia: dot(self, 0, "hub_magia_dot", true)?,
            pvp: dot(self, 1, "hub_pvp_dot", pvp_on)?,
            missions: dot(self, 2, "hub_missions_dot", true)?,
            gift: dot(self, 3, "hub_gift_dot", true)?,
            // from the hub only with the day's QP chores (below); on their own screen any time
            events: false,
        };
        if !(w.qp || w.magia || w.pvp || w.missions || w.gift || w.events) {
            return Ok(false);
        }
        self.info(format!("Daily chores due: {}", w.names()));
        self.chores_want = Some(w);
        Ok(true)
    }

    /// The bot found a screen it has no state for: if it's a chore's (opened by the player before
    /// starting), do that chore there and go home. Ok(true) when it did.
    pub(super) fn chore_screen(&mut self) -> PResult<bool> {
        if !self.s.chores.daily_chores {
            return Ok(false);
        }
        let t = self.text("chores_screen_title")?;
        if (t.contains("eventquests") || t.contains("storyevent")) && self.s.chores.events {
            self.info("On the event quests: playing their free plays");
            self.chores_tried[4] = Some(self.p.now_ms());
            if t.contains("storyevent") {
                let team = self.event_team();
                self.event_battles(&team)?;
                self.click_name("chores_back_arrow")?;
                self.wait_for_title("eventquests", 10)?;
            }
            self.event_quests_here()?;
        } else if t.contains("playermatch") && self.s.chores.pvp {
            self.info("On Player Match: playing the PvP chore");
            self.chores_tried[1] = Some(self.p.now_ms());
            self.pvp_here()?;
        } else if t.contains("missions") {
            self.info("On Missions: claiming them");
            self.chores_tried[2] = Some(self.p.now_ms());
            self.settle()?;
            self.missions()?;
            self.chores_home()?;
        } else if t.contains("giftbox") || t.contains("gift") {
            self.info("On the Gift Box: claiming it");
            self.chores_tried[3] = Some(self.p.now_ms());
            self.settle()?;
            self.gift_claim()?;
            self.chores_home()?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// Do the chores at the next hub without waiting for a reset (PC `--chores-now`, to test them).
    pub fn chores_now(&mut self) {
        self.info("Doing the daily chores at the next hub (--chores-now)");
        self.chores_due = true;
    }

    /// From the hub: every chore, then on to farming. Errors from the platform (stop, window
    /// gone) end the run as usual; a screen that doesn't show only skips its step.
    pub(super) fn daily_chores(&mut self) -> PResult<()> {
        let w = self.chores_want.take().unwrap_or(Want { qp: true, magia: true, pvp: true, missions: true, gift: true, events: true });
        let now = self.p.now_ms();
        let c = self.s.chores.clone();
        if w.qp {
            self.chores_due = false;
            self.chores_done_day = Some(game_day(now));
        }
        // the hub right after the login popups is still fading in: a tap then is lost, or its
        // reward comes up only in the middle of the bulk skip (2026-12-27)
        self.settle()?;
        self.wait(1.0)?;
        if w.magia || w.qp {
            self.chores_tried[0] = Some(now);
            self.info("Daily chores: Magia Box");
            self.click_name("hub_magia_claim")?;
            // its "Obtained" popup, then back on the hub
            for _ in 0..8 {
                self.wait(0.5)?;
                if !self.at_hub()? {
                    break;
                }
            }
            self.continue_until_hub()?;
            self.settle()?;
        }

        if w.qp {
            self.info("Daily chores: bulk skip");
            self.bulk_skip()?;
            if c.kioku_exp_qp || c.qp_cubes {
                self.click_name("quests_button")?;
                self.wait(1.0)?;
                self.click_name("upgrade_button")?;
                if self.wait_for_title("upgrade", 15)? {
                    if c.qp_cubes {
                        self.info("Daily chores: QP from cubes");
                        self.qp_from_cubes()?;
                    }
                    if c.kioku_exp_qp {
                        self.info("Daily chores: kioku EXP");
                        self.kioku_exp()?;
                    }
                } else {
                    self.info("Daily chores: Upgrade Quests didn't open, skipping QP and kioku EXP");
                }
            }
        }

        if c.pvp && (w.pvp || w.qp) {
            self.chores_tried[1] = Some(now);
            self.info("Daily chores: PvP");
            // from the hub (Upgrade Quests has no Player Match button)
            self.chores_home()?;
            self.pvp()?;
        }

        // after the PvP, before the missions and gift box (the event battles count for missions)
        if c.events && (w.events || w.qp) {
            self.chores_tried[4] = Some(now);
            self.info("Daily chores: event quests");
            self.chores_home()?;
            self.event_quests()?;
        }

        if w.missions || w.qp {
            self.chores_tried[2] = Some(now);
            self.info("Daily chores: missions");
            if self.open_from_hub("missions_icon", "missions")? {
                self.missions()?;
            }
        }

        if w.gift || w.qp {
            self.chores_tried[3] = Some(now);
            self.info("Daily chores: gift box");
            if self.open_from_hub("gift_icon", "gift")? {
                self.gift_claim()?;
            }
        }

        self.chores_home()?;
        if c.then_crys_farming() {
            self.info("Daily chores done, going to crys farming");
            self.click_name("quests_button")?;
            self.wait(0.5)?;
            self.click_name("upgrade_button")?;
            self.wait(10.0)?;
            self.click_name("crys_button")?;
        } else {
            self.info("Daily chores done, going to link raid");
        }
        Ok(())
    }

    /// Event quests (2026-12-31): every event tab with free plays left ("5/5" top right) plays
    /// its next uncleared battle until they're used up. A cleared event (all 15 battles, "CLEAR"
    /// on its Story Event button) is left to the bulk skip.
    fn event_quests(&mut self) -> PResult<()> {
        self.click_name("quests_button")?;
        self.wait(1.0)?;
        self.click_name("quests_event")?;
        if !self.wait_for_title("event", 15)? {
            self.info("Event quests: didn't open, skipping them");
            return self.chores_home();
        }
        self.event_quests_here()
    }

    fn event_team(&self) -> String {
        if self.s.chores.event_team.trim().is_empty() { self.r.kill_team.clone() } else { self.s.chores.event_team.trim().to_string() }
    }

    /// From the Event Quests screen: every tab, then home.
    fn event_quests_here(&mut self) -> PResult<()> {
        let team = self.event_team();
        // tabs 1-3 where the bar starts, then the slot right of them over and over: tapping it
        // scrolls the bar one event on, so the next event is there again. Stop at two events in a
        // row without free plays (one with none can sit between two with some, 2026-12-31), at
        // the permanent event ("Available permanently"), or when the event doesn't change (the
        // end of the bar).
        let mut zeros = 0;
        let mut last = String::new();
        for i in 0..20 {
            let tab = match i {
                0 => "event_tab_1",
                1 => "event_tab_2",
                2 => "event_tab_3",
                _ => "event_tab_4",
            };
            self.click_name(tab)?;
            self.wait(1.5)?;
            self.settle()?;
            let name = self.text("event_name")?;
            if name.contains("permanent") {
                self.info("Event quests: reached the permanent event, done");
                break;
            }
            if i > 0 && name == last {
                self.info("Event quests: the end of the event list");
                break;
            }
            last = name;
            let free = self.event_free_plays()?;
            let c = self.text("event_story_clear")?;
            let cleared = c.contains("clea") || c.contains("lear");
            self.info(format!("Event quests: event {}: {} free plays{}", i + 1, free.map_or("?".into(), |f| f.to_string()), if cleared { ", cleared" } else { "" }));
            if free.is_none() && !cleared {
                // unread (or an event without a counter, Score Attack): not a "no plays left", so
                // it doesn't count towards stopping (2026-12-31: two unread reads ended the run)
                continue;
            }
            if cleared || free == Some(0) {
                zeros += 1;
                if zeros >= 2 {
                    self.info("Event quests: two events in a row without free plays, done");
                    break;
                }
                continue;
            }
            zeros = 0;
            self.click_name("event_story_button")?;
            if !self.wait_for_title("storyevent", 10)? {
                self.info("Event quests: the Story Event didn't open");
                continue;
            }
            self.event_battles(&team)?;
            // back to Event Quests ("event" alone is also in "Story Event", which is still up
            // for a moment: the next tab was tapped on the stage list, 2026-12-31)
            self.click_name("chores_back_arrow")?;
            if !self.wait_for_title("eventquests", 10)? {
                break;
            }
        }
        self.chores_home()
    }

    /// On the Story Event list: battles until the free plays are used up.
    fn event_battles(&mut self, team: &str) -> PResult<()> {
        // never gives up while free plays are left: leaving would look like the event was done
        // (2026-12-31). Stop the tool to take over.
        let mut tries = 0u32;
        loop {
            if self.event_free_plays()? == Some(0) {
                return Ok(());
            }
            if self.event_battle(team)? {
                tries = 0;
                continue;
            }
            tries += 1;
            self.info(format!("Event quests: couldn't play this one yet, trying again (try {tries}; stop the tool to take over)"));
            if !self.title_has("storyevent")? {
                // a popup or the battle window left open: back to the stage list
                self.click_name("chores_back_arrow")?;
            }
            self.wait(5.0)?;
        }
    }

    /// The stage list's rows by colour, top to bottom: ('B', top, bottom, x) for a red battle row,
    /// 'S' for a yellow story row (locked rows are dark grey and left out).
    fn event_rows(&mut self) -> PResult<Vec<(char, f32, f32, f32)>> {
        let scan = self.rect("event_row_scan");
        let x_top = (scan.x0 + scan.x1) / 2.0;
        let h = self.layout.height as f32;
        Ok(event_rows_in(self.frame()?, x_top, h))
    }

    /// The free plays left of the event on screen ("4 / 5", top right).
    fn event_free_plays(&mut self) -> PResult<Option<u32>> {
        // read again while the tab is still fading in (2026-12-31: "" right after the tap)
        for i in 0..4 {
            // digit templates first: on a bright event picture Windows OCR reads nothing of the
            // grey "4 / 5" (2026-12-31). The brightest channel, so a blue 5 or a red 0 counts as
            // bright; glyphs are the left number, the slash, the 5.
            let layout = self.layout;
            let r = self.rect("event_free_plays");
            let img = imgops::crop_v1(self.frame()?, &layout, r);
            let g = image::GrayImage::from_fn(img.width(), img.height(), |x, y| {
                let p = img.get_pixel(x, y).0;
                image::Luma([p[0].max(p[1]).max(p[2])])
            });
            let up = imgops::resize_gray(&g, g.width() * 8, g.height() * 8, image::imageops::FilterType::CatmullRom);
            let d = digits::read_digits_bw(&digits::binarize_bright_text(&up));
            self.debug(format!("event_free_plays digits {:?}", d.glyphs));
            if d.glyphs.len() >= 3 {
                if let (Some(n), s) = d.glyphs[0] {
                    if s >= 0.7 && n <= 5 {
                        return Ok(Some(n as u32));
                    }
                }
            }
            let t = self.text_slash("event_free_plays")?;
            if let Some((n, _)) = parse_fraction(&t) {
                return Ok(Some(n));
            }
            if i < 3 {
                self.wait(0.7)?;
            }
        }
        Ok(None)
    }

    /// On the Story Event list: plays the first battle without "CLEAR" over it. Ok(false) when
    /// there's none on screen or it didn't come back to the list.
    fn event_battle(&mut self, team: &str) -> PResult<bool> {
        // the rows slide in, and a just-unlocked one plays its "A new battle is now unlocked"
        // first (2026-12-31: read at once, nothing): look up to 4 times
        let mut next = None;
        for i in 0..4 {
            self.wait(if i == 0 { 2.0 } else { 1.5 })?;
            let rows = self.event_rows()?;
            self.debug(format!("event rows (B battle, S story): {rows:?}"));
            for (kind, top, bot, x) in rows {
                if kind != 'B' {
                    continue; // the yellow story rows are never touched
                }
                // a cleared row ("CLEAR") has its reward gem dimmed with a tick; an open one's
                // gem is bright magenta (CLEAR itself OCRs badly over the picture)
                let h = self.layout.height as f32;
                let w16 = h * 16.0 / 9.0;
                let open = event_row_open(self.frame()?, top, bot, x, h);
                self.debug(format!("event battle row {top:.0}-{bot:.0}: {}", if open { "open" } else { "cleared" }));
                if !open {
                    continue;
                }
                next = Some((x - 0.06 * w16, (top + bot) / 2.0));
                break;
            }
            if next.is_some() {
                break;
            }
        }
        let Some((x, y)) = next else {
            self.info("Event quests: no open battle on screen");
            return Ok(false);
        };
        self.info(format!("Event quests: playing the battle row at y {y:.0}"));
        self.act(Action::Tap { x, y })?;
        self.wait(1.5)?;
        if !self.text("event_dialog")?.contains("sugg") {
            self.info("Event quests: the battle's window didn't open");
            return Ok(false);
        }
        if self.select_team(team, "crys_team_name", "event_next_team").is_err() {
            self.info(format!("Event quests: no team \"{team}\", playing with the one shown"));
        }
        self.click_name("event_play")?;
        self.wait(3.0)?;
        // the battle (on auto, as the game remembers it), then its Result pages until Back
        loop {
            self.wait(2.0)?;
            if self.text("event_result_back")?.contains("back") {
                self.click_name("event_result_back")?;
                return self.wait_for_title("storyevent", 20);
            }
            if self.text("crys_result_box2")?.contains("resu") {
                self.click_name("crys_result_tap")?;
            }
        }
    }

    fn gift_claim(&mut self) -> PResult<()> {
        self.click_name("gift_claim_all")?;
        self.wait(2.0)?;
        self.continue_until_title("gift")?;
        Ok(())
    }

    /// A read that keeps the "/" ("8 / 8" -> "8/8"), which `text` drops.
    fn text_slash(&mut self, name: &str) -> PResult<String> {
        let layout = self.layout;
        let r = self.rect(name);
        let img = imgops::crop_for_ocr(self.frame()?, &layout, r, 2);
        let g = imgops::to_gray(&img);
        let raw = self.p.ocr(&imgops::gray_to_frame(&g), &OcrRequest::block())?;
        let t: String = raw.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '/').collect();
        self.debug(format!("{name} > {raw:?} -> {t:?}"));
        Ok(t)
    }

    /// The top-left screen title ("Missions", "Gift Box", "Upgrade Quests", "Bulk Skip"...).
    fn title_has(&mut self, word: &str) -> PResult<bool> {
        Ok(self.text("chores_screen_title")?.contains(word))
    }

    fn wait_for_title(&mut self, word: &str, secs: u32) -> PResult<bool> {
        for _ in 0..secs {
            if self.title_has(word)? {
                // the title comes before the screen's list (Gift Box, 2026-12-27: Claim All was
                // tapped while it still said "Now Loading" and nothing was claimed)
                self.settle()?;
                return Ok(true);
            }
            self.wait(1.0)?;
        }
        Ok(false)
    }

    /// "Now Loading" in the bottom-right corner: the screen isn't ready for taps yet.
    fn loading(&mut self) -> PResult<bool> {
        let t = self.text("home_quests_box")?;
        Ok(t.contains("nowl") || t.contains("loadi") || t.contains("oading"))
    }

    /// Until "Now Loading" is gone (10 s at most), then a moment for the fade-in.
    fn settle(&mut self) -> PResult<()> {
        for _ in 0..20 {
            if !self.loading()? {
                break;
            }
            self.wait(0.5)?;
        }
        self.wait(0.7)
    }

    /// Taps `button` until `title_region` reads `word`, up to 3 taps 4 s apart: a tap can land
    /// on a toast ("You restored QP x1552", 2026-12-27: the Kioku quest never opened) or on a
    /// screen still fading in.
    fn tap_until(&mut self, button: &str, title_region: &str, word: &str) -> PResult<bool> {
        for _ in 0..3 {
            self.click_name(button)?;
            for _ in 0..8 {
                self.wait(0.5)?;
                if self.text(title_region)?.contains(word) {
                    self.settle()?;
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Tap past result and reward screens ("Tap to continue") until the title shows.
    fn continue_until_title(&mut self, word: &str) -> PResult<bool> {
        self.continue_until_title_at(word, "chores_continue")
    }

    fn continue_until_title_at(&mut self, word: &str, tap: &str) -> PResult<bool> {
        for _ in 0..CONTINUE_TAPS {
            if self.title_has(word)? {
                return Ok(true);
            }
            self.click_name(tap)?;
            self.wait(1.5)?;
        }
        self.info(format!("Daily chores: the \"{word}\" screen didn't come back"));
        Ok(false)
    }

    fn continue_until_hub(&mut self) -> PResult<bool> {
        for _ in 0..CONTINUE_TAPS {
            if self.at_hub()? {
                return Ok(true);
            }
            self.click_name("hub_continue")?;
            self.wait(1.5)?;
        }
        Ok(false)
    }

    /// Back to the hub, then one of its top-bar icons (Missions, Gift Box), which opens a screen
    /// with this title.
    fn open_from_hub(&mut self, icon: &str, title: &str) -> PResult<bool> {
        self.chores_home()?;
        self.click_name(icon)?;
        let ok = self.wait_for_title(title, 15)?;
        if !ok {
            self.info(format!("Daily chores: \"{title}\" didn't open, skipping it"));
        }
        Ok(ok)
    }

    fn bulk_skip(&mut self) -> PResult<()> {
        self.click_name("hub_bulk_skip")?;
        if !self.wait_for_title("bulk", 8)? {
            self.info("Daily chores: Bulk Skip didn't open, skipping it");
            return self.continue_until_hub().map(|_| ());
        }
        self.click_name("bulk_skip_go")?;
        self.wait(4.0)?;
        // the results of every skipped quest, then back on the dialog ("All skips were completed")
        self.continue_until_title("bulk")?;
        self.wait(2.0)?;
        self.click_name("chores_close")?;
        self.wait(2.0)?;
        self.continue_until_hub()?;
        Ok(())
    }

    /// Add QP with Magical Cubes: as many as today allows, but never more than the cubes owned
    /// (past them the game takes 50 Magica Stones each).
    fn qp_from_cubes(&mut self) -> PResult<()> {
        self.click_name("qp_add_upgrade")?;
        self.wait(2.0)?;
        if !self.text("qp_add_title")?.contains("addqp") {
            self.info("Daily chores: the Add QP dialog didn't open");
            return Ok(());
        }
        let count = parse_fraction(&self.text_slash("qp_add_count")?);
        let cubes = first_number(&self.text("qp_cubes_owned")?);
        self.debug(format!("Add QP: count {count:?}, cubes {cubes:?}"));
        let (Some((mut n, max)), Some(cubes)) = (count, cubes) else {
            self.info("Daily chores: couldn't read the cubes or the QP count, not adding QP");
            return self.qp_cancel();
        };
        let target = max.min(cubes);
        if target == 0 || n > target {
            self.info(format!("Daily chores: no QP to add ({cubes} cubes, {max} adds left)"));
            return self.qp_cancel();
        }
        for _ in 0..(target - n) {
            self.click_name("qp_add_plus")?;
            self.wait(0.3)?;
        }
        if let Some((now, _)) = parse_fraction(&self.text_slash("qp_add_count")?) {
            n = now;
        }
        if n != target {
            self.info(format!("Daily chores: Add QP shows {n}, not {target}: cancelled"));
            return self.qp_cancel();
        }
        self.info(format!("Daily chores: adding QP {n} times with cubes"));
        self.click_name("qp_add_ok")?;
        // the "You restored QP" toast covers the quest cards for a few seconds
        self.wait(3.0)?;
        self.settle()?;
        Ok(())
    }

    fn qp_cancel(&mut self) -> PResult<()> {
        self.click_name("qp_add_cancel")?;
        self.wait(1.5)
    }

    /// 5 skips of the Kioku upgrade quest, at the rank it opens on.
    fn kioku_exp(&mut self) -> PResult<()> {
        if !self.tap_until("kioku_card", "kioku_quest_title", "upgrade")? {
            self.info("Daily chores: the Kioku quest didn't open");
            return Ok(());
        }
        // the rank stays where it was left: everyone has it at the top rank
        if !self.tap_until("kioku_skip", "skips_title", "skips")? {
            self.info("Daily chores: the skip count didn't open (no QP?)");
            self.click_name("chores_close")?;
            return self.wait(1.5);
        }
        for _ in 1..KIOKU_SKIPS {
            self.click_name("skips_plus")?;
            self.wait(0.3)?;
        }
        let n = self.lone_number("skips_count")?;
        if n != Some(KIOKU_SKIPS) {
            self.info(format!("Daily chores: skips show {n:?}, not {KIOKU_SKIPS}: cancelled"));
            self.click_name("chores_close")?;
            return self.wait(1.5);
        }
        self.click_name("skips_ok")?;
        self.wait(4.0)?;
        self.continue_until_title("upgrade")?;
        Ok(())
    }

    /// Claim All on every mission tab, Daily again last (its "clear all daily missions" reward
    /// only completes with the others), then the Monthly Missions.
    fn missions(&mut self) -> PResult<()> {
        // claiming one mission can unlock the next reward in the same tab (2026-12-23), so: the
        // first tab with a red dot, top to bottom, Claim All, look again, until no dot is left
        let tabs = ["missions_daily", "missions_weekly", "missions_challenges", "missions_limited", "missions_union", "missions_link_raid"];
        let mut tries = [0u32; 6];
        self.wait(1.0)?;
        for _ in 0..15 {
            let mut next = None;
            for (i, tab) in tabs.iter().enumerate() {
                if tries[i] < 3 && self.red_dot(&format!("{tab}_dot"))? {
                    next = Some(i);
                    break;
                }
            }
            let Some(i) = next else { break };
            tries[i] += 1;
            self.info(format!("Missions: {} has a reward to claim", tabs[i].trim_start_matches("missions_")));
            self.click_name(tabs[i])?;
            self.wait(1.0)?;
            self.settle()?;
            self.click_name("missions_claim_all")?;
            self.wait(2.5)?;
            // the reward popup
            self.click_name("chores_continue")?;
            self.wait(1.0)?;
            self.continue_until_title("missions")?;
        }
        for _ in 0..2 {
            if !self.red_dot("missions_monthly_dot")? {
                break;
            }
            self.info("Missions: the monthly missions have a reward to claim");
            self.click_name("missions_monthly")?;
            if !self.wait_for_title("monthly", 6)? {
                break;
            }
            self.click_name("monthly_claim_all")?;
            self.wait(2.5)?;
            self.click_name("chores_continue")?;
            self.wait(1.0)?;
            self.continue_until_title("monthly")?;
            self.click_name("chores_close")?;
            self.wait(1.5)?;
        }
        Ok(())
    }
}

/// [`RaidBot::event_rows`] on a frame: read down a line through the rows' middles, `x_top` at y
/// 0.2 of the game height `h`, leaning left 0.1 of the width per screen height (PC 2026-12-31:
/// battle rows hue ~3-19, story rows ~28-38, the pink picture between them ~345 with more blue than
/// green, locked rows dark).
pub fn event_rows_in(f: &Frame, x_top: f32, h: f32) -> Vec<(char, f32, f32, f32)> {
    let w16 = h * 16.0 / 9.0;
    let (fw, fh) = (f.width as i32, f.height as i32);
    let px = |x: i32, y: i32| -> [f32; 3] {
        let i = ((y.clamp(0, fh - 1) * fw + x.clamp(0, fw - 1)) * 4) as usize;
        [f.rgba[i] as f32 / 255.0, f.rgba[i + 1] as f32 / 255.0, f.rgba[i + 2] as f32 / 255.0]
    };
    let step = (h / 192.0).max(1.0);
    let mut kinds = vec![];
    let mut y = 0.07 * h;
    while y < 0.995 * h {
        let x = x_top - 0.1 * w16 * (y / h - 0.2);
        let mut sum = [0.0f32; 3];
        let mut n = 0.0;
        for dy in -2..=2 {
            for dx in -3..=3 {
                let p = px(x as i32 + dx, y as i32 + dy);
                for k in 0..3 {
                    sum[k] += p[k];
                }
                n += 1.0;
            }
        }
        let [r, g, b] = [sum[0] / n, sum[1] / n, sum[2] / n];
        let (hue, sat, val) = hsv(r, g, b);
        let k = if val < 0.4 {
            'L'
        } else if (hue >= 345.0 || hue <= 21.0) && sat > 0.2 && val < 0.8 && b <= g + 0.03 {
            // battle rows run from hue ~3 to ~19 depending on the picture behind them (Wishes on
            // the Wind, 2026-12-31: 7-19)
            'B'
        } else if (23.0..=40.0).contains(&hue) && sat > 0.2 && val < 0.8 {
            'S'
        } else {
            '.'
        };
        kinds.push((k, y, x));
        y += step;
    }
    let mut rows = vec![];
    let mut i = 0;
    while i < kinds.len() {
        let mut j = i;
        while j < kinds.len() && kinds[j].0 == kinds[i].0 {
            j += 1;
        }
        // a row is ~0.12 of the height: at least 0.03 of one kind
        if (kinds[i].0 == 'B' || kinds[i].0 == 'S') && kinds[j - 1].1 - kinds[i].1 >= 0.03 * h {
            rows.push((kinds[i].0, kinds[i].1, kinds[j - 1].1, kinds[i].2));
        }
        i = j;
    }
    rows
}

/// Whether a battle row from [`event_rows_in`] is still to play: its reward gem, right of the
/// scan line, is bright magenta (PC 2026-12-31: ~390 such px of ~12000 open, 0 cleared).
pub fn event_row_open(f: &Frame, top: f32, bot: f32, x_top_of_row: f32, h: f32) -> bool {
    let w16 = h * 16.0 / 9.0;
    // the scan line at the row's middle
    let x = x_top_of_row - 0.1 * w16 * ((bot - top) / 2.0 / h);
    let (x0, x1) = ((x + 0.02 * w16) as i32, (x + 0.12 * w16) as i32);
    let (y0, y1) = ((top - 0.02 * h) as i32, (bot + 0.06 * h) as i32);
    let (fw, fh) = (f.width as i32, f.height as i32);
    let (mut mag, mut all) = (0u32, 0u32);
    for y in y0.max(0)..y1.min(fh) {
        for xx in x0.max(0)..x1.min(fw) {
            let i = ((y * fw + xx) * 4) as usize;
            let (hue, sat, val) = hsv(f.rgba[i] as f32 / 255.0, f.rgba[i + 1] as f32 / 255.0, f.rgba[i + 2] as f32 / 255.0);
            all += 1;
            if (280.0..325.0).contains(&hue) && sat > 0.3 && val > 0.75 {
                mag += 1;
            }
        }
    }
    all > 0 && mag as f32 / all as f32 > 0.01
}

/// Hue (degrees), saturation, value of an RGB colour (0..1).
fn hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let d = mx - mn;
    let h = if d == 0.0 {
        0.0
    } else if mx == r {
        60.0 * (((g - b) / d) % 6.0)
    } else if mx == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let h = if h < 0.0 { h + 360.0 } else { h };
    (h, if mx == 0.0 { 0.0 } else { d / mx }, mx)
}

/// Which chores the hub's red dots (or the reset) asked for.
#[derive(Clone, Copy, Debug)]
pub(super) struct Want {
    /// bulk skip, QP from cubes, kioku EXP: once a game day
    pub qp: bool,
    pub magia: bool,
    pub pvp: bool,
    pub missions: bool,
    pub gift: bool,
    pub events: bool,
}

impl Want {
    fn names(&self) -> String {
        let all = [(self.qp, "QP chores"), (self.magia, "Magia Box"), (self.pvp, "PvP"), (self.missions, "missions"), (self.gift, "gift box"), (self.events, "event quests")];
        all.iter().filter(|(on, _)| *on).map(|(_, n)| *n).collect::<Vec<_>>().join(", ")
    }
}

impl<'a, P: Platform> RaidBot<'a, P> {
    /// A red notification dot fills the region.
    fn red_dot(&mut self, name: &str) -> PResult<bool> {
        let r = self.rect(name);
        let c = self.frame()?.mean_rgb(r);
        self.debug(format!("{name} {c:?}"));
        Ok(c.r - c.g > 0.25)
    }
}

/// Refreshes of the opponent list per points tag before trying a lower one (or giving up).
const PVP_REFRESHES: u32 = 5;

/// "+135 points upon win" as read -> 135 (only the three tags there are).
pub fn tag_points(t: &str) -> Option<u32> {
    let head = t.split("point").next().unwrap_or(t);
    let d: String = normalize_1_and_0(head).chars().filter(|c| c.is_ascii_digit()).collect();
    d.parse().ok().filter(|p| [135, 90, 45].contains(p))
}

/// The tag by its colour, when its text doesn't read: red 135, grey 90, teal 45 (PC 2026-12-21:
/// red (0.77, 0.42, 0.45), grey (0.50, 0.48, 0.43), teal (0.31, 0.43, 0.44)).
pub fn tag_points_by_colour(c: Rgb) -> Option<u32> {
    if c.r > c.g + 0.2 && c.r > c.b + 0.2 {
        Some(135)
    } else if c.g > c.r + 0.06 && c.b > c.r + 0.06 {
        Some(45)
    } else if (c.r - c.g).abs() < 0.06 && c.r > 0.35 {
        Some(90)
    } else {
        None
    }
}

impl<'a, P: Platform> RaidBot<'a, P> {
    /// The day's free PvP plays from the hub, then back home. Stops (to finish by hand) when no
    /// free plays are left, or no allowed opponent shows.
    fn pvp(&mut self) -> PResult<()> {
        let c = self.s.chores.clone();
        let tiers = c.pvp_tiers();
        let no_fight = parse_name_list(&self.p.load_text(PVP_NO_FIGHT_FILE).unwrap_or_default());
        self.info(format!("PvP: opponents worth {tiers:?}, {} players on the no-fight list", no_fight.len()));
        self.click_name("hub_player_match")?;
        if !self.wait_for_title("match", 15)? {
            self.info("PvP: Player Match didn't open, skipping it");
            return self.chores_home();
        }
        self.pvp_here()
    }

    /// The PvP chore from the Player Match screen, then back to the hub.
    fn pvp_here(&mut self) -> PResult<()> {
        let c = self.s.chores.clone();
        let tiers = c.pvp_tiers();
        let mut no_fight = parse_name_list(&self.p.load_text(PVP_NO_FIGHT_FILE).unwrap_or_default());
        for _ in 0..5 {
            // the red dot on Play is there while free plays are left (gone at 0). The count itself
            // read badly (a lone teal "1"), and right after the title the screen was still fading
            // in from loading (2026-12-21 runs), so: a moment, then the dot, a few tries.
            self.wait(1.5)?;
            let mut dot = false;
            for _ in 0..3 {
                let r = self.rect("pvp_free_dot");
                let c = self.frame()?.mean_rgb(r);
                self.debug(format!("pvp_free_dot {c:?}"));
                if c.r - c.g > 0.3 {
                    dot = true;
                    break;
                }
                self.wait(1.0)?;
            }
            if !dot {
                self.info("PvP: no free plays left (no red dot on Play)");
                break;
            }
            if let Some(n) = self.free_plays_digit()? {
                self.info(format!("PvP: {n} free plays left"));
            }
            self.click_name("pvp_play")?;
            if !self.wait_for_title("opponent", 15)? {
                self.info("PvP: the opponent list didn't open, stopping");
                break;
            }
            let Some((row, name, points)) = self.pick_opponent(&tiers, &no_fight)? else {
                self.info("PvP: no opponent to fight (no-fight list), leaving the rest to play yourself");
                break;
            };
            self.info(format!("PvP: fighting {name} (+{points})"));
            let (x, y) = self.row("pvp_row_play", row).center();
            self.act(Action::Tap { x, y })?;
            if !self.wait_for_title("prep", 15)? {
                self.info("PvP: Battle Prep didn't open, stopping");
                break;
            }
            self.click_name("pvp_prep_play")?;
            let won = self.pvp_battle()?;
            let verdict = match won {
                Some(true) => "won",
                Some(false) => "lost",
                None => "result not read",
            };
            self.info(format!("PvP: {verdict} against {name}"));
            if c.pvp_avoid_losses {
                let t = stamp(self.p.now_ms());
                let mut log = self.p.load_text(PVP_LOG_FILE).unwrap_or_default();
                log.push_str(&format!("{t}\t{name}\t+{points}\t{verdict}\n"));
                self.p.save_text(PVP_LOG_FILE, &log)?;
                let readable = !name.starts_with("opponent ") && normalize_list_name(&name).chars().count() >= 3;
                if won == Some(false) && readable && !is_close_name(&normalize_list_name(&name), &no_fight) {
                    let mut text = self.p.load_text(PVP_NO_FIGHT_FILE).unwrap_or_default();
                    if !text.is_empty() && !text.ends_with('\n') {
                        text.push('\n');
                    }
                    text.push_str(&name);
                    text.push('\n');
                    self.p.save_text(PVP_NO_FIGHT_FILE, &text)?;
                    no_fight = parse_name_list(&text);
                    self.info(format!("PvP: {name} added to the no-fight list"));
                }
            }
            // the result screen ignored taps under its "Tap to continue" (2026-12-21 run): tap on
            // the character instead
            if !self.continue_until_title_at("match", "pvp_continue")? {
                break;
            }
            self.wait(1.0)?;
        }
        self.chores_home()
    }

    /// Back to the hub: the back arrow at the top left of every screen on the way (Upgrade
    /// Quests, Player Match, Missions, Gift Box; a tap there also closes a popup over them), and
    /// every other try the game's back too (Android back; PC right click), until the hub shows.
    /// The menu's Home icon was not reliable: right after a popup closed the menu tap went to the
    /// popup's X (2026-12-21 run), and a right click alone didn't leave Upgrade Quests on PC.
    fn chores_home(&mut self) -> PResult<()> {
        for i in 0..10 {
            // twice, 2 s apart: back from Upgrade Quests the hub shows for a moment before the
            // Quests menu opens over it again (2026-12-21 run: Player Match then tapped that menu)
            if self.at_hub()? {
                self.wait(2.0)?;
                if self.at_hub()? {
                    return Ok(());
                }
            }
            if i % 2 == 0 {
                self.click_name("chores_back_arrow")?;
            } else {
                let (x, y) = self.region_point("chores_continue");
                self.act(Action::Back { x, y })?;
            }
            self.wait(2.0)?;
        }
        self.info("Daily chores: couldn't get back to the home screen");
        Ok(())
    }

    fn at_hub(&mut self) -> PResult<bool> {
        let hub = self.text("home_quests_box")?;
        Ok(hub.contains("ques") && hub.contains("party"))
    }

    /// The free plays left by the digit templates: the coloured digit right before "/ 5" (teal,
    /// which Windows OCR read as nothing when it was a "1"). The first glyph, if it matched for sure.
    fn free_plays_digit(&mut self) -> PResult<Option<u32>> {
        let r = self.rect("pvp_free_plays_n");
        let layout = self.layout;
        let img = imgops::crop_v1(self.frame()?, &layout, r);
        let d = digits::read_digits(&img);
        self.debug(format!("pvp_free_plays_n digits {:?}", d.glyphs));
        Ok(match d.glyphs.first() {
            Some((Some(g), s)) if *s >= 0.8 => Some(*g as u32),
            _ => None,
        })
    }

    /// A number standing alone in a box ("Skips 5"): Windows OCR tends to read nothing there, so
    /// the digit templates first (sure matches only), then OCR.
    fn lone_number(&mut self, name: &str) -> PResult<Option<u32>> {
        let r = self.rect(name);
        let layout = self.layout;
        let img = imgops::crop_v1(self.frame()?, &layout, r);
        let d = digits::read_digits(&img);
        let sure: String = d.glyphs.iter().filter(|(g, s)| g.is_some() && *s >= 0.8).map(|(g, _)| char::from(b'0' + g.unwrap())).collect();
        self.debug(format!("{name} digits {sure:?} ({:?})", d.glyphs));
        if let Ok(v) = sure.parse() {
            return Ok(Some(v));
        }
        Ok(first_number(&self.text(name)?))
    }

    /// The first opponent with a wanted tag that isn't on the no-fight list: up to 5 refreshes
    /// per tag, best tag first. Returns (row, name as read, points).
    fn pick_opponent(&mut self, tiers: &[u32], no_fight: &[String]) -> PResult<Option<(u32, String, u32)>> {
        for &tier in tiers {
            for refresh in 0..=PVP_REFRESHES {
                // the list opens at its top; make sure after a refresh too
                let (x, y) = self.region_point("pvp_list");
                self.act(Action::Scroll { x, y, notches: -10, to_end: true })?;
                self.wait(1.0)?;
                for i in 0..3 {
                    let r = self.row("pvp_tag", i);
                    let tag = self.text_rect(r, &format!("pvp_tag_{i}"), false, None)?;
                    let colour = self.frame()?.mean_rgb(r);
                    let points = tag_points(&tag).or_else(|| tag_points_by_colour(colour));
                    let name = self.raw_text_rect(self.row("pvp_name", i), &format!("pvp_name_{i}"))?;
                    let key = normalize_list_name(&name);
                    self.debug(format!("PvP opponent {i}: {name:?} +{points:?}"));
                    if points != Some(tier) {
                        continue;
                    }
                    if key.chars().count() < 3 {
                        // a name that doesn't read can't be checked against the list: the
                        // "Fight players it can't read" setting decides
                        if self.s.chores.pvp_fight_unreadable {
                            let shown = if name.is_empty() { format!("opponent {}", i + 1) } else { name };
                            return Ok(Some((i, shown, tier)));
                        }
                        continue;
                    }
                    if is_close_name(&key, no_fight) {
                        self.debug(format!("PvP: {name} is on the no-fight list"));
                        continue;
                    }
                    return Ok(Some((i, name, tier)));
                }
                if refresh < PVP_REFRESHES {
                    self.click_name("pvp_update")?;
                    self.wait(3.0)?;
                }
            }
            self.info(format!("PvP: no allowed +{tier} opponent after {PVP_REFRESHES} refreshes"));
        }
        Ok(None)
    }

    /// From Battle Prep's Play: SKIP once the battle is up (and OK its dialog), then read the
    /// result. None if no WIN / LOSE showed within 90 s.
    fn pvp_battle(&mut self) -> PResult<Option<bool>> {
        let mut skipped = false;
        for i in 0..90 {
            self.wait(1.0)?;
            let r = self.text("pvp_result")?;
            if r.contains("win") {
                return Ok(Some(true));
            }
            if r.contains("lose") || r.contains("lost") || r.contains("defeat") {
                return Ok(Some(false));
            }
            // the loss screen has its "LOSE" in the middle ("BLOSES" by OCR with the stars around)
            let mid = self.text01("pvp_result_mid")?;
            if mid.contains("10se") || mid.contains("10st") {
                return Ok(Some(false));
            }
            if mid.contains("w1n") {
                return Ok(Some(true));
            }
            // a skip pressed too fast can freeze the game (reported 2026-12-23): half a second
            // before each skip tap
            if self.text("pvp_skip_title")?.contains("skip") {
                self.wait(0.5)?;
                self.click_name("pvp_skip_ok")?;
                skipped = true;
                continue;
            }
            // no tapping once skipped: on the result screen a tap moves on before it's read
            if !skipped && i % 2 == 1 {
                self.wait(0.5)?;
                self.click_name("pvp_skip")?;
            }
        }
        Ok(None)
    }

    /// A read as the game shows it (trimmed, one line), for names kept in files. When the plain
    /// crop reads nothing (Windows OCR on the opponent names, 2026-12-21: it refreshed and
    /// refreshed), again with only the bright text kept, black on white.
    fn raw_text_rect(&mut self, r: PxRect, tag: &str) -> PResult<String> {
        let layout = self.layout;
        let g = imgops::to_gray(&imgops::crop_for_ocr(self.frame()?, &layout, r, 2));
        let raw = self.p.ocr(&imgops::gray_to_frame(&g), &OcrRequest::block())?;
        let t = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        self.debug(format!("{tag} > {raw:?}"));
        if t.chars().any(|c| c.is_alphanumeric()) {
            return Ok(t);
        }
        let mut vals: Vec<u8> = g.pixels().map(|p| p.0[0]).collect();
        if vals.is_empty() {
            return Ok(t);
        }
        vals.sort_unstable();
        let cut = vals[(vals.len() as f32 * 0.85) as usize].max(150);
        let mut bw = g.clone();
        for p in bw.pixels_mut() {
            p.0[0] = if p.0[0] > cut { 0 } else { 255 };
        }
        let bw = imgops::pad(&bw, 10, 255);
        let raw = self.p.ocr(&imgops::gray_to_frame(&bw), &OcrRequest::block())?;
        let t = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        self.debug(format!("{tag} (bright) > {raw:?}"));
        Ok(t)
    }

    fn region_point(&self, name: &str) -> (f32, f32) {
        self.regions.tap_point(&self.layout, name).unwrap_or_else(|e| panic!("unknown region {}", e.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_day_turns_at_20_utc() {
        let h = |d: i64, hh: i64| (d * 86_400 + hh * 3600) * 1000;
        assert_eq!(game_day(h(100, 19)), game_day(h(99, 21)));
        assert_eq!(game_day(h(100, 20)), game_day(h(99, 21)) + 1);
    }

    #[test]
    fn reads() {
        assert_eq!(parse_fraction("add8/8"), Some((8, 8)));
        assert_eq!(parse_fraction("add1/8"), Some((1, 8)));
        assert_eq!(parse_fraction("addl/8"), Some((1, 8)));
        assert_eq!(parse_fraction("add"), None);
        assert_eq!(first_number("296"), Some(296));
        assert_eq!(first_number("5"), Some(5));
        assert_eq!(first_number("l0"), Some(10));
        assert_eq!(first_number(""), None);
    }

    #[test]
    fn pvp_tags() {
        assert_eq!(tag_points("135pointsuponwin"), Some(135));
        assert_eq!(tag_points("9opointsuponwin"), Some(90));
        assert_eq!(tag_points("45pointsuponw1n"), Some(45));
        assert_eq!(tag_points("pointsuponwin"), None);
        let rgb = |r, g, b| Rgb { r, g, b };
        assert_eq!(tag_points_by_colour(rgb(0.77, 0.42, 0.45)), Some(135));
        assert_eq!(tag_points_by_colour(rgb(0.50, 0.48, 0.43)), Some(90));
        assert_eq!(tag_points_by_colour(rgb(0.31, 0.43, 0.44)), Some(45));
    }
}

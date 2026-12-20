//! The daily chores ([chores] in the settings, the "Daily chores" page): once a day, right after
//! the daily reset, from the hub. New in the Rust port (2026-12-20, from a PC 1024x576 recording
//! of doing them by hand; the regions are in regions.toml under "daily chores").
//!
//! 1. the hub's Magia Box "Claim"
//! 2. Bulk Skip (the hub's skip icon): every event quest with skips left, then its results
//! 3. Upgrade Quests (optional): QP from Magical Cubes, never more than the cubes you have, so no
//!    Magica Stones are spent; then 5 skips of the Kioku quest at its current (top) rank (50 QP)
//! 4. Missions: Claim All on every tab, Daily again last ("clear all daily missions"), Monthly
//! 5. Gift Box: Claim All
//! 6. back to the hub, then link raid (the normal hub step) or crys farming
//!
//! It only starts when the bot saw the login rewards (they only come at a reset), and at most once
//! per game day, so the kioku EXP isn't bought again on a restart or a "return to title".
//!
//! Every step checks the screen it expects by its title before tapping on it, and skips the step
//! (with a log line) when that screen doesn't show: a missed tap then costs a step, not a misclick.

use super::*;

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

    /// Do the chores at the next hub without waiting for a reset (PC `--chores-now`, to test them).
    pub fn chores_now(&mut self) {
        self.info("Doing the daily chores at the next hub (--chores-now)");
        self.chores_due = true;
    }

    /// From the hub: every chore, then on to farming. Errors from the platform (stop, window
    /// gone) end the run as usual; a screen that doesn't show only skips its step.
    pub(super) fn daily_chores(&mut self) -> PResult<()> {
        self.chores_due = false;
        self.chores_done_day = Some(game_day(self.p.now_ms()));
        let c = self.s.chores.clone();
        self.info("Daily chores: Magia Box");
        self.click_name("hub_magia_claim")?;
        self.wait(2.0)?;
        self.continue_until_hub()?;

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

        self.info("Daily chores: missions");
        self.open_from_menu("missions_icon", "missions")?;
        self.missions()?;

        self.info("Daily chores: gift box");
        if self.open_from_menu("gift_icon", "gift")? {
            self.click_name("gift_claim_all")?;
            self.wait(2.0)?;
            self.continue_until_title("gift")?;
        }

        // home
        self.click_name("chores_menu")?;
        self.wait(1.0)?;
        self.click_name("home_icon")?;
        self.wait(3.0)?;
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
                return Ok(true);
            }
            self.wait(1.0)?;
        }
        Ok(false)
    }

    /// Tap past result and reward screens ("Tap to continue") until the title shows.
    fn continue_until_title(&mut self, word: &str) -> PResult<bool> {
        for _ in 0..CONTINUE_TAPS {
            if self.title_has(word)? {
                return Ok(true);
            }
            self.click_name("chores_continue")?;
            self.wait(1.5)?;
        }
        self.info(format!("Daily chores: the \"{word}\" screen didn't come back"));
        Ok(false)
    }

    fn continue_until_hub(&mut self) -> PResult<bool> {
        for _ in 0..CONTINUE_TAPS {
            let hub = self.text("home_quests_box")?;
            if hub.contains("ques") && hub.contains("party") {
                return Ok(true);
            }
            self.click_name("hub_continue")?;
            self.wait(1.5)?;
        }
        Ok(false)
    }

    /// The menu (top right) and one of its icons; the icon opens a screen with this title.
    fn open_from_menu(&mut self, icon: &str, title: &str) -> PResult<bool> {
        self.click_name("chores_menu")?;
        self.wait(1.0)?;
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
        self.wait(3.0)?;
        Ok(())
    }

    fn qp_cancel(&mut self) -> PResult<()> {
        self.click_name("qp_add_cancel")?;
        self.wait(1.5)
    }

    /// 5 skips of the Kioku upgrade quest, at the rank it opens on.
    fn kioku_exp(&mut self) -> PResult<()> {
        self.click_name("kioku_card")?;
        self.wait(2.0)?;
        if !self.text("kioku_quest_title")?.contains("upgrade") {
            self.info("Daily chores: the Kioku quest didn't open");
            return Ok(());
        }
        // the rank stays where it was left: everyone has it at the top rank
        self.click_name("kioku_skip")?;
        self.wait(2.0)?;
        if !self.text("skips_title")?.contains("skips") {
            self.info("Daily chores: the skip count didn't open (no QP?)");
            self.click_name("chores_close")?;
            return self.wait(1.5);
        }
        for _ in 1..KIOKU_SKIPS {
            self.click_name("skips_plus")?;
            self.wait(0.3)?;
        }
        let n = first_number(&self.text("skips_count")?);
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
        for tab in ["missions_daily", "missions_weekly", "missions_challenges", "missions_limited", "missions_union", "missions_link_raid", "missions_daily"] {
            self.click_name(tab)?;
            self.wait(1.5)?;
            self.click_name("missions_claim_all")?;
            self.wait(2.5)?;
            // a reward popup or nothing (nothing to claim): the tap lands on empty space then
            self.click_name("chores_continue")?;
            self.wait(1.0)?;
            self.continue_until_title("missions")?;
        }
        self.click_name("missions_monthly")?;
        if self.wait_for_title("monthly", 6)? {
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
}

//! The app window: the link raid bot's settings app or the crys reader's overlay, whichever was
//! open last (`"mode"` in link_raid_app.json). Each lists the other under "Other tool" (below the
//! bot's menu, at the bottom of the crys reader's panel), which swaps to it in the same window; their own settings files stay separate
//! (link-raid-automation-settings.ini, crys_reader_settings.json).

use crate::crys_reader;
use crate::gui;
use eframe::egui::{self, CornerRadius, Rect, Stroke, StrokeKind, Vec2, ViewportCommand, WindowLevel};
use std::time::{Duration, Instant};

/// How long the window takes to morph from one tool to the other.
const MORPH: Duration = Duration::from_millis(260);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Raid,
    Crys,
}

impl Mode {
    fn key(self) -> &'static str {
        match self {
            Mode::Raid => "link_raid",
            Mode::Crys => "crys_reader",
        }
    }
}

fn saved_json() -> serde_json::Value {
    std::fs::read_to_string(gui::SAVED).ok().and_then(|t| serde_json::from_str(&t).ok()).filter(|v: &serde_json::Value| v.is_object()).unwrap_or_else(|| serde_json::json!({}))
}

/// The mode the app was in when it was last closed (the link raid bot the first time).
pub fn last_mode() -> Mode {
    match saved_json().get("mode").and_then(|m| m.as_str()) {
        Some("crys_reader") => Mode::Crys,
        _ => Mode::Raid,
    }
}

fn store_mode(m: Mode) {
    let mut v = saved_json();
    v["mode"] = m.key().into();
    let _ = std::fs::write(gui::SAVED, v.to_string());
}

enum Inner {
    Raid(gui::App),
    Crys(crys_reader::gui::App),
}

struct Root {
    inner: Inner,
    raid_args: crate::Args,
    crys_args: crys_reader::Args,
    /// A switch in progress: when it started and the window size it started from.
    morph: Option<(Instant, Vec2)>,
}

impl Root {
    fn open(ctx: &egui::Context, mode: Mode, raid_args: &crate::Args, crys_args: &crys_reader::Args) -> Inner {
        match mode {
            Mode::Raid => Inner::Raid(gui::App::new(ctx, raid_args.clone())),
            Mode::Crys => Inner::Crys(crys_reader::gui::App::new(ctx, crys_args.clone())),
        }
    }

    fn size(&self) -> Vec2 {
        match &self.inner {
            Inner::Raid(a) => a.size(),
            Inner::Crys(a) => a.size(),
        }
    }

    /// Swap to the other tool in place: the window keeps its top-left corner and morphs from this
    /// tool's size to the other's while the new content fades in (see `ui`).
    fn switch(&mut self, ctx: &egui::Context) {
        let to = match self.inner {
            Inner::Raid(_) => Mode::Crys,
            Inner::Crys(_) => Mode::Raid,
        };
        store_mode(to);
        let from = self.size();
        // the crys reader is a small overlay on top of the game, the bot's app a normal window
        match to {
            Mode::Crys => {
                ctx.send_viewport_cmd(ViewportCommand::Title("Crys Reader".into()));
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
            }
            Mode::Raid => {
                ctx.send_viewport_cmd(ViewportCommand::Title("Link Raid Automation".into()));
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
            }
        }
        self.inner = Self::open(ctx, to, &self.raid_args, &self.crys_args);
        // stay where the window is (each tool would otherwise jump to its own remembered spot)
        match &mut self.inner {
            Inner::Raid(a) => a.move_to = None,
            Inner::Crys(a) => a.placed = true,
        }
        self.morph = Some((Instant::now(), from));
        ctx.request_repaint();
    }
}

impl eframe::App for Root {
    fn clear_color(&self, v: &egui::Visuals) -> [f32; 4] {
        match &self.inner {
            Inner::Raid(a) => a.clear_color(v),
            Inner::Crys(a) => a.clear_color(v),
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // while morphing: a panel growing / shrinking from the old size to the new one, with the
        // new tool fading in inside it
        let morph = self.morph.map(|(t0, from)| {
            let t = (t0.elapsed().as_secs_f32() / MORPH.as_secs_f32()).min(1.0);
            let e = 1.0 - (1.0 - t).powi(3); // ease out
            let target = if self.size() == Vec2::ZERO { from } else { self.size() };
            (t, e, from + (target - from) * e)
        });
        if let Some((_, e, s)) = morph {
            let r = Rect::from_min_size(ui.max_rect().min, s);
            ui.painter().rect_filled(r, CornerRadius::same(18), crate::gui::PANEL);
            ui.painter().rect_stroke(r, CornerRadius::same(18), Stroke::new(1.0, crate::gui::gold(0.28)), StrokeKind::Inside);
            ui.set_clip_rect(r.shrink(1.0));
            ui.multiply_opacity(e * e);
        }
        let switch = match &mut self.inner {
            Inner::Raid(a) => {
                a.ui(ui, frame);
                std::mem::take(&mut a.switch)
            }
            Inner::Crys(a) => {
                a.ui(ui, frame);
                std::mem::take(&mut a.switch)
            }
        };
        if let Some((t, _, s)) = morph {
            // after the tool's own InnerSize, so this one wins until the morph ends
            let target = self.size();
            if t >= 1.0 && target != Vec2::ZERO {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(target));
                self.morph = None;
            } else {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(s.ceil()));
                ctx.request_repaint();
            }
        }
        if switch {
            self.switch(&ctx);
        }
    }
}

/// Open the app in `mode`. Arguments not given are the defaults (no command-line options).
pub fn run(mode: Mode, raid_args: Option<crate::Args>, crys_args: Option<crys_reader::Args>) -> Result<(), String> {
    let raid_args = match raid_args {
        Some(a) => a,
        None => crate::parse_args_from(vec![])?,
    };
    let crys_args = match crys_args {
        Some(a) => a,
        None => crys_reader::parse_args_from(vec![])?,
    };
    store_mode(mode);
    let vp = match mode {
        Mode::Raid => gui::viewport(),
        Mode::Crys => crys_reader::gui::viewport(),
    }
    .with_icon(gui::icon());
    let opts = eframe::NativeOptions { viewport: vp, ..Default::default() };
    eframe::run_native(
        "Link Raid Automation",
        opts,
        Box::new(move |cc| {
            let inner = Root::open(&cc.egui_ctx, mode, &raid_args, &crys_args);
            Ok(Box::new(Root { inner, raid_args, crys_args, morph: None }))
        }),
    )
    .map_err(|e| format!("could not open the app: {e}"))
}

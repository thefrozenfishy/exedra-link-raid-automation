//! The app window: the link raid bot's settings app or the crys reader's overlay, whichever was
//! open last (`"mode"` in link_raid_app.json). Each lists the other under "Other tool" (below the
//! bot's menu, at the bottom of the crys reader's panel), which swaps to it in the same window; their own settings files stay separate
//! (link-raid-automation-settings.ini, crys_reader_settings.json).

use crate::crys_reader;
use crate::gui;
use eframe::egui::{self, ViewportCommand, WindowLevel};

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
}

impl Root {
    fn open(ctx: &egui::Context, mode: Mode, raid_args: &crate::Args, crys_args: &crys_reader::Args) -> Inner {
        match mode {
            Mode::Raid => Inner::Raid(gui::App::new(ctx, raid_args.clone())),
            Mode::Crys => Inner::Crys(crys_reader::gui::App::new(ctx, crys_args.clone())),
        }
    }

    fn switch(&mut self, ctx: &egui::Context) {
        let to = match self.inner {
            Inner::Raid(_) => Mode::Crys,
            Inner::Crys(_) => Mode::Raid,
        };
        store_mode(to);
        // the crys reader is a small overlay on top of the game, the bot's app a normal window
        match to {
            Mode::Crys => {
                ctx.send_viewport_cmd(ViewportCommand::Title("Crys Reader".into()));
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
                if let Some((x, y)) = crys_reader::gui::saved_position() {
                    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(egui::pos2(x, y)));
                }
            }
            Mode::Raid => {
                ctx.send_viewport_cmd(ViewportCommand::Title("Link Raid Automation".into()));
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
            }
        }
        self.inner = Self::open(ctx, to, &self.raid_args, &self.crys_args);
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
            Ok(Box::new(Root { inner, raid_args, crys_args }))
        }),
    )
    .map_err(|e| format!("could not open the app: {e}"))
}

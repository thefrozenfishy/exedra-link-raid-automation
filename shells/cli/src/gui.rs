//! The app (default on Windows), styled like the crys reader and the Exedra Toolbox (dark gray,
//! gold accent, rounded):
//! - the settings app: every setting of `link-raid-automation-settings.ini` on five pages
//!   (drawn from `lra_kernel::form`, which the Android app will use too), the friends / hates
//!   lists, and Start. Changes are saved to the ini right away.
//! - while running: Start shrinks it to a round bubble on top of the game that shows the bot is
//!   running (spinner) or paused. Click it to open the app: current screen, log, Pause / Stop.
//!   Both can be dragged anywhere.
//!
//! The game is captured with PrintWindow, so the bubble never shows up in what the bot reads.
//! Around every click the window is made mouse-transparent ([`Hooks::input`]).

use crate::{Args, Controls, Hooks};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, RichText, Sense, Stroke, Vec2, ViewportCommand, WindowLevel,
};
use lra_kernel::form::{self, check, ini_get, ini_set, team_fields, Field, Kind, Page};
use lra_kernel::platform::LogLevel;
use lra_kernel::settings::Settings;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

// ------------------------------------------------------------------ colours (dmg-calc style.css)

const BG: Color32 = Color32::from_rgb(0x1f, 0x1f, 0x1f);
pub(crate) const PANEL: Color32 = Color32::from_rgb(28, 28, 28);
const TEXT: Color32 = Color32::from_rgb(0xf8, 0xee, 0xd7);
const MUTED: Color32 = Color32::from_rgb(0xc8, 0xb9, 0x9b);
const ACCENT: Color32 = Color32::from_rgb(0xf6, 0xd4, 0x85);
const ACCENT_STRONG: Color32 = Color32::from_rgb(0xd4, 0xa8, 0x5c);
const DANGER: Color32 = Color32::from_rgb(0xff, 0x9b, 0x8f);
const SUCCESS: Color32 = Color32::from_rgb(0x79, 0xd5, 0xaa);

pub(crate) fn gold(a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(246, 214, 130, (a * 255.0) as u8)
}
fn white(a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(255, 255, 255, (a * 255.0) as u8)
}

const APP: Vec2 = Vec2::new(720.0, 620.0);
const NAV_W: f32 = 160.0;
const BUBBLE: f32 = 64.0;
const COMMUNITY_FORM: &str = "https://thefrozenfishy.github.io/exedra-dmg-calc/#/link-raid";

fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = gold(0.18);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    let r = CornerRadius::same(12);
    for (w, fill, stroke) in [
        (&mut v.widgets.inactive, white(0.08), white(0.08)),
        (&mut v.widgets.hovered, white(0.16), gold(0.35)),
        (&mut v.widgets.active, white(0.20), ACCENT),
        (&mut v.widgets.open, white(0.12), gold(0.28)),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0, stroke);
        w.corner_radius = r;
        w.fg_stroke = Stroke::new(1.5, TEXT);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, gold(0.14));
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.noninteractive.corner_radius = r;
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.item_spacing = Vec2::new(8.0, 7.0);
        s.spacing.interact_size.y = 26.0;
    });
}

fn accent_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(ACCENT).strong().size(15.0))
            .fill(gold(0.12))
            .stroke(Stroke::new(1.0, gold(0.28)))
            .corner_radius(CornerRadius::same(14))
            .min_size(Vec2::new(110.0, 32.0)),
    )
}

fn small_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).size(13.0)).corner_radius(CornerRadius::same(12)))
}

fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(white(0.035))
        .stroke(Stroke::new(1.0, gold(0.12)))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

// ------------------------------------------------------------------ run state shared with the bot thread

#[derive(Clone, PartialEq)]
enum Run {
    Idle,
    Running,
    Ended { ok: bool, msg: String },
}

struct Shared {
    ctx: egui::Context,
    run: Mutex<Run>,
    /// v1 state name of the current screen.
    screen: Mutex<String>,
    log: Mutex<VecDeque<(LogLevel, String)>>,
    controls: Mutex<Controls>,
    /// the newer release and its changes, when there is one (checked once at start)
    update: Mutex<Option<crate::update::Update>>,
}

impl Hooks for Shared {
    fn status(&self, level: LogLevel, msg: &str) {
        // debug lines only arrive in debug mode (the shell filters them); a new screen is logged
        // once when it changes, the same state every tick is only shown in the status line
        let line = match msg.strip_prefix("Current State: ") {
            Some(s) => {
                let mut screen = self.screen.lock().unwrap();
                let changed = *screen != s;
                *screen = s.to_string();
                changed.then(|| format!("Screen: {s}"))
            }
            None => Some(msg.to_string()),
        };
        if let Some(line) = line {
            let mut l = self.log.lock().unwrap();
            l.push_back((level, line));
            while l.len() > 3000 {
                l.pop_front();
            }
        }
        self.ctx.request_repaint();
    }

    fn input(&self, through: bool) {
        self.ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(through));
        self.ctx.request_repaint();
        if through {
            // let the window manager apply it before the click goes out
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

/// "HOME_SCREEN_CAN_HOST" -> "Home screen can host".
fn pretty(state: &str) -> String {
    let s = state.replace('_', " ").to_lowercase();
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

// ------------------------------------------------------------------ window positions remembered between starts

/// `link_raid_app.json` next to the exe's working folder.
#[derive(Default, Clone, Copy)]
struct Saved {
    app: Option<(f32, f32)>,
    bubble: Option<(f32, f32)>,
}

pub const SAVED: &str = "link_raid_app.json";

fn load_saved() -> Saved {
    let v: serde_json::Value = std::fs::read_to_string(SAVED).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let p = |k: &str| {
        let a = v.get(k)?.as_array()?;
        Some((a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32))
    };
    Saved { app: p("app"), bubble: p("bubble") }
}

fn store_saved(s: &Saved) {
    // other keys (the app's mode, see app.rs) stay
    let mut v: serde_json::Value = std::fs::read_to_string(SAVED).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if !v.is_object() {
        v = serde_json::json!({});
    }
    if let Some((x, y)) = s.app {
        v["app"] = serde_json::json!([x, y]);
    }
    if let Some((x, y)) = s.bubble {
        v["bubble"] = serde_json::json!([x, y]);
    }
    let _ = std::fs::write(SAVED, v.to_string());
}

// ------------------------------------------------------------------ the app

pub struct App {
    args: Args,
    /// The "Crys Reader" button was clicked: the app swaps to the other tool.
    pub switch: bool,
    shared: Arc<Shared>,
    bubble: bool,
    page: Page,
    /// The settings file as text; every valid change is written straight back.
    ini: String,
    /// What is typed in text boxes, by "section.key", kept while it isn't valid yet.
    typed: HashMap<String, String>,
    friends: String,
    hates: String,
    /// the PvP no-fight list (the bot adds players it lost to while it runs)
    pvp_no_fight: String,
    community: Arc<Mutex<Option<usize>>>,
    saved: Saved,
    size: Vec2,
    error_shown: bool,
    /// Bubble moved onto the game's top-left corner yet (first start, once the scale is known).
    placed_bubble: bool,
    /// The OuterPosition to send next frame after a mode switch.
    pub(crate) move_to: Option<(f32, f32)>,
}

impl App {
    /// The window size it last fitted itself to (app.rs animates between the two tools' sizes).
    pub fn size(&self) -> Vec2 {
        self.size
    }

    pub fn new(ctx: &egui::Context, args: Args) -> App {
        style(ctx);
        let shared = Arc::new(Shared {
            ctx: ctx.clone(),
            run: Mutex::new(Run::Idle),
            screen: Mutex::new(String::new()),
            log: Mutex::new(VecDeque::new()),
            controls: Mutex::new(Controls::default()),
            update: Mutex::new(None),
        });
        {
            let s = shared.clone();
            std::thread::spawn(move || {
                if let Some(u) = crate::newer_version() {
                    *s.update.lock().unwrap() = Some(u);
                    s.ctx.request_repaint();
                }
            });
        }
        // like v1: the file is filled in with every default and written back on start
        let src = std::fs::read_to_string(&args.settings).unwrap_or_default();
        let ini = lra_kernel::settings::complete_legacy_ini(&src);
        if ini != src {
            let _ = std::fs::write(&args.settings, &ini);
        }
        let read = |p: &str| {
            if !std::path::Path::new(p).exists() {
                let _ = std::fs::write(p, "");
            }
            std::fs::read_to_string(p).unwrap_or_default()
        };
        let community = Arc::new(Mutex::new(None));
        {
            let (c, ctx) = (community.clone(), ctx.clone());
            std::thread::spawn(move || {
                if let Some(t) = crate::http_get(lra_kernel::raid::COMMUNITY_URL) {
                    *c.lock().unwrap() = Some(lra_kernel::names::parse_name_list(&t).len());
                    ctx.request_repaint();
                }
            });
        }
        let saved = load_saved();
        App {
            args,
            switch: false,
            shared,
            bubble: false,
            page: Page::LinkRaid,
            ini,
            typed: HashMap::new(),
            friends: read("friends.txt"),
            hates: read("hates.txt"),
            pvp_no_fight: read(form::PVP_NO_FIGHT_FILE),
            community,
            // back where it was last (matters when switching here from the crys reader)
            move_to: saved.app,
            saved,
            size: Vec2::ZERO,
            error_shown: false,
            placed_bubble: false,
        }
    }

    fn run_state(&self) -> Run {
        self.shared.run.lock().unwrap().clone()
    }

    fn set_bubble(&mut self, ctx: &egui::Context, b: bool) {
        self.bubble = b;
        self.size = Vec2::ZERO; // re-measured next frame
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if b { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal }));
        self.move_to = sane_pos(if b { self.saved.bubble } else { self.saved.app });
        if b && self.saved.bubble.is_none() {
            self.placed_bubble = false; // first time: onto the game
        }
        ctx.request_repaint();
    }

    fn set(&mut self, section: &str, key: &str, value: &str) {
        if ini_get(&self.ini, section, key) == value.trim() {
            return;
        }
        self.ini = ini_set(&self.ini, section, key, value);
        let _ = std::fs::write(&self.args.settings, &self.ini);
    }

    /// Everything the bot would refuse to start with.
    fn problems(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .typed
            .iter()
            .filter_map(|(id, v)| {
                let f = form::FIELDS.iter().find(|f| format!("{}.{}", f.section, f.key) == *id)?;
                check(f.kind, v).err().map(|e| format!("{}: {e}", f.label))
            })
            .collect();
        if let Err(e) = Settings::from_legacy_ini(&self.ini).and_then(|s| s.resolve()) {
            out.push(e.0);
        }
        out
    }

    fn start(&mut self, ctx: &egui::Context) {
        let c = Controls::default();
        crate::install_hotkeys(&c.stop, &c.pause, &c.snap);
        *self.shared.controls.lock().unwrap() = c.clone();
        *self.shared.run.lock().unwrap() = Run::Running;
        *self.shared.screen.lock().unwrap() = String::new();
        self.shared.log.lock().unwrap().clear();
        self.error_shown = false;
        let shared = self.shared.clone();
        let a = self.args.clone();
        std::thread::Builder::new()
            .name("link-raid".into())
            .stack_size(64 << 20)
            .spawn(move || {
                let hooks: Arc<dyn Hooks> = shared.clone();
                // a bug outside the bot's own per-tick catch (setup etc.) ends the run with a
                // message instead of leaving the app on "Running"
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::run_bot(&a, &c, Some(hooks))))
                    .unwrap_or_else(|p| {
                        let msg = p
                            .downcast_ref::<String>()
                            .cloned()
                            .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                            .unwrap_or_else(|| "unknown".into());
                        Err(format!("The bot crashed: {msg}. Please send debug/logs to TFF."))
                    });
                c.stop.store(true, Ordering::Relaxed);
                shared.input(false);
                *shared.run.lock().unwrap() = match r {
                    Ok(()) => Run::Ended { ok: true, msg: "Stopped.".into() },
                    Err(e) => Run::Ended { ok: false, msg: e },
                };
                shared.ctx.request_repaint();
            })
            .ok();
        self.set_bubble(ctx, true);
    }

    fn controls(&self) -> Controls {
        self.shared.controls.lock().unwrap().clone()
    }

    // ---------------------------------------------------------------- bubble

    fn bubble_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(BUBBLE), Sense::click_and_drag());
        let c = rect.center();
        let p = ui.painter().clone();
        p.circle_filled(c, BUBBLE / 2.0 - 2.0, PANEL);
        p.circle_stroke(c, BUBBLE / 2.0 - 3.0, Stroke::new(2.0, if resp.hovered() { ACCENT } else { gold(0.45) }));
        let run = self.run_state();
        let paused = self.controls().pause.load(Ordering::Relaxed);
        let ic = c + Vec2::new(0.0, -7.0);
        let label = match &run {
            Run::Running if !paused => {
                let r = egui::Rect::from_center_size(ic, Vec2::splat(18.0));
                ui.put(r, egui::Spinner::new().size(18.0).color(ACCENT));
                ctx.request_repaint_after(Duration::from_millis(50));
                "LR"
            }
            Run::Running => {
                for dx in [-4.0, 4.0] {
                    let r = egui::Rect::from_center_size(ic + Vec2::new(dx, 0.0), Vec2::new(4.0, 13.0));
                    p.rect_filled(r, CornerRadius::same(1), ACCENT);
                }
                "Paused"
            }
            Run::Ended { ok: true, .. } => {
                let pts = vec![ic + Vec2::new(-6.0, 0.0), ic + Vec2::new(-1.5, 5.0), ic + Vec2::new(7.0, -5.0)];
                p.add(egui::Shape::line(pts, Stroke::new(2.5, SUCCESS)));
                "Stopped"
            }
            Run::Ended { ok: false, .. } => {
                p.text(ic, Align2::CENTER_CENTER, "!", FontId::proportional(18.0), DANGER);
                "Error"
            }
            Run::Idle => {
                let pts = vec![ic + Vec2::new(-5.0, -8.0), ic + Vec2::new(8.0, 0.0), ic + Vec2::new(-5.0, 8.0)];
                p.add(egui::Shape::convex_polygon(pts, ACCENT, Stroke::NONE));
                "LR"
            }
        };
        p.text(c + Vec2::new(0.0, 13.0), Align2::CENTER_CENTER, label, FontId::proportional(11.0), TEXT);
        let tip = self.shared.screen.lock().unwrap().clone();
        let resp = if tip.is_empty() { resp } else { resp.on_hover_text(pretty(&tip)) };
        if resp.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if resp.clicked() {
            self.set_bubble(&ctx, false);
        }
    }

    // ---------------------------------------------------------------- app

    fn header(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            let t = ui.add(
                egui::Label::new(RichText::new("Link Raid Automation").color(ACCENT).strong().size(19.0)).sense(Sense::click_and_drag()),
            );
            if t.drag_started() {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
            ui.label(RichText::new(crate::VERSION).color(MUTED).size(11.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let running = self.run_state() == Run::Running;
                if !running && small_button(ui, "×").on_hover_text("Close").clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                if running && small_button(ui, "—").on_hover_text("Shrink to the bubble").clicked() {
                    self.set_bubble(&ctx, true);
                }
            });
        });
        if let Some(u) = self.shared.update.lock().unwrap().clone() {
            update_banner(ui, &u);
        }
        // the tools as tabs, as on the crys panel: this bot, then the two crys tools
        ui.horizontal(|ui| {
            let _ = ui.selectable_label(true, "Autoplayer");
            for (label, reroll, what) in [
                ("Read crys", false, "Reads every kioku's crystalis, levels and ascension for the Toolbox"),
                ("Reroll crys", true, "Rolls a crys's boost effects with Auto Roll until your targets are in"),
            ] {
                if ui.selectable_label(false, label).on_hover_text(what).clicked() {
                    crate::crys_reader::gui::set_tool(reroll);
                    self.switch = true;
                }
            }
        });
    }

    fn nav(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            ui.set_width(NAV_W);
            for p in Page::ALL {
                let on = self.page == p;
                let b = egui::Button::new(RichText::new(p.title()).color(if on { ACCENT } else { TEXT }).size(14.0))
                    .fill(if on { gold(0.12) } else { Color32::TRANSPARENT })
                    .stroke(Stroke::new(1.0, if on { gold(0.28) } else { Color32::TRANSPARENT }))
                    .corner_radius(CornerRadius::same(12))
                    .min_size(Vec2::new(NAV_W, 32.0));
                if ui.add(b).clicked() {
                    self.page = p;
                }
            }
        });
    }

    fn field_ui(&mut self, ui: &mut egui::Ui, f: &Field) {
        let id = format!("{}.{}", f.section, f.key);
        let cur = ini_get(&self.ini, f.section, f.key);
        match f.kind {
            Kind::Bool => {
                let mut on = matches!(cur.to_lowercase().as_str(), "1" | "yes" | "true" | "on");
                if ui.checkbox(&mut on, RichText::new(f.label).size(14.0)).changed() {
                    self.set(f.section, f.key, if on { "true" } else { "false" });
                }
            }
            Kind::Choice(opts) if std::ptr::eq(opts, lra_kernel::form::ELEMENTS) => {
                // the elements as their in-game icons (same as the Toolbox's)
                ui.label(RichText::new(f.label).size(14.0));
                let k = cur.trim().to_lowercase();
                ui.horizontal_wrapped(|ui| {
                    for o in opts {
                        let Some(tex) = element_icon(ui.ctx(), o) else { continue };
                        let img = egui::Image::from_texture(egui::load::SizedTexture::from_handle(&tex)).fit_to_exact_size(Vec2::splat(28.0));
                        let on = *o == k;
                        let b = egui::Button::image(img)
                            .fill(if on { gold(0.16) } else { Color32::TRANSPARENT })
                            .stroke(Stroke::new(1.0, if on { ACCENT } else { Color32::TRANSPARENT }))
                            .corner_radius(CornerRadius::same(10));
                        let mut name = o.to_string();
                        name[..1].make_ascii_uppercase();
                        if ui.add(b).on_hover_text(name).clicked() {
                            self.set(f.section, f.key, o);
                        }
                    }
                });
            }
            Kind::Choice(opts) => {
                ui.label(RichText::new(f.label).size(14.0));
                let k = cur.replace(' ', "").to_lowercase();
                if opts.len() > 6 {
                    let shown = opts.iter().find(|o| o.replace(' ', "").to_lowercase() == k).copied().unwrap_or(cur.as_str()).to_string();
                    egui::ComboBox::from_id_salt(&id).selected_text(shown).width(180.0).show_ui(ui, |ui| {
                        for o in opts {
                            if ui.selectable_label(o.replace(' ', "").to_lowercase() == k, *o).clicked() {
                                self.set(f.section, f.key, o);
                            }
                        }
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for o in opts {
                            if ui.selectable_label(o.replace(' ', "").to_lowercase() == k, *o).clicked() {
                                self.set(f.section, f.key, o);
                            }
                        }
                    });
                }
            }
            Kind::Speed => {
                ui.label(RichText::new(f.label).size(14.0));
                let mut v: f32 = cur.parse().unwrap_or(1.0);
                ui.horizontal(|ui| {
                    for (label, x) in [("Normal", 1.0), ("Slow", 1.5), ("Very slow", 2.0)] {
                        if ui.selectable_label((v - x).abs() < 1e-3, label).clicked() {
                            v = x;
                        }
                    }
                    ui.add(egui::DragValue::new(&mut v).range(0.5..=10.0).speed(0.05).max_decimals(2));
                });
                let s = if v.fract() == 0.0 { format!("{}", v as i32) } else { format!("{v}") };
                if s != cur {
                    self.set(f.section, f.key, &s);
                }
            }
            Kind::Text | Kind::OptText | Kind::Diff | Kind::OptDiff | Kind::DiffList => {
                ui.label(RichText::new(f.label).size(14.0));
                let mut text = self.typed.get(&id).cloned().unwrap_or(cur.clone());
                let width = if matches!(f.kind, Kind::Diff | Kind::OptDiff) { 80.0 } else { 260.0 };
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(width));
                if r.changed() {
                    match check(f.kind, &text) {
                        Ok(()) => {
                            self.typed.remove(&id);
                            self.set(f.section, f.key, &text);
                        }
                        Err(_) => {
                            self.typed.insert(id.clone(), text.clone());
                        }
                    }
                }
                if let Some(t) = self.typed.get(&id) {
                    if let Err(e) = check(f.kind, t) {
                        ui.label(RichText::new(e).color(DANGER).size(12.0));
                    }
                }
            }
        }
        if !f.help.is_empty() {
            ui.label(RichText::new(f.help).color(MUTED).size(12.0));
        }
        ui.add_space(6.0);
    }

    fn page_ui(&mut self, ui: &mut egui::Ui) {
        let page = self.page;
        ui.label(RichText::new(page.title()).color(ACCENT).strong().size(17.0));
        if !page.intro().is_empty() {
            ui.label(RichText::new(page.intro()).color(MUTED).size(12.5));
        }
        ui.add_space(4.0);
        if page == Page::Teams {
            let default = ini_get(&self.ini, "general", "default_team");
            card(ui, |ui| {
                let teams = team_fields();
                for pair in teams.chunks(2) {
                    ui.horizontal(|ui| {
                        for (key, label) in pair {
                            ui.add_sized([52.0, 26.0], egui::Label::new(label.as_str()));
                            let mut v = ini_get(&self.ini, "team_overrides", key);
                            let edit = egui::TextEdit::singleline(&mut v).hint_text(default.as_str());
                            if ui.add_sized([150.0, 26.0], edit).changed() {
                                self.set("team_overrides", key, &v);
                            }
                            ui.add_space(14.0);
                        }
                    });
                }
            });
            return;
        }
        let fields: Vec<&Field> = form::FIELDS.iter().filter(|f| f.page == page).collect();
        card(ui, |ui| {
            for f in fields {
                if let Some(n) = f.needs {
                    if !matches!(ini_get(&self.ini, f.section, n).to_lowercase().as_str(), "1" | "yes" | "true" | "on") {
                        continue;
                    }
                }
                self.field_ui(ui, f);
            }
        });
        if page == Page::Joining {
            ui.add_space(6.0);
            self.lists_ui(ui);
        }
        if page == Page::Chores {
            ui.add_space(6.0);
            self.pvp_list_ui(ui);
        }
    }

    fn pvp_list_ui(&mut self, ui: &mut egui::Ui) {
        card(ui, |ui| {
            let file = form::PVP_NO_FIGHT_FILE;
            ui.label(RichText::new(format!("PvP no-fight list ({file})")).size(14.0));
            ui.label(RichText::new("One player name per line: never picked as a PvP opponent. Players it loses to are added here while it runs (see pvp_log.txt).").color(MUTED).size(12.0));
            let r = ui.add(egui::TextEdit::multiline(&mut self.pvp_no_fight).id_salt(file).desired_rows(6).desired_width(f32::INFINITY));
            if r.changed() {
                let _ = std::fs::write(file, self.pvp_no_fight.as_str());
            } else if !r.has_focus() {
                // the bot may have added names since: show the file as it is now
                if let Ok(t) = std::fs::read_to_string(file) {
                    self.pvp_no_fight = t;
                }
            }
            let n = lra_kernel::names::parse_name_list(&self.pvp_no_fight).len();
            ui.label(RichText::new(format!("{n} names")).color(MUTED).size(12.0));
        });
    }

    fn lists_ui(&mut self, ui: &mut egui::Ui) {
        ui.columns(2, |cols| {
            for (i, (title, file)) in [("Friends (friends.txt)", "friends.txt"), ("Hates (hates.txt)", "hates.txt")].into_iter().enumerate() {
                let ui = &mut cols[i];
                card(ui, |ui| {
                    ui.label(RichText::new(title).size(14.0));
                    ui.label(RichText::new("One player name per line.").color(MUTED).size(12.0));
                    let text = if i == 0 { &mut self.friends } else { &mut self.hates };
                    let r = ui.add(egui::TextEdit::multiline(text).id_salt(file).desired_rows(8).desired_width(f32::INFINITY));
                    if r.changed() {
                        let _ = std::fs::write(file, text.as_str());
                    }
                    let n = lra_kernel::names::parse_name_list(text).len();
                    ui.label(RichText::new(format!("{n} names")).color(MUTED).size(12.0));
                });
            }
        });
        ui.add_space(4.0);
        card(ui, |ui| {
            let n = *self.community.lock().unwrap();
            ui.label(match n {
                Some(n) => format!("Community list: {n} players (fetched online when the bot starts)."),
                None => "Community list: fetched online when the bot starts.".into(),
            });
            if ui.link("Add yourself to the community list").clicked() {
                open_link(COMMUNITY_FORM);
            }
        });
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let problems = self.problems();
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled_ui(problems.is_empty(), |ui| accent_button(ui, "Start Autoplayer")).inner.clicked() {
                    self.start(&ctx);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if let Some(p) = problems.first() {
                        ui.label(RichText::new(p).color(DANGER).size(12.5));
                    } else {
                        ui.label(
                            RichText::new("Open the game, then Start. Ctrl+Shift+Q stops, Ctrl+Shift+E pauses.").color(MUTED).size(12.5),
                        );
                    }
                });
            });
        });
    }

    fn settings_ui(&mut self, ui: &mut egui::Ui) {
        let h = ui.available_height() - 52.0;
        let w = ui.available_width();
        ui.allocate_ui_with_layout(Vec2::new(w, h), Layout::left_to_right(Align::Min), |ui| {
            ui.allocate_ui_with_layout(Vec2::new(NAV_W, h), Layout::top_down(Align::Min), |ui| self.nav(ui));
            ui.separator();
            let pw = ui.available_width();
            ui.allocate_ui_with_layout(Vec2::new(pw, h), Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("page").max_height(h).auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_width(pw - 14.0);
                    self.page_ui(ui);
                });
            });
        });
        ui.separator();
        self.footer(ui);
    }

    fn running_ui(&mut self, ui: &mut egui::Ui, run: Run) {
        let ctx = ui.ctx().clone();
        let c = self.controls();
        let paused = c.pause.load(Ordering::Relaxed);
        card(ui, |ui| match &run {
            Run::Running => {
                ui.horizontal(|ui| {
                    if !paused {
                        ui.add(egui::Spinner::new().size(16.0).color(ACCENT));
                        ctx.request_repaint_after(Duration::from_millis(100));
                    }
                    let screen = self.shared.screen.lock().unwrap().clone();
                    let what = if paused {
                        "Paused".to_string()
                    } else if screen.is_empty() {
                        "Starting...".into()
                    } else {
                        format!("Running: {}", pretty(&screen))
                    };
                    ui.label(RichText::new(what).color(ACCENT).strong().size(15.0));
                });
                ui.horizontal(|ui| {
                    if accent_button(ui, if paused { "Resume" } else { "Pause" }).clicked() {
                        c.pause.store(!paused, Ordering::Relaxed);
                    }
                    if small_button(ui, "Stop").clicked() {
                        c.stop.store(true, Ordering::Relaxed);
                        c.pause.store(false, Ordering::Relaxed);
                    }
                    if small_button(ui, "Shrink to the bubble").clicked() {
                        self.set_bubble(&ctx, true);
                    }
                });
                ui.label(RichText::new("Settings can be changed after stopping.").color(MUTED).size(12.0));
            }
            Run::Ended { ok, msg } => {
                ui.label(RichText::new(msg).color(if *ok { SUCCESS } else { DANGER }));
                if small_button(ui, "Back to the settings").clicked() {
                    *self.shared.run.lock().unwrap() = Run::Idle;
                }
            }
            Run::Idle => {}
        });
        ui.add_space(6.0);
        ui.label(RichText::new("Log").color(ACCENT_STRONG).size(11.0).strong());
        egui::ScrollArea::vertical().id_salt("log").stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
            for (level, line) in self.shared.log.lock().unwrap().iter() {
                let col = match level {
                    LogLevel::Error => DANGER,
                    LogLevel::Warn => ACCENT,
                    _ => TEXT,
                };
                ui.label(RichText::new(line).color(col).size(12.5).monospace());
            }
        });
    }
}

/// "A new version is available": a gold bar under the header that opens the release page.
pub fn update_banner(ui: &mut egui::Ui, u: &crate::update::Update) {
    egui::Frame::new()
        .fill(gold(0.14))
        .stroke(Stroke::new(1.0, gold(0.4)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let head = if u.dev {
                format!("The latest release is {} (this is a dev build). Click to download.", u.latest)
            } else {
                format!("A new version is available ({}, you have {}). Click to download.", u.latest, crate::VERSION)
            };
            let r = ui
                .add(egui::Label::new(RichText::new(head).color(ACCENT).size(12.5)).sense(Sense::click()))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(&u.url);
            if r.clicked() {
                open_link(&u.url);
            }
            if u.changes.is_empty() {
                return;
            }
            let mut open = update_details();
            ui.horizontal(|ui| {
                let what = if u.dev { "Latest changes" } else { "What you're missing" };
                ui.label(RichText::new(what).color(TEXT).size(12.0).strong());
                let t = if open { "Hide details" } else { "Show details" };
                if ui
                    .add(egui::Label::new(RichText::new(t).color(MUTED).size(11.0).underline()).sense(Sense::click()))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    open = !open;
                    set_update_details(open);
                }
            });
            if !open {
                return;
            }
            for c in &u.changes {
                ui.label(RichText::new(format!("• {}", c.title)).color(TEXT).size(12.0));
            }
            if u.more > 0 {
                use std::sync::atomic::Ordering;
                if ALL_CHANGES.load(Ordering::Relaxed) {
                    for c in &u.rest {
                        ui.label(RichText::new(format!("• {}", c.title)).color(TEXT).size(12.0));
                    }
                }
                let t = if ALL_CHANGES.load(Ordering::Relaxed) { "Show fewer".to_string() } else { format!("…and {} more", u.more) };
                if ui
                    .add(egui::Label::new(RichText::new(t).color(MUTED).size(11.0).underline()).sense(Sense::click()))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    ALL_CHANGES.fetch_xor(true, Ordering::Relaxed);
                }
            }
        });
}

/// "…and N more" was clicked: the banner lists every change (until "Show fewer").
static ALL_CHANGES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the update banner lists the changes (else just its two lines): 0 not read yet, 1 open, 2 hidden.
static UPDATE_DETAILS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Open until hidden, remembered in `link_raid_app.json` ("update_details"), shared by both
/// tools' windows.
fn update_details() -> bool {
    use std::sync::atomic::Ordering;
    if UPDATE_DETAILS.load(Ordering::Relaxed) == 0 {
        let v: serde_json::Value = std::fs::read_to_string(SAVED).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let open = v.get("update_details").and_then(|x| x.as_bool()).unwrap_or(true);
        UPDATE_DETAILS.store(if open { 1 } else { 2 }, Ordering::Relaxed);
    }
    UPDATE_DETAILS.load(Ordering::Relaxed) == 1
}

fn set_update_details(open: bool) {
    UPDATE_DETAILS.store(if open { 1 } else { 2 }, std::sync::atomic::Ordering::Relaxed);
    // other keys stay
    let mut v: serde_json::Value = std::fs::read_to_string(SAVED).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if !v.is_object() {
        v = serde_json::json!({});
    }
    v["update_details"] = serde_json::json!(open);
    let _ = std::fs::write(SAVED, v.to_string());
}

/// Open a web page in the default browser.
fn open_link(url: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// Top-left corner of the game's client area in physical screen pixels, if the game is open.
fn game_origin(title: &str) -> Option<(f32, f32)> {
    #[cfg(windows)]
    {
        let w = crate::window::GameWindow::find(title).ok()?;
        let (x, y, _, _) = w.client_rect().ok()?;
        Some((x as f32, y as f32))
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        None
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4] // transparent: only the rounded app / round bubble are visible
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let run = self.run_state();
        // a failed run opens the app so the error is visible
        if self.bubble && matches!(run, Run::Ended { ok: false, .. }) && !self.error_shown {
            self.error_shown = true;
            self.set_bubble(&ctx, false);
        }
        if let Some((x, y)) = self.move_to.take() {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(egui::pos2(x, y)));
        }
        // the bubble starts on top of the game, in its top-left corner
        if self.bubble && !self.placed_bubble {
            if let Some(ppp) = ctx.input(|i| i.viewport().native_pixels_per_point) {
                self.placed_bubble = true;
                if let Some((x, y)) = game_origin(&ini_get(&self.ini, "general", "exe_name")) {
                    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(egui::pos2(x / ppp + 12.0, y / ppp + 12.0)));
                }
            }
        }
        let content = if self.bubble {
            egui::Frame::new().show(ui, |ui| self.bubble_ui(ui)).response.rect.size()
        } else {
            egui::Frame::new()
                .fill(PANEL)
                .stroke(Stroke::new(1.0, gold(0.28)))
                .corner_radius(CornerRadius::same(18))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    let bg = ui.scope_builder(egui::UiBuilder::new().sense(Sense::drag()), |ui| {
                        ui.set_width(APP.x - 32.0);
                        ui.set_height(APP.y - 32.0);
                        self.header(ui);
                        ui.add_space(4.0);
                        match run {
                            Run::Idle => self.settings_ui(ui),
                            r => self.running_ui(ui, r),
                        }
                    });
                    if bg.response.drag_started() {
                        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                    }
                })
                .response
                .rect
                .size()
        };
        let want = Vec2::new(content.x.ceil(), content.y.ceil());
        if (want - self.size).length() > 1.0 {
            self.size = want;
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(want));
        }
        // remember where each form was dragged
        if let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
            let pos = sane_pos(Some((r.min.x, r.min.y)));
            let slot = if self.bubble { &mut self.saved.bubble } else { &mut self.saved.app };
            if pos.is_some() && self.move_to.is_none() && *slot != pos && !ctx.input(|i| i.pointer.any_down()) && self.size != Vec2::ZERO {
                *slot = pos;
                store_saved(&self.saved);
            }
        }
    }
}

/// A saved window position, or None when it's off every screen: Windows reports about
/// (-32000, -32000) for a minimized window, and a run that saved that opened the next time off
/// screen, only its console showing (2026-12-30: crys reader at -31988, -31988).
pub fn sane_pos(p: Option<(f32, f32)>) -> Option<(f32, f32)> {
    p.filter(|(x, y)| x.abs() < 16000.0 && y.abs() < 16000.0)
}

/// An element's icon (shells/cli/assets/elements, the Toolbox's icons), loaded once per app.
fn element_icon(ctx: &egui::Context, element: &str) -> Option<egui::TextureHandle> {
    let bytes: &[u8] = match element {
        "flame" => include_bytes!("../assets/elements/flame.png"),
        "aqua" => include_bytes!("../assets/elements/aqua.png"),
        "forest" => include_bytes!("../assets/elements/forest.png"),
        "light" => include_bytes!("../assets/elements/light.png"),
        "dark" => include_bytes!("../assets/elements/dark.png"),
        "void" => include_bytes!("../assets/elements/void.png"),
        _ => return None,
    };
    let id = egui::Id::unique(("element_icon", element));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    let t = ctx.load_texture(format!("element_{element}"), ci, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}

/// The window for this tool, where it was last dragged to.
pub fn viewport() -> egui::ViewportBuilder {
    let saved = load_saved();
    egui::ViewportBuilder::default()
        .with_title("Link Raid Automation")
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_inner_size(APP)
        .with_position(sane_pos(saved.app).unwrap_or((80.0, 80.0)))
}

/// The window/taskbar icon: the exe's icon.ico.
pub fn icon() -> egui::IconData {
    match image::load_from_memory(include_bytes!("../../../icon.ico")) {
        Ok(img) => {
            let img = img.to_rgba8();
            egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() }
        }
        Err(_) => egui::IconData::default(),
    }
}

//! The overlay (default mode on Windows): a small always-on-top window, styled like the Exedra
//! Toolbox (dark gray, gold accent, rounded), in two forms:
//! - the panel: settings (output file, levels only, speed), Start, and while running the status
//!   with Pause / Stop; when done, Open folder;
//! - the bubble: a round button with a spinner and the number of kioku read. Start shrinks the
//!   panel to it; click it to open the panel again. Both can be dragged anywhere.
//!
//! The game is captured with PrintWindow, so the overlay never shows up in what the reader sees.
//! It only has to stay out of the way of the clicks: around every click/scroll the window is made
//! mouse-transparent ([`Hooks::input`]).

use super::{Args, Hooks, Outcome};
use crys_kernel::crys;
use crys_kernel::platform::LogLevel;
use crys_kernel::reroll::{Effect, Target, EFFECTS};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, RichText, Sense, Stroke, Vec2, ViewportCommand,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// ------------------------------------------------------------------ colours (dmg-calc style.css)

const BG: Color32 = Color32::from_rgb(0x1f, 0x1f, 0x1f);
const PANEL: Color32 = Color32::from_rgb(28, 28, 28);
const TEXT: Color32 = Color32::from_rgb(0xf8, 0xee, 0xd7);
const MUTED: Color32 = Color32::from_rgb(0xc8, 0xb9, 0x9b);
const ACCENT: Color32 = Color32::from_rgb(0xf6, 0xd4, 0x85);
const ACCENT_STRONG: Color32 = Color32::from_rgb(0xd4, 0xa8, 0x5c);
const DANGER: Color32 = Color32::from_rgb(0xff, 0x9b, 0x8f);
const SUCCESS: Color32 = Color32::from_rgb(0x79, 0xd5, 0xaa);

fn gold(a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(246, 214, 130, (a * 255.0) as u8)
}
fn white(a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(255, 255, 255, (a * 255.0) as u8)
}

const PANEL_W: f32 = 330.0;
const BUBBLE: f32 = 64.0;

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
            .min_size(Vec2::new(0.0, 32.0)),
    )
}

fn small_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).size(13.0)).corner_radius(CornerRadius::same(12)))
}

// ------------------------------------------------------------------ run state shared with the reader thread

#[derive(Clone)]
enum Run {
    Idle,
    Running,
    Done { ok: bool, msg: String },
}

struct Shared {
    ctx: egui::Context,
    run: Mutex<Run>,
    status: Mutex<String>,
    kioku: AtomicUsize,
    stop: Mutex<Arc<AtomicBool>>,
    pause: Arc<AtomicBool>,
    update: Mutex<Option<crate::update::Update>>,
}

impl Hooks for Shared {
    fn status(&self, level: LogLevel, msg: &str) {
        if level != LogLevel::Debug {
            *self.status.lock().unwrap() = msg.to_string();
            self.ctx.request_repaint();
        }
    }

    fn progress(&self, kioku: usize) {
        self.kioku.store(kioku, Ordering::Relaxed);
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

// ------------------------------------------------------------------ settings remembered between starts

/// `crys_reader_settings.json` next to the result files.
#[derive(Default)]
struct Saved {
    pos: Option<(f32, f32)>,
    skip_crys: bool,
    speed: f32,
    /// the Reroll tab is open (else Read)
    reroll: bool,
    /// reroll targets: effect, min tier (9 = S, 10 = top value only)
    targets: Vec<(Option<Effect>, u8)>,
}

const SETTINGS: &str = "crys_reader_settings.json";

fn load_saved() -> Saved {
    let v: serde_json::Value = std::fs::read_to_string(SETTINGS).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let f = |k: &str| v.get(k).and_then(|x| x.as_f64()).map(|x| x as f32);
    let mut targets: Vec<(Option<Effect>, u8)> = v
        .get("reroll_targets")
        .and_then(|t| t.as_array())
        .map(|a| {
            a.iter()
                .map(|t| {
                    let e = t.get("effect").and_then(|x| x.as_str()).and_then(Effect::from_key);
                    let tier = t.get("min_tier").and_then(|x| x.as_u64()).unwrap_or(10).clamp(9, 10) as u8;
                    (e, tier)
                })
                .collect()
        })
        .unwrap_or_default();
    targets.resize(3, (None, 10));
    Saved {
        pos: f("x").zip(f("y")),
        skip_crys: v.get("skip_crys").and_then(|x| x.as_bool()).unwrap_or(false),
        speed: f("speed").unwrap_or(1.0),
        reroll: v.get("tool").and_then(|x| x.as_str()) == Some("reroll"),
        targets,
    }
}

fn store_saved(s: &Saved) {
    let targets: Vec<serde_json::Value> = s
        .targets
        .iter()
        .map(|(e, t)| serde_json::json!({"effect": e.map(|e| e.key()), "min_tier": t}))
        .collect();
    let mut v = serde_json::json!({
        "skip_crys": s.skip_crys,
        "speed": s.speed,
        "tool": if s.reroll { "reroll" } else { "read" },
        "reroll_targets": targets,
    });
    if let Some((x, y)) = s.pos {
        v["x"] = x.into();
        v["y"] = y.into();
    }
    let _ = std::fs::write(SETTINGS, v.to_string());
}

/// Open the crys panel on this tab next time (the link raid app's tabs switch to it).
pub fn set_tool(reroll: bool) {
    let mut s = load_saved();
    s.reroll = reroll;
    store_saved(&s);
}

// ------------------------------------------------------------------ the app

pub struct App {
    args: Args,
    /// The "Link Raid" button was clicked: the app swaps to the other tool.
    pub switch: bool,
    shared: Arc<Shared>,
    bubble: bool,
    /// Index into `files` to continue, `None` = new file.
    choice: Option<usize>,
    files: Vec<(PathBuf, usize)>,
    saved: Saved,
    remove: Option<Vec<(String, bool)>>,
    /// "Delete this file…" was clicked: asking before deleting the chosen file.
    delete_ask: bool,
    file: Option<PathBuf>,
    size: Vec2,
    error_shown: bool,
    /// Moved onto the game's top-left corner yet (first frame, once the scale is known).
    pub(crate) placed: bool,
}

fn list_files() -> Vec<(PathBuf, usize)> {
    super::crys_files().into_iter().map(|(_, p)| {
        let n = super::load_result_file(&p).len();
        (p, n)
    }).collect()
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
            status: Mutex::new(String::new()),
            kioku: AtomicUsize::new(0),
            stop: Mutex::new(Arc::new(AtomicBool::new(false))),
            pause: Arc::new(AtomicBool::new(false)),
            update: Mutex::new(None),
        });
        let s = shared.clone();
        std::thread::spawn(move || {
            if let Some(u) = crate::newer_version() {
                *s.update.lock().unwrap() = Some(u);
                s.ctx.request_repaint();
            }
        });
        let mut saved = load_saved();
        if saved.speed <= 0.0 {
            saved.speed = 1.0;
        }
        if args.sleep != 1.0 {
            saved.speed = args.sleep;
        }
        let files = list_files();
        App { args, switch: false, shared, bubble: false, choice: None, files, saved, remove: None, delete_ask: false, file: None, size: Vec2::ZERO, error_shown: false, placed: false }
    }

    fn run_state(&self) -> Run {
        self.shared.run.lock().unwrap().clone()
    }

    fn set_bubble(&mut self, ctx: &egui::Context, b: bool) {
        self.bubble = b;
        self.size = Vec2::ZERO; // re-measured next frame
        ctx.request_repaint();
    }

    fn start(&mut self, ctx: &egui::Context) {
        let file = match self.choice.and_then(|i| self.files.get(i)) {
            Some((p, _)) => p.clone(),
            None => super::new_result_name(),
        };
        let existing = super::load_result_file(&file);
        let mut a = self.args.clone();
        a.skip_crys = self.saved.skip_crys;
        a.sleep = self.saved.speed;
        let stop = Arc::new(AtomicBool::new(false));
        *self.shared.stop.lock().unwrap() = stop.clone();
        self.shared.pause.store(false, Ordering::Relaxed);
        self.shared.kioku.store(existing.len(), Ordering::Relaxed);
        *self.shared.status.lock().unwrap() = format!("Reading into {}...", short(&file));
        *self.shared.run.lock().unwrap() = Run::Running;
        self.file = Some(file.clone());
        self.remove = None;
        self.error_shown = false;
        super::watch_hotkey(&stop);
        let shared = self.shared.clone();
        let pause = shared.pause.clone();
        std::thread::Builder::new()
            .name("crys-reader".into())
            .stack_size(64 << 20)
            .spawn(move || {
                let hooks: Arc<dyn Hooks> = shared.clone();
                let r = super::read(&a, &file, existing, stop.clone(), pause, Some(hooks));
                stop.store(true, Ordering::Relaxed); // ends the hotkey watcher
                shared.input(false);
                let name = short(&file);
                *shared.run.lock().unwrap() = match r {
                    Ok(Outcome::Done(n)) => Run::Done { ok: true, msg: format!("Done! {n} kioku saved in {name}") },
                    Ok(Outcome::Stopped(n)) => Run::Done { ok: true, msg: format!("Stopped. {n} kioku saved in {name}") },
                    Err(e) => Run::Done { ok: false, msg: e },
                };
                shared.ctx.request_repaint();
            })
            .ok();
        self.set_bubble(ctx, true);
    }

    // ---------------------------------------------------------------- bubble

    fn bubble_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(BUBBLE), Sense::click_and_drag());
        let c = rect.center();
        let p = ui.painter().clone();
        p.circle_filled(c, BUBBLE / 2.0 - 2.0, PANEL);
        let hovered = resp.hovered();
        p.circle_stroke(c, BUBBLE / 2.0 - 3.0, Stroke::new(2.0, if hovered { ACCENT } else { gold(0.45) }));
        let run = self.run_state();
        let n = self.shared.kioku.load(Ordering::Relaxed);
        let paused = self.shared.pause.load(Ordering::Relaxed);
        match run {
            Run::Running if !paused => {
                let r = egui::Rect::from_center_size(c + Vec2::new(0.0, -8.0), Vec2::splat(18.0));
                ui.put(r, egui::Spinner::new().size(18.0).color(ACCENT));
            }
            _ => {
                let col = match run {
                    Run::Done { ok: false, .. } => DANGER,
                    Run::Done { ok: true, .. } => SUCCESS,
                    _ => ACCENT,
                };
                let dy = if matches!(run, Run::Idle) { 0.0 } else { -8.0 };
                let ic = c + Vec2::new(0.0, dy);
                match run {
                    Run::Idle => {
                        // play triangle
                        let pts = vec![ic + Vec2::new(-5.0, -8.0), ic + Vec2::new(8.0, 0.0), ic + Vec2::new(-5.0, 8.0)];
                        p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
                    }
                    Run::Running => {
                        // pause bars
                        for dx in [-4.0, 4.0] {
                            let r = egui::Rect::from_center_size(ic + Vec2::new(dx, 0.0), Vec2::new(4.0, 13.0));
                            p.rect_filled(r, CornerRadius::same(1), col);
                        }
                    }
                    Run::Done { ok: true, .. } => {
                        let pts = vec![ic + Vec2::new(-6.0, 0.0), ic + Vec2::new(-1.5, 5.0), ic + Vec2::new(7.0, -5.0)];
                        p.add(egui::Shape::line(pts, Stroke::new(2.5, col)));
                    }
                    Run::Done { ok: false, .. } => {
                        p.text(ic, Align2::CENTER_CENTER, "!", FontId::proportional(18.0), col);
                    }
                }
            }
        }
        if !matches!(run, Run::Idle) {
            p.text(c + Vec2::new(0.0, 13.0), Align2::CENTER_CENTER, n.to_string(), FontId::proportional(13.0), TEXT);
        }
        if resp.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if resp.clicked() {
            self.set_bubble(&ctx, false);
        }
        if matches!(run, Run::Running) && !paused {
            ctx.request_repaint_after(Duration::from_millis(50)); // spinner
        }
    }

    // ---------------------------------------------------------------- panel

    fn header(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            // the title is the drag handle
            let t = ui.add(
                egui::Label::new(RichText::new(if self.saved.reroll { "Crys Reroller" } else { "Crys Reader" }).color(ACCENT).strong().size(18.0))
                    .sense(Sense::click_and_drag()),
            );
            if t.drag_started() {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
            ui.label(RichText::new(crate::VERSION).color(MUTED).size(11.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let running = matches!(self.run_state(), Run::Running);
                if !running && small_button(ui, "×").on_hover_text("Close").clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                if small_button(ui, "—").on_hover_text("Shrink to a bubble").clicked() {
                    self.set_bubble(&ctx, true);
                }
            });
        });
        if let Some(u) = self.shared.update.lock().unwrap().clone() {
            crate::gui::update_banner(ui, &u);
        }
    }

    /// "Read" / "Reroll" tabs, then that tool's settings.
    fn setup_ui(&mut self, ui: &mut egui::Ui) {
        // the tools as tabs, as on the link raid app: its bot, and the two crys tools on this panel
        ui.horizontal(|ui| {
            if ui.selectable_label(false, "Autoplayer").on_hover_text("Plays link raid, farms crys and does your daily chores for you").clicked() {
                self.switch = true;
            }
            for (label, reroll) in [("Read crys", false), ("Reroll crys", true)] {
                if ui.selectable_label(self.saved.reroll == reroll, label).clicked() && self.saved.reroll != reroll {
                    self.saved.reroll = reroll;
                    store_saved(&self.saved);
                    self.size = Vec2::ZERO;
                }
            }
        });
        ui.add_space(2.0);
        if self.saved.reroll {
            self.reroll_setup_ui(ui);
        } else {
            self.read_setup_ui(ui);
        }
    }

    fn reroll_setup_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.label(
            RichText::new(
                "Open the crys's Boost Effect Roll in the game, then Start. It auto rolls for S boost effects and perm-locks \
                 each target it gets, rarest first (crit, then break effect, SPD, the others).",
            )
            .color(MUTED)
            .size(12.5),
        );
        section(ui, "Targets");
        let mut changed = false;
        for i in 0..3 {
            let (mut effect, mut tier) = self.saved.targets[i];
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(("reroll_target", i))
                    .width(150.0)
                    .selected_text(effect.map(|e| e.label()).unwrap_or("—"))
                    .show_ui(ui, |ui| {
                        changed |= ui.selectable_value(&mut effect, None, "—").clicked();
                        for e in EFFECTS {
                            changed |= ui.selectable_value(&mut effect, Some(e), e.label()).clicked();
                        }
                    });
                if let Some(e) = effect {
                    let top = value_of(e, 10);
                    let s_any = format!("{} or {}", value_of(e, 9).unwrap_or_default(), top.clone().unwrap_or_default());
                    // SPD has no tier 9: S is only +4
                    if e.describe(9).is_some() {
                        changed |= ui.selectable_value(&mut tier, 9, s_any).clicked();
                        changed |= ui.selectable_value(&mut tier, 10, top.unwrap_or_default()).clicked();
                    } else {
                        tier = 10;
                        ui.label(top.unwrap_or_default());
                    }
                }
            });
            self.saved.targets[i] = (effect, tier);
        }
        if changed {
            store_saved(&self.saved);
        }
        let targets = self.reroll_targets();
        ui.add_space(6.0);
        ui.vertical_centered_justified(|ui| {
            if ui.add_enabled(!targets.is_empty(), egui::Button::new(RichText::new("Start Crys Reroller").color(BG).strong()).fill(ACCENT)).clicked() {
                self.start_reroll(&ctx, targets);
            }
        });
        ui.label(
            RichText::new("Ctrl+Shift+Q to stop")
                .color(MUTED)
                .size(11.5),
        );
    }

    /// The targets picked, one per effect.
    fn reroll_targets(&self) -> Vec<Target> {
        let mut out: Vec<Target> = vec![];
        for (e, t) in &self.saved.targets {
            if let Some(e) = e {
                if !out.iter().any(|x| x.effect == *e) {
                    out.push(Target { effect: *e, min_tier: if e.describe(9).is_some() { *t } else { 10 } });
                }
            }
        }
        out
    }

    fn start_reroll(&mut self, ctx: &egui::Context, targets: Vec<Target>) {
        let mut a = self.args.clone();
        a.sleep = self.saved.speed;
        let stop = Arc::new(AtomicBool::new(false));
        *self.shared.stop.lock().unwrap() = stop.clone();
        self.shared.pause.store(false, Ordering::Relaxed);
        self.shared.kioku.store(0, Ordering::Relaxed);
        *self.shared.status.lock().unwrap() = "Rerolling...".into();
        *self.shared.run.lock().unwrap() = Run::Running;
        self.file = None;
        self.error_shown = false;
        super::watch_hotkey(&stop);
        let shared = self.shared.clone();
        let pause = shared.pause.clone();
        std::thread::Builder::new()
            .name("crys-reroller".into())
            .stack_size(64 << 20)
            .spawn(move || {
                let hooks: Arc<dyn Hooks> = shared.clone();
                let r = super::reroll(&a, targets, stop.clone(), pause, Some(hooks));
                stop.store(true, Ordering::Relaxed);
                shared.input(false);
                *shared.run.lock().unwrap() = match r {
                    Ok(Outcome::Done(_)) => Run::Done { ok: true, msg: "All targets hit!".into() },
                    Ok(Outcome::Stopped(_)) => Run::Done { ok: true, msg: "Stopped.".into() },
                    Err(e) => Run::Done { ok: false, msg: e },
                };
                shared.ctx.request_repaint();
            })
            .ok();
        self.set_bubble(ctx, true);
    }

    fn read_setup_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.label(RichText::new("Open any kioku's Crystalis tab in the game (crys sorted gold first, filters off for all kioku), then Start.").color(MUTED).size(12.5));
        ui.add_space(2.0);

        section(ui, "Output");
        let new_name = super::new_result_name();
        let before = self.choice;
        ui.radio_value(&mut self.choice, None, format!("New file ({})", short(&new_name)));
        for i in 0..self.files.len() {
            let (p, n) = &self.files[i];
            ui.radio_value(&mut self.choice, Some(i), format!("Continue {} ({n} kioku)", short(p)));
        }
        if self.choice != before {
            self.delete_ask = false;
            self.remove = None;
        }
        if let Some(i) = self.choice {
            if let Some((p, _)) = self.files.get(i).cloned() {
                self.remove_ui(ui, &p);
            }
        } else if small_button(ui, "Open folder").clicked() {
            // where the readings go
            std::fs::create_dir_all(super::EXPORT_DIR).ok();
            open_folder(Path::new(super::EXPORT_DIR));
        }

        section(ui, "Options");
        if ui.checkbox(&mut self.saved.skip_crys, "Only read levels (skip crys)").changed() {
            store_saved(&self.saved);
        }
        ui.horizontal(|ui| {
            ui.label("Speed");
            for (label, v) in [("Normal", 1.0), ("Slow", 1.5), ("Very slow", 2.0)] {
                if ui.selectable_label(self.saved.speed == v, label).clicked() {
                    self.saved.speed = v;
                    store_saved(&self.saved);
                }
            }
        });

        ui.add_space(6.0);
        ui.vertical_centered_justified(|ui| {
            if accent_button(ui, "Start Crys Reader").clicked() {
                self.start(&ctx);
            }
        });
        ui.label(RichText::new("Ctrl+Shift+Q stops a run too. Progress is saved after every kioku.").color(MUTED).size(11.5));
    }

    /// "Remove kioku…": drop some kioku from the file so continuing it reads them again.
    fn remove_ui(&mut self, ui: &mut egui::Ui, file: &Path) {
        match &mut self.remove {
            None => {
                if small_button(ui, "Send this file to the Toolbox").clicked() {
                    send_to_toolbox(file);
                }
                if small_button(ui, "Open folder").clicked() {
                    open_folder(file);
                }
                if small_button(ui, "Remove kioku (to read them again)…").clicked() {
                    let mut names: Vec<String> = super::load_result_file(file).keys().cloned().collect();
                    names.sort_by_key(|n| n.to_lowercase());
                    self.remove = Some(names.into_iter().map(|n| (n, false)).collect());
                    self.delete_ask = false;
                }
                if !self.delete_ask {
                    if small_button(ui, "Delete this file…").clicked() {
                        self.delete_ask = true;
                    }
                } else {
                    let n = super::load_result_file(file).len();
                    ui.label(RichText::new(format!("Delete {} and the {n} kioku in it for good?", short(file))).color(DANGER).size(12.0));
                    ui.horizontal(|ui| {
                        if small_button(ui, "Delete").clicked() {
                            let _ = std::fs::remove_file(file);
                            self.files = list_files();
                            self.choice = None;
                            self.delete_ask = false;
                        } else if small_button(ui, "Cancel").clicked() {
                            self.delete_ask = false;
                        }
                    });
                }
            }
            Some(_) => {
                let mut list = self.remove.take().unwrap_or_default();
                let mut keep = true;
                egui::Frame::new()
                    .fill(white(0.04))
                    .stroke(Stroke::new(1.0, gold(0.14)))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(170.0).show(ui, |ui| {
                            for (name, on) in list.iter_mut() {
                                ui.checkbox(on, name.as_str());
                            }
                        });
                        let n = list.iter().filter(|(_, on)| *on).count();
                        ui.horizontal(|ui| {
                            if ui.add_enabled(n > 0, egui::Button::new(format!("Remove {n}"))).clicked() {
                                let mut m = super::load_result_file(file);
                                for (g, _) in list.iter().filter(|(_, on)| *on) {
                                    m.remove(g);
                                }
                                let _ = std::fs::write(file, crys::result_to_json(&m));
                                keep = false;
                                self.files = list_files();
                            } else if small_button(ui, "Cancel").clicked() {
                                keep = false;
                            }
                        });
                    });
                if keep {
                    self.remove = Some(list);
                }
            }
        }
    }

    fn running_ui(&mut self, ui: &mut egui::Ui) {
        let paused = self.shared.pause.load(Ordering::Relaxed);
        ui.horizontal(|ui| {
            if !paused {
                ui.add(egui::Spinner::new().size(16.0).color(ACCENT));
            }
            let what = if self.saved.reroll { "Rerolling".to_string() } else { format!("{} kioku read", self.shared.kioku.load(Ordering::Relaxed)) };
            ui.label(RichText::new(what).color(ACCENT).strong());
        });
        let status = if paused { "Paused".to_string() } else { self.shared.status.lock().unwrap().clone() };
        ui.label(RichText::new(status).size(12.5));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if accent_button(ui, if paused { "Resume" } else { "Pause" }).clicked() {
                self.shared.pause.store(!paused, Ordering::Relaxed);
            }
            if small_button(ui, "Stop").clicked() {
                self.shared.stop.lock().unwrap().store(true, Ordering::Relaxed);
                self.shared.pause.store(false, Ordering::Relaxed);
                *self.shared.status.lock().unwrap() = "Stopping after this step...".into();
            }
        });
        if !paused {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
    }

    fn done_ui(&mut self, ui: &mut egui::Ui, ok: bool, msg: &str) {
        ui.label(RichText::new(msg).color(if ok { SUCCESS } else { DANGER }));
        if ok && self.file.is_some() {
            ui.label(RichText::new("Send to Toolbox opens the Toolbox with this reading; it shows what changed before saving anything.").color(MUTED).size(12.0));
        }
        ui.horizontal(|ui| {
            if let Some(f) = self.file.clone() {
                if f.exists() && accent_button(ui, "Send to Toolbox").on_hover_text("Opens the Toolbox with this reading, ready to import").clicked() {
                    send_to_toolbox(&f);
                }
                if f.exists() && small_button(ui, "Open folder").clicked() {
                    open_folder(&f);
                }
            }
            if small_button(ui, "OK").clicked() {
                *self.shared.run.lock().unwrap() = Run::Idle;
                self.files = list_files();
                // continue the same file by default next time
                self.choice = self.file.as_ref().and_then(|f| self.files.iter().position(|(p, _)| p == f));
                self.size = Vec2::ZERO;
            }
        });
    }

    fn panel_ui(&mut self, ui: &mut egui::Ui) {
        self.header(ui);
        ui.add_space(2.0);
        match self.run_state() {
            Run::Idle => self.setup_ui(ui),
            Run::Running => self.running_ui(ui),
            Run::Done { ok, msg } => self.done_ui(ui, ok, &msg),
        }
    }
}

fn short(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(title.to_uppercase()).color(ACCENT_STRONG).size(11.0).strong());
}

/// Open a web page in the default browser (eframe's own link opening is off in this build).
fn open_link(url: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// Top-left corner of the game's client area in physical screen pixels, if the game is open.
fn game_origin(target: &str) -> Option<(f32, f32)> {
    #[cfg(windows)]
    {
        let w = crate::window::GameWindow::find(target).ok()?;
        let (x, y, _, _) = w.client_rect().ok()?;
        Some((x as f32, y as f32))
    }
    #[cfg(not(windows))]
    {
        let _ = target;
        None
    }
}

/// "Send to Toolbox": open the Toolbox with the reading packed into the link
/// (`crys::toolbox_link`). The link can be ~50 KB, too long for a command line, so a tiny local
/// page that forwards to it is opened instead.
fn send_to_toolbox(f: &Path) {
    let Ok(json) = std::fs::read_to_string(f) else { return };
    let link = crys::toolbox_link(&json);
    let page = std::env::temp_dir().join("crys_reader_send_to_toolbox.html");
    let html = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Crys Reader</title>\
         <script>location.replace(\"{link}\")</script><a href=\"{link}\">Open the Exedra Toolbox</a>"
    );
    if std::fs::write(&page, html).is_ok() {
        open_link(&page.display().to_string());
    }
}

/// Explorer at `f`: a folder opens, a file opens its folder with the file selected.
fn open_folder(f: &Path) {
    // absolute, next to the exe: a relative path is read from Explorer's own folder
    let abs = std::fs::canonicalize(f).unwrap_or_else(|_| std::env::current_dir().unwrap_or_default().join(f));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let s = abs.display().to_string();
        let s = s.trim_start_matches(r"\\?\").to_string();
        // raw: Rust would quote the whole "/select,C:\exedra macros\..." when the path has a
        // space, Explorer doesn't understand that and opens Documents (2026-12-30)
        let arg = if abs.is_dir() { format!("\"{s}\"") } else { format!("/select,\"{s}\"") };
        let _ = std::process::Command::new("explorer").raw_arg(arg).spawn();
    }
    #[cfg(not(windows))]
    {
        let dir = if abs.is_dir() { abs.clone() } else { abs.parent().map(Path::to_path_buf).unwrap_or_default() };
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4] // transparent: only the rounded panel / round bubble are visible
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // a failed run opens the panel so the error is visible
        if self.bubble && matches!(self.run_state(), Run::Done { ok: false, .. }) && !self.error_shown {
            self.error_shown = true;
            self.set_bubble(&ctx, false);
        }
        // start on top of the game, in its top-left corner (falls back to the last position)
        if !self.placed {
            if let Some(ppp) = ctx.input(|i| i.viewport().native_pixels_per_point) {
                self.placed = true;
                if let Some((x, y)) = game_origin(&self.args.target) {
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
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    // the whole panel background is a drag handle (buttons etc. still get their clicks)
                    let bg = ui.scope_builder(egui::UiBuilder::new().sense(Sense::drag()), |ui| {
                        ui.set_width(PANEL_W - 28.0);
                        self.panel_ui(ui);
                    });
                    if bg.response.drag_started() {
                        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                    }
                })
                .response
                .rect
                .size()
        };
        // fit the window to what was drawn
        let want = Vec2::new(content.x.ceil(), content.y.ceil());
        if (want - self.size).length() > 1.0 {
            self.size = want;
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(want));
        }
        // remember where it was dragged
        if let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
            let pos = (r.min.x, r.min.y);
            if crate::gui::sane_pos(Some(pos)).is_some() && self.saved.pos != Some(pos) && !ctx.input(|i| i.pointer.any_down()) {
                self.saved.pos = Some(pos);
                store_saved(&self.saved);
            }
        }
    }
}

/// The window for this tool: a small always-on-top overlay, where it was last dragged to.
pub fn viewport() -> egui::ViewportBuilder {
    let saved = load_saved();
    egui::ViewportBuilder::default()
        .with_title("Crys Reader")
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_always_on_top()
        .with_inner_size([PANEL_W, 300.0])
        .with_position(crate::gui::sane_pos(saved.pos).unwrap_or((40.0, 40.0)))
}


/// An effect's value at a tier, short: "5%", "+4", "+420".
fn value_of(e: Effect, tier: u8) -> Option<String> {
    let t = e.tiers().find(|t| t.1 == tier)?;
    let v = if t.2.fract() == 0.0 { format!("{}", t.2 as i64) } else { format!("{}", t.2) };
    Some(match e {
        Effect::MaxHp | Effect::Atk | Effect::Def | Effect::Spd => format!("+{v}"),
        _ => format!("{v}%"),
    })
}

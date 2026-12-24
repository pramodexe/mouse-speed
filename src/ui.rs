//! One window, one ruler: drag the marker and the mouse speed follows.

use crate::{
    boost::{self, Boost},
    kwin::{self, Kwin, Mouse},
};
use eframe::egui::{
    self, Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use std::{
    process::Child,
    process::Command,
    time::{Duration, Instant},
};

const BACKGROUND: Color32 = Color32::from_rgb(0x1d, 0x24, 0x29);
const INK: Color32 = Color32::from_rgb(0xe8, 0xec, 0xee);
const QUIET: Color32 = Color32::from_rgb(0x9a, 0xa8, 0xb0);
const FAINT: Color32 = Color32::from_rgb(0x4a, 0x57, 0x5f);
const MARKER: Color32 = Color32::from_rgb(0xf4, 0xc2, 0x0d);

const MIN: f64 = 0.4;
const KDE_MAX: f64 = 2.0;
const RULER_MAX: f64 = KDE_MAX * boost::FACTOR as f64;
/// KWin writes its own value shortly after a change; ours must come later.
const SAVE_DELAY: Duration = Duration::from_millis(1500);

struct Selected {
    mouse: Mouse,
    boost: Boost,
    speed: f64,
    save_at: Option<Instant>,
}

impl Selected {
    fn max(&self) -> f64 {
        KDE_MAX * self.boost.factor()
    }

    /// The multiplier starts at the next login, so save a value that keeps the
    /// speed the same then.
    fn save_if_due(&mut self, force: bool) {
        let Some(at) = self.save_at else { return };
        let wait = at.saturating_duration_since(Instant::now());
        if !force && !wait.is_zero() {
            return;
        }
        std::thread::sleep(wait);
        self.save_at = None;
        if let Err(error) = kwin::save_for_login(&self.mouse, self.speed / f64::from(boost::FACTOR)) {
            eprintln!("mouse-speed: kwriteconfig6: {error}");
        }
    }
}

pub struct App {
    kwin: Option<Kwin>,
    kwin_start: u64,
    mice: Vec<Mouse>,
    selected: Option<Selected>,
    scanned: Option<Instant>,
    helper: Option<Child>,
    error: Option<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        cc.egui_ctx.all_styles_mut(|style| {
            style.visuals.panel_fill = BACKGROUND;
            style.visuals.override_text_color = Some(INK);
        });
        let (kwin, error) = match Kwin::connect() {
            Ok(kwin) => (Some(kwin), None),
            Err(error) => (None, Some(error.to_string())),
        };
        Self {
            kwin,
            kwin_start: kwin::start_time(),
            mice: Vec::new(),
            selected: None,
            scanned: None,
            helper: None,
            error,
        }
    }

    fn select(&mut self, mouse: Mouse) {
        if let Some(old) = &mut self.selected {
            old.save_if_due(true);
        }
        let Some(kwin) = &self.kwin else { return };
        let key = boost::key(mouse.vendor, mouse.product);
        let boost = boost::state(&key, self.kwin_start);
        match kwin.speed(&mouse) {
            Ok(speed) => {
                let speed = speed * boost.factor();
                self.selected = Some(Selected { mouse, boost, speed, save_at: None });
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn scan(&mut self) {
        if self.scanned.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        self.scanned = Some(Instant::now());
        let Some(kwin) = &self.kwin else { return };
        match kwin.mice() {
            Ok(mice) => self.mice = mice,
            Err(error) => {
                self.error = Some(format!("KDE did not answer: {error}"));
                return;
            }
        }
        let current = self.selected.as_ref().map(|s| &s.mouse);
        if current.is_none_or(|m| !self.mice.contains(m)) {
            match self.mice.first().cloned() {
                Some(mouse) => self.select(mouse),
                None => {
                    if let Some(old) = &mut self.selected {
                        old.save_if_due(true);
                    }
                    self.selected = None;
                }
            }
        }
    }

    fn set_speed(&mut self, speed: f64) {
        let (Some(kwin), Some(s)) = (&self.kwin, &mut self.selected) else { return };
        let speed = (speed.clamp(MIN, s.max()) * 10.0).round() / 10.0;
        if speed == s.speed {
            return;
        }
        match kwin.set_speed(&s.mouse, speed / s.boost.factor()) {
            Ok(()) => {
                s.speed = speed;
                self.error = None;
                if s.boost == Boost::NextLogin {
                    s.save_at = Some(Instant::now() + SAVE_DELAY);
                }
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn request_unlock(&mut self) {
        let Some(s) = &self.selected else { return };
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(error) => return self.error = Some(error.to_string()),
        };
        let result = Command::new("pkexec")
            .arg(exe)
            .arg("--unlock")
            .arg(boost::key(s.mouse.vendor, s.mouse.product))
            .spawn();
        match result {
            Ok(child) => self.helper = Some(child),
            Err(error) => self.error = Some(format!("pkexec: {error}")),
        }
    }

    fn check_helper(&mut self) {
        let Some(child) = &mut self.helper else { return };
        let status = match child.try_wait() {
            Ok(None) => return,
            Ok(Some(status)) => status,
            Err(error) => {
                self.helper = None;
                self.error = Some(error.to_string());
                return;
            }
        };
        self.helper = None;
        if !status.success() {
            self.error = Some("Nothing changed: the password step was cancelled or failed.".into());
            return;
        }
        self.error = None;
        if let Some(s) = &mut self.selected {
            let key = boost::key(s.mouse.vendor, s.mouse.product);
            s.boost = boost::state(&key, self.kwin_start);
            s.save_at = Some(Instant::now());
        }
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let Some(s) = &self.selected else { return };
        let current = s.mouse.clone();
        if self.mice.len() < 2 {
            ui.label(egui::RichText::new(&current.name).size(14.0).color(QUIET));
            return;
        }
        let mut choice = current.clone();
        egui::ComboBox::from_id_salt("mouse")
            .selected_text(&current.name)
            .width(320.0)
            .show_ui(ui, |ui| {
                for mouse in &self.mice {
                    ui.selectable_value(&mut choice, mouse.clone(), &mouse.name);
                }
            });
        if choice != current {
            self.select(choice);
        }
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        if let Some(error) = &self.error {
            ui.label(egui::RichText::new(error).color(MARKER));
            return;
        }
        let Some(s) = &self.selected else { return };
        if self.helper.is_some() {
            ui.label(egui::RichText::new("Waiting for your password.").color(QUIET));
            return;
        }
        match s.boost {
            Boost::Live => {}
            Boost::NextLogin => {
                ui.label(egui::RichText::new("Up to 8x after your next login.").color(QUIET));
            }
            Boost::Locked => {
                let unlock = ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("KDE stops at 2x.").color(QUIET));
                    ui.button("Unlock 8x").clicked()
                });
                if unlock.inner {
                    self.request_unlock();
                }
            }
        }
    }
}

/// Draws the ruler and returns the speed the user picked, if any.
fn ruler(ui: &mut egui::Ui, speed: f64, max: f64) -> Option<f64> {
    let size = Vec2::new(ui.available_width(), 84.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let (left, right) = (rect.left() + 12.0, rect.right() - 12.0);
    let x_of = |v: f64| left + (right - left) * (v / RULER_MAX) as f32;
    let base = rect.top() + 56.0;
    let painter = ui.painter();

    for tenth in 0..=(RULER_MAX * 10.0) as u32 {
        let value = f64::from(tenth) / 10.0;
        let height = match tenth {
            t if t % 10 == 0 => 30.0,
            t if t % 5 == 0 => 20.0,
            _ => 11.0,
        };
        let color = if value > max || value < MIN {
            FAINT
        } else if value <= speed {
            MARKER
        } else {
            QUIET
        };
        let x = x_of(value);
        painter.line_segment([Pos2::new(x, base - height), Pos2::new(x, base)], Stroke::new(1.5, color));
        if tenth % 10 == 0 {
            let color = if value > max { FAINT } else { QUIET };
            let font = FontId::proportional(14.0);
            painter.text(Pos2::new(x, base + 8.0), Align2::CENTER_TOP, tenth / 10, font, color);
        }
    }

    let x = x_of(speed);
    let width = if response.hovered() || response.dragged() { 5.0 } else { 4.0 };
    let marker = Rect::from_min_max(
        Pos2::new(x - width / 2.0, rect.top() + 6.0),
        Pos2::new(x + width / 2.0, base + 4.0),
    );
    painter.rect_filled(marker, 2.0, INK);
    if response.has_focus() {
        painter.rect_stroke(marker.expand(4.0), 4.0, Stroke::new(1.5, MARKER), StrokeKind::Outside);
    }
    response.widget_info(|| egui::WidgetInfo::slider(true, speed, "Mouse speed"));

    if response.is_pointer_button_down_on() || response.clicked() {
        let pointer = response.interact_pointer_pos()?;
        return Some(f64::from((pointer.x - left) / (right - left)) * RULER_MAX);
    }
    if response.has_focus() {
        ui.memory_mut(|m| {
            let arrows = egui::EventFilter { horizontal_arrows: true, ..Default::default() };
            m.set_focus_lock_filter(response.id, arrows);
        });
        let steps = ui.input(|i| {
            i.num_presses(Key::ArrowRight) as f64 - i.num_presses(Key::ArrowLeft) as f64
        });
        return (steps != 0.0).then_some(speed + steps / 10.0);
    }
    None
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.check_helper();
        self.scan();
        if let Some(s) = &mut self.selected {
            s.save_if_due(false);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BACKGROUND).inner_margin(24))
            .show(ui, |ui| {
                self.header(ui);
                if let Some((speed, max)) = self.selected.as_ref().map(|s| (s.speed, s.max())) {
                    ui.label(egui::RichText::new(format!("{speed:.1}x")).size(64.0));
                    if let Some(speed) = ruler(ui, speed, max) {
                        self.set_speed(speed);
                    }
                } else if self.error.is_none() {
                    ui.label(egui::RichText::new("No mouse found").size(32.0));
                    ui.label(egui::RichText::new("Plug one in. It shows up here by itself.").color(QUIET));
                }
                ui.add_space(12.0);
                self.footer(ui);
            });
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(s) = &mut self.selected {
            s.save_if_due(true);
        }
    }
}

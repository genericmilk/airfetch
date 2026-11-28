//! First-run setup in three steps: welcome (the download engine installs in
//! the background), pick a browser, and a short "how to".
//!
//! Also home to the browser picker that Settings reuses.

use egui::{Align, Color32, CursorIcon, FontId, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use super::theme::{Palette, bold, semibold_size};
use super::view::View;
use super::widgets::{BtnKind, group, pill_button, pretty_path, progress_bar, spinner, switch};
use super::{App, OnboardingPhase, icons};
use crate::core::args::browser_label;
use crate::core::browsers;
use crate::core::cookies::{self, AccessStatus};
use crate::core::model::{CustomBrowser, UpgradeStatus};
use crate::core::platform;

/// Browsers the user can pick, in the order shown under "Other browsers".
pub const SELECTABLE_BROWSERS: [&str; 11] =
    ["safari", "chrome", "chromeCanary", "arc", "dia", "firefox", "edge", "brave", "vivaldi", "opera", "chromium"];

const CARD_W: f32 = 560.0;
const CARD_H: f32 = 540.0;

fn this_computer() -> &'static str {
    if crate::core::platform() == "darwin" { "On this Mac" } else { "On this computer" }
}

pub fn paste_shortcut() -> &'static str {
    if crate::core::platform() == "darwin" { "⌘V" } else { "Ctrl+V" }
}

impl App {
    pub fn detected_browsers(&mut self) -> &[browsers::InstalledBrowser] {
        self.ui.detected_browsers.get_or_insert_with(browsers::detect)
    }

    pub fn onboarding_sheet(&mut self, ctx: &egui::Context, p: &Palette, view: &View) {
        if view.prefs.onboarding_completed {
            self.ui.onboarding_initialised = false;
            self.ui.install_kicked = false;
            return;
        }
        if !self.ui.onboarding_initialised {
            self.ui.onboarding_initialised = true;
            // Pre-select the browser used most recently, else the saved one.
            let detected = self.detected_browsers().first().map(|b| b.id.clone());
            if self.ui.onboarding_selection.is_none() {
                self.ui.onboarding_selection = detected.or_else(|| Some("none".into()));
            }
        }
        // Install the engine as soon as setup shows; it's usually ready by the
        // time the welcome screen has been read.
        if !view.ytdlp_managed_installed && view.upgrade.status == UpgradeStatus::Idle && !self.ui.install_kicked {
            self.ui.install_kicked = true;
            self.push(|a| {
                a.core.lock().install_or_upgrade();
            });
        }
        let screen = ctx.content_rect();
        let size = vec2(CARD_W.min(screen.width() - 32.0), CARD_H.min(screen.height() - 32.0));
        let frame =
            egui::Frame::new().fill(p.bg2).corner_radius(18.0).stroke(Stroke::new(1.0, p.border_strong)).shadow(egui::Shadow {
                offset: [0, 18],
                blur: 50,
                spread: 0,
                color: Color32::from_black_alpha(if p.dark { 140 } else { 40 }),
            });
        egui::Modal::new(egui::Id::unique("onboarding")).backdrop_color(p.scrim).frame(frame).show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_height(size.y);
            ui.spacing_mut().item_spacing.y = 0.0;
            let body_h = size.y - 68.0;
            ui.allocate_ui_with_layout(vec2(size.x, body_h), Layout::top_down(Align::Center), |ui| {
                ui.set_min_height(body_h);
                ui.add_space(20.0);
                step_dots(ui, p, self.ui.onboarding_phase);
                match self.ui.onboarding_phase {
                    OnboardingPhase::Welcome => self.welcome_step(ui, p, view),
                    OnboardingPhase::Browser => self.browser_step(ui, p, view),
                    OnboardingPhase::Done => self.done_step(ui, p, view),
                }
            });
            self.onboarding_footer(ui, p, view);
        });
    }

    fn welcome_step(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        ui.add_space((ui.available_height() - 300.0).max(56.0) / 2.0);
        ui.add(egui::Image::new(icons::app_icon()).fit_to_exact_size(Vec2::splat(96.0)).corner_radius(22.0));
        ui.add_space(18.0);
        ui.label(RichText::new("Welcome to Airfetch").font(FontId::new(26.0, bold())).color(p.text));
        ui.add_space(10.0);
        narrow_text(
            ui,
            p,
            "Save videos and music from YouTube and thousands of other sites. Copy a link, paste it into Airfetch, and it lands on your computer.",
            420.0,
        );
        ui.add_space(36.0);
        // Engine status, in plain words.
        let up = &view.upgrade;
        let ready = view.ytdlp_managed_installed && up.status != UpgradeStatus::Running;
        if ready {
            ui.horizontal(|ui| {
                centre_row(ui, 112.0);
                icons::show_stroke(ui, "check", 18.0, p.green, 2.6);
                ui.label(RichText::new("Ready to go").font(semibold_size(13.0)).color(p.text));
            });
        } else if up.status == UpgradeStatus::Failed {
            ui.label(RichText::new("Airfetch couldn't finish setting up.").font(semibold_size(13.0)).color(p.text));
            ui.add_space(4.0);
            narrow_text(ui, p, "Check your internet connection, then try again.", 380.0);
            ui.add_space(10.0);
            if pill_button(ui, p, Some("retry"), "Try again", BtnKind::Normal, true, 30.0).clicked() {
                self.ui.install_kicked = false;
                self.push(|a| a.core.lock().reset_upgrade_state());
            }
        } else {
            ui.horizontal(|ui| {
                centre_row(ui, 190.0);
                spinner(ui, p);
                ui.label(RichText::new("Getting Airfetch ready…").size(13.0).color(p.text_dim));
            });
            if up.status == UpgradeStatus::Running && up.progress > 0.0 {
                ui.add_space(10.0);
                progress_bar(ui, p, up.progress as f32, 240.0);
            }
            ui.ctx().request_repaint();
        }
    }

    fn browser_step(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        ui.add_space(26.0);
        ui.label(RichText::new("Which browser do you use?").font(FontId::new(22.0, bold())).color(p.text));
        ui.add_space(8.0);
        narrow_text(
            ui,
            p,
            "Some videos only play when you're signed in. Choose the browser where you watch them so Airfetch can download them too.",
            440.0,
        );
        ui.add_space(18.0);
        let avail = ui.available_height() - 12.0;
        egui::Frame::new().inner_margin(egui::Margin::symmetric(32, 0)).show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(avail).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let selected = self.ui.onboarding_selection.clone();
                if let Some(id) = browser_picker(self, ui, p, selected.as_deref(), view, PickerUse::Onboarding) {
                    self.ui.onboarding_selection = Some(id);
                }
                if self.ui.onboarding_selection.as_deref() == Some("safari") {
                    let path = self.ui.onboarding_custom_path.clone();
                    safari_access(self, ui, p, &path);
                }
            });
        });
    }

    fn done_step(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        ui.add_space(26.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(60.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 30.0, p.green.gamma_multiply(0.18));
        icons::paint_stroke(ui, "check", rect.shrink(16.0), p.green, 2.8);
        ui.add_space(12.0);
        ui.label(RichText::new("You're all set").font(FontId::new(24.0, bold())).color(p.text));
        ui.add_space(6.0);
        narrow_text(ui, p, "Here's how to save something:", 420.0);
        ui.add_space(16.0);
        let folder = view.active_project().map(|p| pretty_path(&p.output_directory)).unwrap_or_default();
        egui::Frame::new().inner_margin(egui::Margin::symmetric(44, 0)).show(ui, |ui| {
            group(ui, p, |ui, g| {
                let steps = [
                    ("1", "Copy a link".to_string(), "From YouTube, Vimeo, SoundCloud, TikTok and many more.".to_string()),
                    (
                        "2",
                        format!("Press {} in Airfetch", paste_shortcut()),
                        "Or click Paste Link at the top of the window.".to_string(),
                    ),
                    ("3", "Find it in your folder".to_string(), format!("Downloads are saved to {folder}")),
                ];
                for (n, title, caption) in steps {
                    g.full(ui, |ui| how_to_step(ui, p, n, &title, &caption));
                }
                let notify = view.prefs.notify_on_complete;
                g.row(ui, "Tell me when a download finishes", None, |ui| {
                    if let Some(v) = switch(ui, p, notify, "Tell me when a download finishes") {
                        self.push(move |a| a.core.lock().update_prefs(|pr| pr.notify_on_complete = v));
                    }
                });
            });
        });
    }

    fn onboarding_footer(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        let r = ui.available_rect_before_wrap();
        ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, p.border));
        let phase = self.ui.onboarding_phase;
        egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 16)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if phase != OnboardingPhase::Welcome && pill_button(ui, p, None, "Back", BtnKind::Normal, true, 34.0).clicked() {
                    self.ui.onboarding_phase =
                        if phase == OnboardingPhase::Done { OnboardingPhase::Browser } else { OnboardingPhase::Welcome };
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| match phase {
                    OnboardingPhase::Welcome => {
                        let ready = view.ytdlp_managed_installed && view.upgrade.status != UpgradeStatus::Running;
                        if pill_button(ui, p, None, "Get Started", BtnKind::Primary, ready, 34.0).clicked() {
                            self.ui.onboarding_phase = OnboardingPhase::Browser;
                        }
                    }
                    OnboardingPhase::Browser => {
                        let can = self.ui.onboarding_selection.is_some();
                        if pill_button(ui, p, None, "Continue", BtnKind::Primary, can, 34.0).clicked() {
                            self.ui.onboarding_phase = OnboardingPhase::Done;
                        }
                    }
                    OnboardingPhase::Done => {
                        if pill_button(ui, p, None, "Start Downloading", BtnKind::Primary, true, 34.0).clicked() {
                            let sel = self.ui.onboarding_selection.clone().unwrap_or_else(|| "none".into());
                            let profile = self.ui.onboarding_custom_path.clone();
                            self.push(move |a| {
                                a.core.lock().update_prefs(|pr| {
                                    pr.cookies_browser = sel;
                                    pr.cookies_profile = profile;
                                    pr.onboarding_completed = true;
                                });
                            });
                        }
                    }
                });
            });
        });
    }
}

/// Indent a horizontal row so `content_w` worth of widgets sits centred.
fn centre_row(ui: &mut Ui, content_w: f32) {
    ui.add_space(((ui.available_width() - content_w) / 2.0).max(0.0));
}

fn narrow_text(ui: &mut Ui, p: &Palette, text: &str, width: f32) {
    let w = width.min(ui.available_width() - 32.0);
    ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::top_down(Align::Center), |ui| {
        ui.set_max_width(w);
        ui.add(egui::Label::new(RichText::new(text).size(13.5).color(p.text_dim)).halign(Align::Center));
    });
}

fn step_dots(ui: &mut Ui, p: &Palette, phase: OnboardingPhase) {
    let idx = match phase {
        OnboardingPhase::Welcome => 0,
        OnboardingPhase::Browser => 1,
        OnboardingPhase::Done => 2,
    };
    let (rect, _) = ui.allocate_exact_size(vec2(52.0, 8.0), Sense::hover());
    let mut x = rect.left();
    for i in 0..3 {
        let w = if i == idx { 24.0 } else { 8.0 };
        let r = Rect::from_min_size(pos2(x, rect.top()), vec2(w, 8.0));
        ui.painter().rect_filled(r, 4.0, if i == idx { p.accent } else { p.border_strong });
        x += w + 6.0;
    }
}

fn how_to_step(ui: &mut Ui, p: &Palette, n: &str, title: &str, caption: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 12.0, p.accent.gamma_multiply(0.16));
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, n, semibold_size(12.0), p.accent);
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(title).font(semibold_size(13.0)).color(p.text));
            ui.label(RichText::new(caption).size(11.5).color(p.text_dim));
        });
    });
}

/// What a browser row shows on its left.
enum RowIcon {
    Image(egui::ImageSource<'static>),
    Glyph(&'static str),
}

/// One selectable browser row: icon, name, caption, radio on the right, and
/// optionally a remove button. Returns (selected, remove clicked).
fn browser_row(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    icon: RowIcon,
    caption: &str,
    selected: bool,
    removable: bool,
) -> (bool, bool) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, label));
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let fill = if selected {
        p.accent.gamma_multiply(0.12)
    } else if resp.hovered() {
        p.subtle_hover
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if selected { Stroke::new(1.5, p.accent) } else { Stroke::new(1.0, p.border) };
    ui.painter().rect(rect, 10.0, fill, stroke, StrokeKind::Inside);
    let icon_rect = Rect::from_min_size(pos2(rect.left() + 12.0, rect.center().y - 14.0), Vec2::splat(28.0));
    match icon {
        RowIcon::Image(src) => egui::Image::new(src).paint_at(ui, icon_rect),
        RowIcon::Glyph(g) => {
            ui.painter().circle_filled(icon_rect.center(), 14.0, p.bg3);
            icons::paint(ui, g, icon_rect.shrink(7.0), p.text_dim);
        }
    }
    let tx = icon_rect.right() + 12.0;
    let name = ui.painter().layout_no_wrap(label.to_string(), semibold_size(13.0), p.text);
    let cap = ui.painter().layout_no_wrap(caption.to_string(), FontId::proportional(11.5), p.text_dim);
    let block = name.size().y + 2.0 + cap.size().y;
    let top = rect.center().y - block / 2.0;
    let nh = name.size().y;
    ui.painter().galley(pos2(tx, top), name, p.text);
    ui.painter().galley(pos2(tx, top + nh + 2.0), cap, p.text_dim);
    let c = pos2(rect.right() - 22.0, rect.center().y);
    if selected {
        ui.painter().circle_filled(c, 9.0, p.accent);
        icons::paint_stroke(ui, "check", Rect::from_center_size(c, Vec2::splat(12.0)), Color32::WHITE, 3.2);
    } else {
        ui.painter().circle_stroke(c, 8.5, Stroke::new(1.5, p.border_strong));
    }
    let mut removed = false;
    if removable {
        let r = Rect::from_center_size(pos2(rect.right() - 56.0, rect.center().y), vec2(26.0, 24.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
        let o = super::widgets::IconBtn { small: true, plain: true, ..Default::default() };
        removed = super::widgets::icon_btn(&mut child, p, "x", &format!("Remove {label}"), o).clicked();
    }
    (resp.clicked() && !removed, removed)
}

/// Where the picker is shown: settings apply a choice at once, setup keeps
/// it until the last step.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PickerUse {
    Onboarding,
    Settings,
}

/// Installed browsers (most recently used first), browsers the user added
/// or Airfetch found in Applications, "Add another browser…", and "Don't use
/// a browser". Returns the id picked this frame.
pub fn browser_picker(
    app: &mut App,
    ui: &mut Ui,
    p: &Palette,
    selected: Option<&str>,
    view: &View,
    usage: PickerUse,
) -> Option<String> {
    let detected: Vec<browsers::InstalledBrowser> =
        app.detected_browsers().iter().filter(|b| SELECTABLE_BROWSERS.contains(&b.id.as_str())).cloned().collect();
    let saved = view.prefs.custom_browsers.clone();
    let discovered: Vec<CustomBrowser> = app
        .ui
        .discovered_browsers
        .get_or_insert_with(|| browsers::discover_custom(&saved))
        .iter()
        .filter(|d| !saved.iter().any(|s| s.id == d.id || s.app_path == d.app_path))
        .cloned()
        .collect();
    let mut picked = None;
    ui.spacing_mut().item_spacing.y = 6.0;
    ui.label(RichText::new(this_computer()).font(semibold_size(11.5)).color(p.text_dim));
    for (i, b) in detected.iter().enumerate() {
        let caption = if i == 0 && b.has_profile {
            "Used most recently"
        } else if b.has_profile {
            "Installed and set up"
        } else {
            "Installed"
        };
        let icon = icons::browser(&b.id).map(RowIcon::Image).unwrap_or(RowIcon::Glyph("globe"));
        if browser_row(ui, p, browser_label(&b.id), icon, caption, selected == Some(b.id.as_str()), false).0 {
            picked = Some(b.id.clone());
        }
    }
    for (cb, added) in saved.iter().map(|c| (c, true)).chain(discovered.iter().map(|c| (c, false))) {
        let icon = custom_icon(app, cb);
        let caption = if added { "Added by you" } else { "Installed" };
        let (sel, remove) = browser_row(ui, p, &cb.name, icon, caption, selected == Some(cb.id.as_str()), added);
        if sel {
            picked = Some(cb.id.clone());
            if !added {
                // Remember a browser found on disk once it's chosen.
                let cb = cb.clone();
                app.push(move |a| a.core.lock().update_prefs(|pr| pr.custom_browsers.push(cb)));
            }
        }
        if remove {
            let id = cb.id.clone();
            if usage == PickerUse::Onboarding && selected == Some(cb.id.as_str()) {
                app.ui.onboarding_selection = Some("none".into());
            }
            app.push(move |a| {
                a.core.lock().update_prefs(|pr| {
                    pr.custom_browsers.retain(|b| b.id != id);
                    if pr.cookies_browser == id {
                        pr.cookies_browser = "none".into();
                    }
                });
                a.ui.discovered_browsers = None;
            });
        }
    }
    if browser_row(
        ui,
        p,
        "Don't use a browser",
        RowIcon::Glyph("x"),
        "Public videos will still download",
        selected == Some("none"),
        false,
    )
    .0
    {
        picked = Some("none".into());
    }
    ui.add_space(2.0);
    let resp = ui.add(egui::Button::new(RichText::new("Add another browser…").color(p.accent).size(12.5)).frame(false));
    if resp.on_hover_text("Pick any Chromium or Firefox based browser app").on_hover_cursor(CursorIcon::PointingHand).clicked() {
        app.push(move |a| add_custom_browser(a, usage));
    }
    if let Some(err) = &app.ui.add_browser_error {
        ui.label(RichText::new(err).size(12.0).color(p.orange));
    }
    picked
}

/// "Add another browser…": pick the app, work out where it keeps its
/// sign-ins, remember it and select it.
fn add_custom_browser(a: &mut super::Act<'_>, usage: PickerUse) {
    let Some(app) = platform::choose_app() else { return };
    match browsers::inspect_app(std::path::Path::new(&app)) {
        Ok(cb) => {
            a.ui.add_browser_error = None;
            let id = cb.id.clone();
            a.ui.onboarding_selection = Some(id.clone());
            a.core.lock().update_prefs(|pr| {
                pr.custom_browsers.retain(|b| b.id != cb.id);
                pr.custom_browsers.push(cb);
                if usage == PickerUse::Settings {
                    pr.cookies_browser = id;
                    pr.cookies_profile.clear();
                }
            });
        }
        Err(e) => a.ui.add_browser_error = Some(e),
    }
}

/// The app's own icon (macOS), cached; a globe otherwise.
fn custom_icon(app: &mut App, cb: &CustomBrowser) -> RowIcon {
    let bytes = app
        .ui
        .custom_icons
        .entry(cb.app_path.clone())
        .or_insert_with(|| browsers::app_icon_png(std::path::Path::new(&cb.app_path)).map(Into::into))
        .clone();
    match bytes {
        Some(b) => RowIcon::Image(egui::ImageSource::Bytes {
            uri: format!("bytes://custom-browser/{}.png", cb.id).into(),
            bytes: egui::load::Bytes::Shared(b),
        }),
        None => RowIcon::Glyph("globe"),
    }
}

/// Explains why Safari's sign-in can't be used yet (Full Disk Access),
/// re-checked when the path changes and when the window regains focus.
pub fn safari_access(app: &mut App, ui: &mut Ui, p: &Palette, profile: &str) {
    let focused = ui.input(|i| i.focused);
    let regained = focused && !app.ui.was_focused;
    let stale = app.ui.safari.as_ref().is_none_or(|(prof, _)| prof != profile);
    if stale || regained || app.ui.safari_recheck {
        app.ui.safari = Some((profile.to_string(), cookies::safari_cookie_access(profile)));
        app.ui.safari_recheck = false;
    }
    let Some((_, access)) = app.ui.safari.clone() else { return };
    if access.status == AccessStatus::Ready {
        return;
    }
    ui.add_space(6.0);
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(255, 159, 10, 30))
        .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 159, 10, 70)))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                icons::show(ui, "warn", 16.0, p.orange);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let title = if access.status == AccessStatus::Denied {
                        "Airfetch needs permission to use Safari's sign-in"
                    } else {
                        "Safari's sign-in isn't available"
                    };
                    ui.label(RichText::new(title).font(semibold_size(13.0)).color(p.text));
                    ui.label(
                        RichText::new(format!("{} Public videos can still download.", access.message))
                            .size(12.0)
                            .color(p.text_dim),
                    );
                    ui.horizontal(|ui| {
                        if access.status == AccessStatus::Denied
                            && pill_button(ui, p, None, "Open System Settings…", BtnKind::Normal, true, 28.0).clicked()
                        {
                            platform::open_full_disk_access();
                        }
                        if pill_button(ui, p, None, "Check again", BtnKind::Normal, true, 28.0).clicked() {
                            app.ui.safari_recheck = true;
                        }
                    });
                });
            });
        });
}

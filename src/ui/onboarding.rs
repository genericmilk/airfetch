//! First-run sheet: install the Downloader Engine, then pick a browser.

use egui::{Align, Color32, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};

use super::settings::SELECTABLE_BROWSERS;
use super::theme::{Palette, bold, semibold_size};
use super::view::View;
use super::widgets::{BtnKind, button, progress_bar, spinner};
use super::{App, OnboardingPhase, icons};
use crate::core::args::browser_label;
use crate::core::cookies::{self, AccessStatus};
use crate::core::model::UpgradeStatus;
use crate::core::platform;

const MIN_CARD_H: f32 = 460.0;
const FOOTER_H: f32 = 62.0;

impl App {
    pub fn onboarding_sheet(&mut self, ctx: &egui::Context, p: &Palette, view: &View) {
        let visible = !view.prefs.onboarding_completed;
        if !visible {
            self.ui.onboarding_initialised = false;
            self.ui.install_kicked = false;
            return;
        }
        if !self.ui.onboarding_initialised {
            self.ui.onboarding_initialised = true;
            self.ui.onboarding_phase =
                if view.ytdlp_managed_installed { OnboardingPhase::Browser } else { OnboardingPhase::Install };
            if self.ui.onboarding_selection.is_none() && !view.prefs.cookies_browser.is_empty() {
                self.ui.onboarding_selection = Some(view.prefs.cookies_browser.clone());
            }
        }
        // Start the install as soon as the install phase shows without a
        // managed binary.
        if self.ui.onboarding_phase == OnboardingPhase::Install
            && !view.ytdlp_managed_installed
            && view.upgrade.status == UpgradeStatus::Idle
            && !self.ui.install_kicked
        {
            self.ui.install_kicked = true;
            self.push(|a| {
                a.core.lock().install_or_upgrade();
            });
        }
        let frame = egui::Frame::new().fill(p.bg2).corner_radius(16.0).stroke(Stroke::new(1.0, p.border_strong));
        let screen = ctx.content_rect();
        let height = MIN_CARD_H.min(screen.height() * 0.8);
        egui::Modal::new(egui::Id::unique("onboarding")).backdrop_color(p.scrim).frame(frame).show(ctx, |ui| {
            ui.set_width(640f32.min(screen.width() * 0.96));
            ui.set_min_height(height);
            ui.spacing_mut().item_spacing.y = 0.0;
            match self.ui.onboarding_phase {
                OnboardingPhase::Install => self.install_phase(ui, p, view),
                OnboardingPhase::Browser => self.browser_phase(ui, p, view),
            }
        });
    }

    fn hero(&self, ui: &mut Ui, p: &Palette, title: &str, text: Option<&str>) {
        ui.add_space(32.0);
        ui.vertical_centered(|ui| {
            ui.add(egui::Image::new(icons::app_icon()).fit_to_exact_size(vec2(72.0, 72.0)).corner_radius(16.0));
            ui.add_space(10.0);
            ui.label(RichText::new(title).font(egui::FontId::new(22.0, bold())));
            if let Some(t) = text {
                ui.add_space(8.0);
                ui.set_max_width(480.0);
                ui.label(RichText::new(t).size(13.0).color(p.text_dim));
            }
        });
        ui.add_space(18.0);
    }

    /// `.sheet-footer`, pinned to the bottom of the 460 px card.
    fn footer(&mut self, ui: &mut Ui, p: &Palette, status: &str, can_continue: bool) -> bool {
        let used = ui.cursor().top() - ui.min_rect().top();
        let target = MIN_CARD_H - FOOTER_H;
        if used < target {
            ui.add_space(target - used);
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 0.0), Sense::hover());
        ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, p.border));
        let mut clicked = false;
        egui::Frame::new().inner_margin(egui::Margin::symmetric(26, 14)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(status).size(12.0).color(p.text_dim));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    clicked = button(ui, p, "Continue", BtnKind::Primary, can_continue).clicked();
                });
            });
        });
        clicked
    }

    fn install_phase(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        self.hero(ui, p, "Setting up the Downloader Engine", None);
        let up = &view.upgrade;
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 14.0;
            ui.add_space(20.0);
            let success =
                up.status == UpgradeStatus::Success || (view.ytdlp_managed_installed && up.status == UpgradeStatus::Idle);
            match up.status {
                UpgradeStatus::Running => {
                    ui.label(RichText::new("Installing Downloader Engine").font(semibold_size(15.0)));
                    progress_bar(ui, p, up.progress as f32, 360.0);
                    let out = if up.output.is_empty() { "…" } else { &up.output };
                    ui.label(RichText::new(out).size(13.0).color(p.text_dim));
                    ui.ctx().request_repaint();
                }
                _ if success => {
                    icons::show_stroke(ui, "check", 44.0, p.green, 2.4);
                    ui.label(
                        RichText::new(format!("Downloader Engine {} installed", view.ytdlp_version)).font(semibold_size(15.0)),
                    );
                    ui.label(RichText::new("Airfetch will use this engine for all downloads.").size(13.0).color(p.text_dim));
                }
                UpgradeStatus::Failed => {
                    icons::show_stroke(ui, "warn", 44.0, p.orange, 2.2);
                    ui.label(RichText::new("Download failed").font(semibold_size(15.0)));
                    let msg = if up.output.is_empty() { "Unknown error" } else { &up.output };
                    ui.label(RichText::new(msg).size(13.0).color(p.text_dim));
                    if button(ui, p, "Try again", BtnKind::Normal, true).clicked() {
                        self.ui.install_kicked = false;
                        self.push(|a| a.core.lock().reset_upgrade_state());
                    }
                }
                _ => {
                    spinner(ui, p);
                    ui.label(RichText::new("Preparing…").size(13.0).color(p.text_dim));
                }
            }
        });
        if self.footer(ui, p, "", view.ytdlp_managed_installed) {
            self.ui.onboarding_phase = OnboardingPhase::Browser;
        }
    }

    fn browser_phase(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        self.hero(
            ui,
            p,
            "Welcome to Airfetch",
            Some("Pick the browser you're signed in with. Airfetch uses its cookies so logged-in videos download without friction."),
        );
        egui::Frame::new().inner_margin(egui::Margin { left: 26, right: 26, top: 4, bottom: 18 }).show(ui, |ui| {
            let cols = 4;
            let gap = 12.0;
            let w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
            for chunk in SELECTABLE_BROWSERS.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for id in chunk {
                        let selected = self.ui.onboarding_selection.as_deref() == Some(*id);
                        if browser_card(ui, p, id, selected, w).clicked() {
                            self.ui.onboarding_selection = Some(id.to_string());
                        }
                    }
                });
                ui.add_space(gap);
            }
            if self.ui.onboarding_selection.as_deref() == Some("safari") {
                let path = self.ui.onboarding_custom_path.clone();
                safari_access(self, ui, p, &path);
            }
        });
        let status = match self.ui.onboarding_selection.as_deref() {
            Some(id) if crate::core::args::browser(id).is_some() => format!("Using {}", browser_label(id)),
            _ => "Select a browser above".to_string(),
        };
        let can = self.ui.onboarding_selection.is_some();
        if self.footer(ui, p, &status, can)
            && let Some(sel) = self.ui.onboarding_selection.clone()
        {
            let profile = self.ui.onboarding_custom_path.clone();
            self.push(move |a| {
                a.core.lock().update_prefs(|pr| {
                    pr.cookies_browser = sel;
                    pr.cookies_profile = profile;
                    pr.onboarding_completed = true;
                });
            });
        }
        let _ = view;
    }
}

fn browser_card(ui: &mut Ui, p: &Palette, id: &str, selected: bool, width: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 84.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, browser_label(id)));
    let (fill, stroke, text) = if selected {
        (p.accent, p.accent, Color32::WHITE)
    } else if resp.hovered() {
        (p.hover, p.border, p.text)
    } else {
        (p.bg3, p.border, p.text)
    };
    ui.painter().rect(rect, 14.0, fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
    if let Some(src) = icons::browser(id) {
        let r = Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + 14.0 + 20.0), Vec2::splat(36.0));
        egui::Image::new(src).paint_at(ui, r);
    }
    ui.painter().text(
        egui::pos2(rect.center().x, rect.top() + 14.0 + 40.0 + 6.0 + 8.0),
        egui::Align2::CENTER_CENTER,
        browser_label(id),
        semibold_size(13.0),
        text,
    );
    resp
}

/// `SafariAccess.vue`: shows why Safari cookies can't be used, re-checked
/// when the path changes and when the window regains focus.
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
    ui.add_space(4.0);
    ui.label(RichText::new(format!("{} Public videos can still download.", access.message)).size(12.0).color(p.text_dim));
    ui.horizontal(|ui| {
        if access.status == AccessStatus::Denied && button(ui, p, "Open System Settings…", BtnKind::Normal, true).clicked() {
            platform::open_full_disk_access();
        }
        if button(ui, p, "Check again", BtnKind::Normal, true).clicked() {
            app.ui.safari_recheck = true;
        }
    });
    ui.add_space(4.0);
}

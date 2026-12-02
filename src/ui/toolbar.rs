//! Toolbar (paste / folder / settings, project switcher, A/V mode) and the
//! update + error banners.

use egui::{Align, Color32, CursorIcon, FontId, Id, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};

use super::menu::{self, Item, cmd};
use super::theme::{Palette, semibold_size};
use super::view::View;
use super::widgets::{BtnKind, IconBtn, button_sized, icon_btn, pill_button, segmented_labeled};
use super::{App, icons};
use crate::core::manager::sanitize_project_name;
use crate::core::model::AppUpdateStatus;
use crate::core::platform;

pub const TOOLBAR_H: f32 = 56.0;
const MODES: [(&str, &str, &str); 2] = [("video", "Video", "film"), ("audio", "Audio", "music")];

fn is_mac() -> bool {
    crate::core::platform() == "darwin"
}

impl App {
    pub fn toolbar(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        let rect = ui.max_rect();
        // The empty toolbar area moves the window (the CSS drag region).
        let bg = ui.interact(rect, Id::unique("toolbar-drag"), Sense::click_and_drag());
        // Start the window drag on the press itself: macOS needs the
        // mouse-down event to hand the drag to the window server.
        if bg.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
            self.title_bar_pressed(ui.ctx());
        }
        if !cfg!(target_os = "macos") && bg.double_clicked() {
            let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        }
        if !self.blurred() {
            ui.painter().rect_filled(rect, 0.0, p.chrome);
        }
        ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, p.border));

        // Leave room for the macOS traffic lights.
        let left_pad = if is_mac() { 92.0 } else { 16.0 };
        let inner = Rect::from_min_max(rect.min + vec2(left_pad, 0.0), rect.max - vec2(16.0, 0.0));
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
        row.spacing_mut().item_spacing.x = 8.0;
        let ready = view.ytdlp_path.is_some();
        let paste = pill_button(&mut row, p, Some("plus"), "Paste Link", BtnKind::Primary, ready, 28.0);
        let paste = if ready {
            paste.on_hover_text(format!("Download the link you copied ({})", cmd("V")))
        } else {
            paste.on_disabled_hover_text("Airfetch is still getting ready…")
        };
        if paste.clicked() {
            self.paste_link();
        }

        let mut right = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::right_to_left(Align::Center)));
        right.spacing_mut().item_spacing.x = 6.0;
        if icon_btn(&mut right, p, "gear", &format!("Settings ({})", cmd(",")), IconBtn { plain: true, ..Default::default() })
            .clicked()
        {
            self.open_settings();
        }
        if icon_btn(&mut right, p, "folder", "Open download folder", IconBtn { plain: true, ..Default::default() }).clicked() {
            let dir = view.active_project().map(|p| p.output_directory.clone()).unwrap_or_default();
            self.push(move |_| {
                platform::open_path(&dir);
            });
        }
        right.add_space(6.0);
        if let Some(mode) = segmented_labeled(&mut right, p, view.mode(), &MODES) {
            let mode = mode.to_string();
            self.push(move |a| a.core.lock().update_defaults(|d| d.mode = mode));
        }

        let center = Rect::from_center_size(inner.center(), vec2(340.0, TOOLBAR_H));
        let mut mid = ui.new_child(egui::UiBuilder::new().max_rect(center).layout(Layout::top_down(Align::Center)));
        mid.add_space((TOOLBAR_H - 28.0) / 2.0);
        self.project_switcher(&mut mid, p, view);
    }

    /// Download whatever link is on the clipboard.
    pub fn paste_link(&mut self) {
        self.push(|a| {
            let text = platform::read_clipboard();
            start_from_text(a.core, &text);
        });
    }

    fn project_switcher(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        let projects = &view.projects;
        let active = view.active_project();
        let idx = projects.iter().position(|x| Some(&x.id) == view.active_project_id.as_ref()).unwrap_or(0);
        let name = active.map(|a| a.name.as_str()).unwrap_or("…");

        let name_g = ui.painter().layout_no_wrap(name.to_string(), semibold_size(13.0), p.text);
        let idx_g =
            ui.painter().layout_no_wrap(format!("{}/{}", idx + 1, projects.len()), FontId::proportional(11.0), p.text_quiet);
        let name_w = name_g.size().x.min(240.0);
        let w = 8.0 + name_w + 6.0 + idx_g.size().x + 6.0 + 14.0 + 8.0;
        let (rect, trigger) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
        trigger.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Project {name}")));
        let trigger = trigger
            .on_hover_text(format!("Switch project ({})", if is_mac() { "⌘1–9" } else { "Ctrl+1–9" }))
            .on_hover_cursor(CursorIcon::PointingHand);
        if trigger.hovered() || self.ui.project_menu_open {
            ui.painter().rect(rect, 8.0, p.subtle_hover, Stroke::new(1.0, p.border), StrokeKind::Inside);
        }
        let mut x = rect.left() + 8.0;
        let name_clip = Rect::from_min_size(egui::pos2(x, rect.top()), vec2(name_w, rect.height()));
        ui.painter().with_clip_rect(name_clip).galley(egui::pos2(x, rect.center().y - name_g.size().y / 2.0), name_g, p.text);
        x += name_w + 6.0;
        let idx_w = idx_g.size().x;
        ui.painter().galley(egui::pos2(x, rect.center().y - idx_g.size().y / 2.0), idx_g, p.text_quiet);
        x += idx_w + 6.0;
        icons::paint(ui, "chevron", Rect::from_min_size(egui::pos2(x, rect.center().y - 7.0), Vec2::splat(14.0)), p.text_dim);
        if trigger.clicked() {
            self.ui.project_menu_open = !self.ui.project_menu_open;
            self.ui.editing_project = None;
        }

        let mut open = self.ui.project_menu_open;
        // Clicks in a right-click menu opened from inside this one land
        // outside it, and must not close it.
        let close = if egui::Popup::is_any_open(ui.ctx()) {
            egui::PopupCloseBehavior::IgnoreClicks
        } else {
            egui::PopupCloseBehavior::CloseOnClickOutside
        };
        egui::Popup::from_response(&trigger)
            .open_bool(&mut open)
            .close_behavior(close)
            .align(egui::RectAlign::BOTTOM)
            .gap(6.0)
            .width(340.0)
            .show(|ui| self.project_menu(ui, p, view));
        // Escape closes the menu unless a rename is in progress.
        if open && self.ui.editing_project.is_none() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            open = false;
        }
        if !open {
            self.ui.editing_project = None;
        }
        self.ui.project_menu_open = open;
    }

    fn project_menu(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        ui.set_min_width(320.0);
        let can_delete = view.projects.len() > 1;
        egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() * 0.6).show(ui, |ui| {
            for (i, proj) in view.projects.iter().enumerate() {
                let active = Some(&proj.id) == view.active_project_id.as_ref();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if self.ui.editing_project.as_deref() == Some(proj.id.as_str()) {
                        let edit = menu::text_edit(ui, p, &mut self.ui.edit_name, 60, |e| e.desired_width(250.0));
                        if self.ui.focus_rename {
                            edit.request_focus();
                            self.ui.focus_rename = false;
                        }
                        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        let check = icon_btn(ui, p, "check", "Rename", IconBtn { small: true, ..Default::default() });
                        if enter || check.clicked() {
                            let clean = sanitize_project_name(&self.ui.edit_name);
                            self.ui.editing_project = None;
                            if !clean.is_empty() && clean != proj.name {
                                let id = proj.id.clone();
                                self.push(move |a| {
                                    a.core.lock().rename_project(&id, &clean);
                                });
                            }
                        } else if escape {
                            self.ui.editing_project = None;
                        }
                        return;
                    }
                    let row_w = ui.available_width() - if can_delete { 60.0 } else { 30.0 };
                    let (rect, resp) = ui.allocate_exact_size(vec2(row_w, 38.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, &proj.name));
                    if resp.hovered() {
                        ui.painter().rect_filled(rect, 8.0, p.subtle_hover);
                    } else if active {
                        ui.painter().rect_filled(rect, 8.0, p.border);
                    }
                    let check = Rect::from_min_size(rect.min + vec2(6.0, 12.0), Vec2::splat(13.0));
                    if active {
                        icons::paint(ui, "check", check, p.accent);
                    }
                    let tx = check.right() + 8.0;
                    let shortcut = if i < 9 { cmd(&(i + 1).to_string()) } else { String::new() };
                    let sc_g = ui.painter().layout_no_wrap(shortcut, FontId::proportional(11.0), p.text_quiet);
                    let text_w = rect.right() - tx - sc_g.size().x - 12.0;
                    let mut job = egui::text::LayoutJob::single_section(
                        proj.name.clone(),
                        egui::TextFormat::simple(semibold_size(13.0), p.text),
                    );
                    job.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
                    let name_g = ui.painter().layout_job(job);
                    ui.painter().galley(egui::pos2(tx, rect.top() + 4.0), name_g, p.text);
                    let sub = format!(
                        "{}{} items · {}",
                        if proj.job_count > 0 { format!("{} active · ", proj.job_count) } else { String::new() },
                        proj.history_count,
                        proj.output_directory
                    );
                    let mut job = egui::text::LayoutJob::single_section(
                        sub,
                        egui::TextFormat::simple(FontId::proportional(11.0), p.text_dim),
                    );
                    job.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
                    let sub_g = ui.painter().layout_job(job);
                    ui.painter().galley(egui::pos2(tx, rect.top() + 21.0), sub_g, p.text_dim);
                    let sc_w = sc_g.size().x;
                    ui.painter().galley(egui::pos2(rect.right() - sc_w - 6.0, rect.center().y - 7.0), sc_g, p.text_quiet);
                    if resp.clicked() {
                        self.ui.editing_project = None;
                        self.ui.project_menu_open = false;
                        if !active {
                            let id = proj.id.clone();
                            self.push(move |a| {
                                a.core.lock().switch_project(&id);
                            });
                        }
                    }
                    let (mut rename, mut delete) = (false, false);
                    menu::context(&resp, 200.0, |ui| {
                        if Item::new("Open download folder").icon("folder").show(ui, p) {
                            let dir = proj.output_directory.clone();
                            self.push(move |_| {
                                platform::open_path(&dir);
                            });
                        }
                        rename = Item::new("Rename…").icon("pencil").show(ui, p);
                        menu::separator(ui, p);
                        delete = Item::new("Delete").icon("trash").destructive().enabled(can_delete).show(ui, p);
                    });
                    let plain = IconBtn { small: true, plain: true, ..Default::default() };
                    rename |= icon_btn(ui, p, "pencil", "Rename project", plain).clicked();
                    delete |= can_delete && icon_btn(ui, p, "x", "Delete project", plain).clicked();
                    if rename {
                        self.ui.editing_project = Some(proj.id.clone());
                        self.ui.edit_name = proj.name.clone();
                        self.ui.focus_rename = true;
                    }
                    if delete {
                        let id = proj.id.clone();
                        self.push(move |a| {
                            a.core.lock().delete_project(&id);
                        });
                    }
                });
            }
        });
        ui.separator();
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "New project"));
        if resp.hovered() {
            ui.painter().rect_filled(rect, 8.0, p.subtle_hover);
        }
        icons::paint(ui, "plus", Rect::from_min_size(rect.min + vec2(8.0, 8.0), Vec2::splat(14.0)), p.text_dim);
        ui.painter().text(
            rect.min + vec2(30.0, 15.0),
            egui::Align2::LEFT_CENTER,
            "New project",
            FontId::proportional(13.0),
            p.text,
        );
        if resp.clicked() {
            let n = view.projects.len() + 1;
            self.push(move |a| {
                let id = a.core.lock().create_project(&format!("Project {n}"));
                a.ui.edit_name = format!("Project {n}");
                a.ui.editing_project = Some(id);
                a.ui.focus_rename = true;
            });
        }
    }

    pub fn update_banner(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        let u = &view.app_update;
        let show = !u.dismissed && matches!(u.status, AppUpdateStatus::Downloading | AppUpdateStatus::Downloaded);
        if !show {
            return;
        }
        let blue = Color32::from_rgba_unmultiplied(10, 132, 255, 36);
        let edge = Color32::from_rgba_unmultiplied(10, 132, 255, 77);
        banner(ui, blue, edge, |ui| {
            icons::show(ui, "download", 18.0, p.accent);
            let ready = u.status == AppUpdateStatus::Downloaded;
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let title = if ready {
                    format!("Airfetch v{} is ready to install", u.latest_version)
                } else {
                    format!("Downloading Airfetch v{}…", u.latest_version)
                };
                ui.label(RichText::new(title).font(semibold_size(13.0)));
                let sub = if ready {
                    "Restart Airfetch to apply the update.".to_string()
                } else {
                    format!("{}%", u.progress.percent.round())
                };
                ui.label(RichText::new(sub).size(11.0).color(p.text_dim));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_btn(ui, p, "x", "Dismiss", IconBtn { small: true, plain: true, ..Default::default() }).clicked() {
                    self.push(|a| a.core.lock().dismiss_app_update());
                }
                if ready && button_sized(ui, p, "Restart now", BtnKind::Primary, true, 12.0).clicked() {
                    self.push(|a| crate::core::app_update::install(a.core));
                }
            });
        });
    }

    pub fn error_banner(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        let Some(err) = view.launch_error.clone() else { return };
        let fill = Color32::from_rgba_unmultiplied(255, 159, 10, 36);
        let edge = Color32::from_rgba_unmultiplied(255, 159, 10, 77);
        banner(ui, fill, edge, |ui| {
            icons::show(ui, "warn", 14.0, p.orange);
            let width = ui.available_width() - 40.0;
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.label(&err);
                if err.contains("Full Disk Access")
                    && button_sized(ui, p, "Open System Settings…", BtnKind::Normal, true, 12.0).clicked()
                {
                    platform::open_full_disk_access();
                }
            });
            if icon_btn(ui, p, "x", "", IconBtn { small: true, plain: true, ..Default::default() }).clicked() {
                self.push(|a| a.core.lock().set_launch_error(None));
            }
        });
    }
}

fn banner(ui: &mut Ui, fill: Color32, edge: Color32, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, edge))
        .corner_radius(12.0)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .outer_margin(egui::Margin::symmetric(20, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                add(ui);
            });
        });
}

/// Split pasted text into URLs (one per line) and start them.
pub fn start_from_text(core: &crate::core::manager::Shared, text: &str) {
    let urls: Vec<String> = text.split(['\n', '\r']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect();
    if !urls.is_empty() {
        core.lock().start_multiple(&urls);
    }
}

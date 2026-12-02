//! Job and history rows (JobRow/HistoryRow + ThumbnailBackdrop), the
//! virtualised list, and the empty state.
//!
//! Backdrop for active jobs with artwork: a blurred grey copy of the
//! thumbnail as the resting ground, with the full-colour blur revealed by a
//! feathered left→right wipe as progress advances. While pending, a soft
//! colour "pill" sweeps across instead. Finished history rows show the
//! colour layer fully revealed.

use std::sync::Arc;

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align, Color32, FontId, Id, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, TextureId, Ui, UiBuilder, Vec2, pos2,
    vec2,
};

use super::menu::{self, Item, cmd};
use super::theme::{Palette, semibold_size};
use super::view::{JobView, View};
use super::widgets::{IconBtn, badge, icon_btn};
use super::{App, icons};
use crate::core::model::{HistoryItem, Status, is_terminal_str};
use crate::core::platform;

pub const ROW_H: f32 = 102.0;
const GAP: f32 = 10.0;
const SIDE: f32 = 20.0;
const RADIUS: f32 = 14.0;
const ARTWORK_BG: Color32 = Color32::from_rgb(0x0b, 0x0b, 0x0e);

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Pending,
    Downloading,
    Merging,
    Other,
}

/// `jobPhase` from utils.js.
fn job_phase(j: &JobView) -> Phase {
    match j.status {
        Status::Merging => Phase::Merging,
        Status::Paused if j.percent > 0.0 => Phase::Downloading,
        Status::Paused => Phase::Pending,
        Status::Running if j.percent > 0.0 => Phase::Downloading,
        Status::Running | Status::Queued => Phase::Pending,
        _ => Phase::Other,
    }
}

/// `progressValue` from utils.js.
fn progress_value(j: &JobView) -> f32 {
    match j.status {
        Status::Finished => 1.0,
        Status::Failed | Status::Cancelled => 0.0,
        Status::Merging => (j.percent as f32 / 100.0).max(0.99),
        _ => j.percent as f32 / 100.0,
    }
}

fn pre_download_status(j: &JobView) -> String {
    let log = j.last_log.trim();
    if log.is_empty() {
        "Preparing…".into()
    } else if log.to_lowercase().contains("cookies are no longer valid") {
        "Browser cookies rejected — trying anyway…".into()
    } else {
        log.into()
    }
}

pub fn relative_time(iso: &str) -> String {
    let Ok(then) = chrono::DateTime::parse_from_rfc3339(iso) else { return String::new() };
    let diff = (chrono::Utc::now() - then.with_timezone(&chrono::Utc)).num_milliseconds() as f64 / 1000.0;
    if diff < 60.0 {
        "just now".into()
    } else if diff < 3600.0 {
        format!("{} min ago", (diff / 60.0).round())
    } else if diff < 86400.0 {
        format!("{} hr ago", (diff / 3600.0).round())
    } else if diff < 86400.0 * 30.0 {
        format!("{} d ago", (diff / 86400.0).round())
    } else {
        then.with_timezone(&chrono::Local).format("%x").to_string()
    }
}

pub fn format_size(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (bytes as f64, 0);
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if v >= 10.0 { format!("{v:.0} {}", units[i]) } else { format!("{v:.1} {}", units[i]) }
}

// ───────────────────────────────────────────── backdrop mesh ─────

/// Vertical inset of a rounded rect's edge at horizontal offset `x`.
fn corner_inset(x: f32, w: f32, r: f32) -> f32 {
    let d = if x < r {
        r - x
    } else if x > w - r {
        x - (w - r)
    } else {
        0.0
    };
    if d <= 0.0 { 0.0 } else { r - (r * r - d * d).max(0.0).sqrt() }
}

/// UV for normalized card coordinates. The layer over-bleeds the card by 8%
/// per side (`inset: -8%`), then `background-size: cover` within the layer.
fn layer_uv(nx: f32, ny: f32, card: Vec2, tex: Option<Vec2>) -> Pos2 {
    let lx = (0.08 + nx) / 1.16;
    let ly = (0.08 + ny) / 1.16;
    let Some(t) = tex else { return pos2(nx, ny) };
    let (al, at) = (card.x / card.y, t.x / t.y);
    if al > at {
        let span = at / al;
        pos2(lx, 0.5 - span / 2.0 + ly * span)
    } else {
        let span = al / at;
        pos2(0.5 - span / 2.0 + lx * span, ly)
    }
}

/// Paint `tex` over the rounded card as vertical strips, with per-column
/// opacity `alpha(nx)`. This gives both the rounded clip and the feathered
/// masks the CSS used, without a shader.
fn paint_layer(
    ui: &Ui,
    card: Rect,
    tex: Option<(TextureId, Vec2, bool)>,
    tint: Color32,
    breaks: &[f32],
    alpha: impl Fn(f32) -> f32,
) {
    let w = card.width();
    let mut xs: Vec<f32> = Vec::with_capacity(160);
    for i in 0..=10 {
        let x = RADIUS * i as f32 / 10.0;
        xs.push(x);
        xs.push(w - x);
    }
    let mut x = 0.0;
    while x < w {
        xs.push(x);
        x += 10.0;
    }
    xs.extend(breaks.iter().map(|b| b * w).filter(|x| *x > 0.0 && *x < w));
    xs.push(w);
    xs.sort_by(|a, b| a.total_cmp(b));
    xs.dedup_by(|a, b| (*a - *b).abs() < 0.25);

    let (tex_id, tex_size, cover) = match tex {
        Some((id, size, cover)) => (id, Some(size), cover),
        None => (TextureId::default(), None, false),
    };
    let mut mesh = Mesh::with_texture(tex_id);
    for (i, &x) in xs.iter().enumerate() {
        let inset = corner_inset(x, w, RADIUS);
        let nx = x / w;
        let a = alpha(nx).clamp(0.0, 1.0);
        let color = tint.gamma_multiply(a);
        let (top, bottom) = (card.top() + inset, card.bottom() - inset);
        let uv = |ny: f32| match tex_size {
            None => WHITE_UV,
            Some(ts) => layer_uv(nx, ny, card.size(), if cover { Some(ts) } else { None }),
        };
        mesh.vertices.push(Vertex { pos: pos2(card.left() + x, top), uv: uv(inset / card.height()), color });
        mesh.vertices.push(Vertex { pos: pos2(card.left() + x, bottom), uv: uv(1.0 - inset / card.height()), color });
        if i > 0 {
            let b = (i as u32) * 2;
            mesh.indices.extend_from_slice(&[b - 2, b - 1, b, b - 1, b + 1, b]);
        }
    }
    ui.painter().add(mesh);
}

/// Piecewise-linear interpolation through `(x, y)` points.
fn ramp(x: f32, pts: &[(f32, f32)]) -> f32 {
    if x <= pts[0].0 {
        return pts[0].1;
    }
    for p in pts.windows(2) {
        if x <= p[1].0 {
            let k = (x - p[0].0) / (p[1].0 - p[0].0).max(1e-6);
            return p[0].1 + (p[1].1 - p[0].1) * k;
        }
    }
    pts[pts.len() - 1].1
}

#[derive(Clone, Copy)]
enum Backdrop {
    /// Job: pill opacity (pending), colour opacity, wipe position (0–1), and
    /// whether the wipe is unmasked (merging).
    Job { pill: f32, color: f32, progress: f32, full: bool },
    /// Finished history row: colour fully revealed.
    Finished,
}

impl App {
    fn paint_backdrop(&mut self, ui: &Ui, card: Rect, thumb_url: Option<&str>, b: Backdrop) {
        ui.painter().rect_filled(card, RADIUS, ARTWORK_BG);
        let ctx = ui.ctx().clone();
        let (grey, color, cover) = match self.thumbs.get(thumb_url) {
            Some(t) => ((t.grey.id(), t.grey.size_vec2()), (t.color.id(), t.color.size_vec2()), true),
            None => {
                let (c, g) = self.thumbs.fallback(&ctx);
                ((g.id(), g.size_vec2()), (c.id(), c.size_vec2()), false)
            }
        };
        paint_layer(ui, card, Some((grey.0, grey.1, cover)), Color32::WHITE, &[], |_| 1.0);
        match b {
            Backdrop::Finished => paint_layer(ui, card, Some((color.0, color.1, cover)), Color32::WHITE, &[], |_| 1.0),
            Backdrop::Job { pill, color: color_a, progress, full } => {
                if color_a > 0.001 {
                    let edge = progress;
                    let solid = progress - 0.14;
                    paint_layer(ui, card, Some((color.0, color.1, cover)), Color32::WHITE, &[solid, edge], |nx| {
                        let a = if full { 1.0 } else { ramp(nx, &[(solid, 1.0), (edge, 0.0)]) };
                        a * color_a
                    });
                }
                if pill > 0.001 {
                    // Left→right sweep every 3.4 s: the pill enters past the
                    // left edge and exits past the right.
                    let t = (ui.input(|i| i.time) % 3.4 / 3.4) as f32;
                    let cx = 0.5 + (-0.75 + 1.5 * t) * 1.16;
                    let r = 0.28 * 1.16 * 1.15;
                    let pts = [(0.0, 0.9), (0.35, 0.55), (0.65, 0.22), (1.0, 0.0)];
                    let breaks: Vec<f32> = pts.iter().flat_map(|(d, _)| [cx - d * r, cx + d * r]).collect();
                    paint_layer(ui, card, Some((color.0, color.1, cover)), Color32::WHITE, &breaks, |nx| {
                        ramp((nx - cx).abs() / r, &pts) * pill
                    });
                    ui.ctx().request_repaint();
                }
            }
        }
        // Darken behind the thumbnail and text for legibility.
        let shade = [(0.0, 0.72), (0.28, 0.55), (0.6, 0.2), (1.0, 0.0)];
        paint_layer(ui, card, None, Color32::BLACK, &[0.28, 0.6], |nx| ramp(nx, &shade));
    }

    fn paint_thumb(&mut self, ui: &Ui, p: &Palette, rect: Rect, url: Option<&str>, mode: &str) {
        let tex = self.thumbs.get(url).map(|t| (t.thumb.id(), t.thumb.size_vec2()));
        match tex {
            Some((id, size)) => {
                egui::Image::new((id, size)).corner_radius(12.0).paint_at(ui, rect);
                ui.painter().rect_stroke(rect, 12.0, Stroke::new(1.0, p.border), StrokeKind::Inside);
            }
            None => {
                ui.painter().rect(rect, 12.0, p.border, Stroke::new(1.0, p.border), StrokeKind::Inside);
                let icon = if mode == "audio" { "music" } else { "film" };
                icons::paint(ui, icon, Rect::from_center_size(rect.center(), Vec2::splat(28.0)), p.text_dim);
            }
        }
    }
}

/// One line of text, ellipsized to `max_w`.
fn one_line(ui: &Ui, text: &str, font: FontId, color: Color32, max_w: f32) -> Arc<egui::Galley> {
    let mut job = LayoutJob::single_section(text.replace('\n', " "), TextFormat::simple(font, color));
    job.wrap = TextWrapping { max_width: max_w.max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ui.painter().layout_job(job)
}

/// Text drawn with the `has-artwork` shadow when on a backdrop.
fn draw_text(ui: &Ui, pos: Pos2, g: Arc<egui::Galley>, color: Color32, shadow: bool) {
    if shadow {
        // Override: the galley already carries its own colour, which plain
        // `galley` would keep.
        let black = Color32::from_black_alpha(150);
        ui.painter().galley_with_override_text_color(pos + vec2(0.0, 1.0), g.clone(), black);
    }
    ui.painter().galley(pos, g, color);
}

enum Span {
    Text(String),
    Dot,
    Log(String),
    Error(String),
}

/// A `.row-sub` line: badge, then spans separated by 8 px gaps.
fn sub_line(ui: &mut Ui, p: &Palette, rect: Rect, status: Option<&str>, spans: &[Span], on_art: bool, font_size: f32) {
    let mut x = rect.left();
    let cy = rect.center().y;
    if let Some(s) = status {
        let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(x, rect.top()), rect.max)));
        badge(&mut child, s);
        x = child.min_rect().right() + 8.0;
    }
    let base = if on_art { Color32::WHITE } else { p.text_dim };
    for span in spans {
        let remaining = rect.right() - x;
        if remaining < 12.0 {
            break;
        }
        let (text, color, max_w) = match span {
            Span::Text(t) => (t.as_str(), base, remaining),
            Span::Dot => ("·", base.gamma_multiply(0.45), remaining),
            Span::Log(t) => (t.as_str(), base, remaining.min(340.0)),
            Span::Error(t) => (t.as_str(), p.red, remaining),
        };
        let g = one_line(ui, text, FontId::proportional(font_size), color, max_w);
        let w = g.size().x;
        let pos = pos2(x, cy - g.size().y / 2.0);
        draw_text(ui, pos, g, color, on_art && !matches!(span, Span::Error(_)));
        x += w + 8.0;
    }
}

impl App {
    /// History header + the rows (or the empty state).
    pub fn page(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        // Sits behind everything else on the page.
        let bg = ui.interact(ui.max_rect(), Id::unique("page-bg"), Sense::click());
        menu::context(&bg, 220.0, |ui| self.page_menu(ui, p, view));
        let jobs = view.active_jobs();
        let history = view.filtered_history(&self.ui.search_text);
        let has_any = !jobs.is_empty() || !history.is_empty();
        if has_any || !self.ui.search_text.is_empty() {
            self.history_header(ui, p, view, jobs.len() + history.len());
        }
        if jobs.is_empty() && history.is_empty() {
            if !self.ui.search_text.is_empty() {
                ui.add_space(60.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(format!("No results for \"{}\"", self.ui.search_text)).font(semibold_size(14.0)));
                });
            } else {
                self.empty_state(ui, p, view);
            }
            return;
        }
        let jobs: Vec<JobView> = jobs.into_iter().cloned().collect();
        let total = jobs.len() + history.len();
        ui.spacing_mut().item_spacing.y = GAP;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, ROW_H, total, |ui, range| {
            for i in range {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
                let (id, label) = match jobs.get(i) {
                    Some(j) => (&j.id, j.title.clone()),
                    None => (&history[i - jobs.len()].id, history[i - jobs.len()].title.clone()),
                };
                // IDs follow the item, not its position, so an open menu
                // can't jump to another item when the list moves.
                let ui = &mut ui.new_child(UiBuilder::new().scope_id(Id::unique(("row-ui", id))).max_rect(rect));
                let resp = ui.interact(rect, Id::unique(("row", id)), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &label));
                let card = rect.shrink2(vec2(SIDE, 0.0));
                if i < jobs.len() {
                    self.job_row(ui, p, card, &resp, &jobs[i]);
                } else {
                    self.history_row(ui, p, card, &resp, &history[i - jobs.len()]);
                }
            }
            ui.add_space(14.0);
        });
    }

    fn history_header(&mut self, ui: &mut Ui, p: &Palette, view: &View, count: usize) {
        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 14, bottom: 8 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("History").font(semibold_size(17.0)));
                ui.label(RichText::new(count.to_string()).size(12.0).color(p.text_dim));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let more = icon_btn(ui, p, "more", "More", IconBtn { small: true, ..Default::default() });
                    let has_history = !view.history.is_empty();
                    let has_finished = view.jobs.iter().any(|j| j.status.is_terminal());
                    menu::button(&more, 200.0, |ui| {
                        if Item::new("Remove finished jobs").icon("check").enabled(has_finished).show(ui, p) {
                            self.push(|a| a.core.lock().clear_finished_jobs());
                        }
                        menu::separator(ui, p);
                        if Item::new("Clear history").icon("trash").destructive().enabled(has_history).show(ui, p) {
                            self.push(|a| a.core.lock().clear_history());
                        }
                    });
                    // `.search`: pill-shaped field with a magnifier.
                    egui::Frame::new().fill(p.bg3).corner_radius(255).inner_margin(egui::Margin::symmetric(10, 1)).show(
                        ui,
                        |ui| {
                            // As tall as the text field, so the icon and the
                            // text share one centre line.
                            let h = ui.spacing().interact_size.y;
                            ui.allocate_ui_with_layout(vec2(180.0, h), Layout::left_to_right(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                icons::show(ui, "search", 14.0, p.text_dim);
                                menu::text_edit(ui, p, &mut self.ui.search_text, usize::MAX, |e| {
                                    e.hint_text(RichText::new("Search").color(p.text_quiet))
                                        .frame(egui::Frame::NONE)
                                        .margin(vec2(0.0, 0.0))
                                        .align(egui::Align2::LEFT_CENTER)
                                        .desired_width(160.0)
                                });
                            });
                        },
                    );
                });
            });
        });
    }

    fn job_row(&mut self, ui: &mut Ui, p: &Palette, card: Rect, resp: &egui::Response, job: &JobView) {
        menu::context(resp, 190.0, |ui| self.job_menu(ui, p, job));
        let phase = job_phase(job);
        let art = matches!(phase, Phase::Pending | Phase::Downloading | Phase::Merging);
        let id = Id::unique(("job-row", &job.id));
        if art {
            let target = progress_value(job);
            let progress = ui.ctx().animate_value_with_time(id.with("progress"), target, 0.7);
            let pending = ui.ctx().animate_bool_with_time(id.with("pending"), phase == Phase::Pending, 0.6);
            let b = Backdrop::Job { pill: pending, color: 1.0 - pending, progress, full: phase == Phase::Merging };
            self.paint_backdrop(ui, card, job.thumbnail_url.as_deref(), b);
        } else {
            ui.painter().rect_filled(card, RADIUS, p.bg2);
        }
        ui.painter().rect_stroke(card, RADIUS, Stroke::new(1.0, p.border), StrokeKind::Inside);

        let content = card.shrink(15.0);
        let thumb = Rect::from_min_size(content.min, vec2(128.0, 72.0));
        self.paint_thumb(ui, p, thumb, job.thumbnail_url.as_deref(), &job.mode);

        // Actions: pause/resume + cancel while live.
        let actions_w = 58.0;
        let actions = Rect::from_min_max(pos2(content.right() - actions_w, content.top()), content.max);
        if !job.status.is_terminal() {
            let mut child = ui.new_child(UiBuilder::new().max_rect(actions).layout(Layout::right_to_left(Align::Center)));
            child.spacing_mut().item_spacing.x = 6.0;
            let small = IconBtn { small: true, ..Default::default() };
            let cancel = icon_btn(&mut child, p, "stop", "Cancel download", IconBtn { color: Some(p.red), ..small });
            if cancel.clicked() {
                let jid = job.id.clone();
                self.push(move |a| a.core.lock().cancel(&jid));
            }
            let jid = job.id.clone();
            if job.status == Status::Paused {
                if icon_btn(&mut child, p, "play", "Resume download", small).clicked() {
                    self.push(move |a| a.core.lock().resume(&jid));
                }
            } else if icon_btn(&mut child, p, "pause", "Pause download", small).clicked() {
                self.push(move |a| a.core.lock().pause(&jid));
            }
        }

        let body = Rect::from_min_max(pos2(thumb.right() + 16.0, content.top()), pos2(actions.left() - 16.0, content.bottom()));
        let title_color = if art { Color32::WHITE } else { p.text };
        let title = if job.title.is_empty() { &job.url } else { &job.title };
        let g = one_line(ui, title, semibold_size(13.0), title_color, body.width());
        let top = body.center().y - 18.0;
        draw_text(ui, pos2(body.left(), top), g, title_color, art);
        let sub = Rect::from_min_size(pos2(body.left(), top + 20.0), vec2(body.width(), 16.0));
        sub_line(ui, p, sub, Some(job.status.as_str()), &job_spans(job), art, 11.0);
    }

    fn history_row(&mut self, ui: &mut Ui, p: &Palette, card: Rect, resp: &egui::Response, item: &Arc<HistoryItem>) {
        let finished = item.status == "finished";
        if finished {
            self.paint_backdrop(ui, card, item.thumbnail_url.as_deref(), Backdrop::Finished);
        } else {
            ui.painter().rect_filled(card, RADIUS, p.bg2);
        }
        ui.painter().rect_stroke(card, RADIUS, Stroke::new(1.0, p.border), StrokeKind::Inside);
        menu::context(resp, 210.0, |ui| self.history_menu(ui, p, item));

        let content = card.shrink(15.0);
        let thumb = Rect::from_min_size(content.min, vec2(128.0, 72.0));
        self.paint_thumb(ui, p, thumb, item.thumbnail_url.as_deref(), &item.mode);

        let has_file = item.file_path.as_deref().is_some_and(|f| !f.is_empty());
        let can_retry = matches!(item.status.as_str(), "failed" | "cancelled");
        let actions_w = if has_file {
            90.0
        } else if can_retry {
            136.0
        } else {
            26.0
        };
        let actions = Rect::from_min_max(pos2(content.right() - actions_w, content.top()), content.max);
        {
            let mut child = ui.new_child(UiBuilder::new().max_rect(actions).layout(Layout::right_to_left(Align::Center)));
            child.spacing_mut().item_spacing.x = 6.0;
            let small = IconBtn { small: true, ..Default::default() };
            let more = icon_btn(&mut child, p, "more", "More", small);
            menu::button(&more, 210.0, |ui| self.history_menu(ui, p, item));
            if can_retry && !has_file {
                let resp = super::widgets::pill_button(
                    &mut child,
                    p,
                    Some("retry"),
                    "Try again",
                    super::widgets::BtnKind::Normal,
                    true,
                    24.0,
                );
                if resp.clicked() {
                    let id = item.id.clone();
                    self.push(move |a| a.core.lock().retry(&id));
                }
            }
            if has_file {
                let fp = item.file_path.clone().unwrap_or_default();
                if icon_btn(&mut child, p, "play", "Open", small).clicked() {
                    let f = fp.clone();
                    self.push(move |_| {
                        platform::open_path(&f);
                    });
                }
                if icon_btn(&mut child, p, "folder", reveal_label(), small).clicked() {
                    self.push(move |_| platform::reveal(&fp));
                }
            }
        }

        let body = Rect::from_min_max(pos2(thumb.right() + 16.0, content.top()), pos2(actions.left() - 16.0, content.bottom()));
        let show_error = matches!(item.status.as_str(), "failed" | "cancelled")
            && item.error_message.as_deref().is_some_and(|e| !e.is_empty());
        let has_uploader = !item.uploader.is_empty();
        let height = 16.0 + if has_uploader { 19.0 } else { 0.0 } + 20.0 + if show_error { 19.0 } else { 0.0 };
        let mut y = body.center().y - height / 2.0;
        let title_color = if finished { Color32::WHITE } else { p.text };
        let title = if item.title.is_empty() { &item.url } else { &item.title };
        draw_text(
            ui,
            pos2(body.left(), y),
            one_line(ui, title, semibold_size(13.0), title_color, body.width()),
            title_color,
            finished,
        );
        y += 20.0;
        if has_uploader {
            let c = if finished { Color32::WHITE } else { p.text_dim };
            draw_text(
                ui,
                pos2(body.left(), y),
                one_line(ui, &item.uploader, FontId::proportional(12.0), c, body.width()),
                c,
                finished,
            );
            y += 19.0;
        }
        let mut spans = vec![Span::Text(relative_time(&item.completed_at))];
        if let Some(size) = item.file_size_bytes.filter(|s| *s > 0) {
            spans.push(Span::Dot);
            spans.push(Span::Text(format_size(size)));
        }
        let status = if is_terminal_str(&item.status) || !item.status.is_empty() { Some(item.status.as_str()) } else { None };
        sub_line(ui, p, Rect::from_min_size(pos2(body.left(), y), vec2(body.width(), 16.0)), status, &spans, finished, 11.0);
        y += 20.0;
        if show_error {
            let err = item.error_message.clone().unwrap_or_default();
            let r = Rect::from_min_size(pos2(body.left(), y), vec2(body.width(), 14.0));
            sub_line(ui, p, r, None, &[Span::Error(friendly_error(&err))], false, 11.0);
            ui.interact(r, Id::unique(("err", &item.id)), Sense::hover()).on_hover_text(err);
        }
    }

    /// The history row's context / "More" menu.
    fn history_menu(&mut self, ui: &mut Ui, p: &Palette, item: &Arc<HistoryItem>) {
        let fp = item.file_path.clone().filter(|f| !f.is_empty());
        if let Some(f) = &fp {
            if Item::new("Open").icon("play").show(ui, p) {
                let f = f.clone();
                self.push(move |_| {
                    platform::open_path(&f);
                });
            }
            if Item::new(reveal_label()).icon("folder").show(ui, p) {
                let f = f.clone();
                self.push(move |_| platform::reveal(&f));
            }
            menu::separator(ui, p);
        }
        if Item::new("Copy URL").icon("link").show(ui, p) {
            let url = item.url.clone();
            self.push(move |a| a.ctx.copy_text(url));
        }
        if let Some(f) = &fp
            && Item::new("Copy file path").icon("copy").show(ui, p)
        {
            let f = f.clone();
            self.push(move |a| a.ctx.copy_text(f));
        }
        if let Some(err) = item.error_message.clone().filter(|e| !e.is_empty())
            && Item::new("Copy error").icon("warn").show(ui, p)
        {
            let text = item.console_log.clone().filter(|c| !c.is_empty()).unwrap_or(err);
            self.push(move |a| a.ctx.copy_text(text));
        }
        menu::separator(ui, p);
        if Item::new("Download again").icon("retry").show(ui, p) {
            let id = item.id.clone();
            self.push(move |a| a.core.lock().retry(&id));
        }
        if Item::new("Remove from history").icon("trash").destructive().show(ui, p) {
            let id = item.id.clone();
            self.push(move |a| a.core.lock().remove_history(&id));
        }
    }

    /// The active download's context menu.
    fn job_menu(&mut self, ui: &mut Ui, p: &Palette, job: &JobView) {
        let live = !job.status.is_terminal();
        if job.status == Status::Paused {
            if Item::new("Resume").icon("play").show(ui, p) {
                let id = job.id.clone();
                self.push(move |a| a.core.lock().resume(&id));
            }
        } else if live && Item::new("Pause").icon("pause").enabled(job.status != Status::Queued).show(ui, p) {
            let id = job.id.clone();
            self.push(move |a| a.core.lock().pause(&id));
        }
        if live {
            menu::separator(ui, p);
        }
        if Item::new("Copy URL").icon("link").show(ui, p) {
            let url = job.url.clone();
            self.push(move |a| a.ctx.copy_text(url));
        }
        if live {
            menu::separator(ui, p);
            if Item::new("Cancel").icon("stop").destructive().show(ui, p) {
                let id = job.id.clone();
                self.push(move |a| a.core.lock().cancel(&id));
            }
        }
    }

    /// The menu for the empty space around the rows.
    fn page_menu(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        let ready = view.ytdlp_path.is_some();
        if Item::new("Paste Link").icon("plus").shortcut(&cmd("V")).enabled(ready).show(ui, p) {
            self.paste_link();
        }
        menu::separator(ui, p);
        if Item::new("Open download folder").icon("folder").show(ui, p) {
            let dir = view.active_project().map(|p| p.output_directory.clone()).unwrap_or_default();
            self.push(move |_| {
                platform::open_path(&dir);
            });
        }
        if Item::new("Settings…").icon("gear").shortcut(&cmd(",")).show(ui, p) {
            self.open_settings();
        }
    }
}

fn reveal_label() -> &'static str {
    match crate::core::platform() {
        "darwin" => "Reveal in Finder",
        "win32" => "Show in Explorer",
        _ => "Show in folder",
    }
}

/// `JobSubline.vue`.
fn job_spans(job: &JobView) -> Vec<Span> {
    let mut s = Vec::new();
    let playlist = if !job.is_playlist {
        String::new()
    } else if job.playlist_index > 0 && job.playlist_count > 0 {
        format!("Item {} of {}", job.playlist_index, job.playlist_count)
    } else if job.playlist_index > 0 {
        format!("Item {}", job.playlist_index)
    } else {
        "Playlist".into()
    };
    let pct = format!("{}%", job.percent.round());
    match job.status {
        Status::Paused => {
            if !playlist.is_empty() {
                s.extend([Span::Text(playlist), Span::Dot]);
            }
            if job.percent > 0.0 {
                s.extend([Span::Text(pct), Span::Dot]);
            }
            s.push(Span::Text("Paused".into()));
        }
        Status::Running => {
            if !playlist.is_empty() {
                s.extend([Span::Text(playlist), Span::Dot]);
            }
            let has_progress = job.percent > 0.0 || (!job.speed.is_empty() && job.speed != "—");
            if has_progress {
                let or_dash = |v: &str| if v.is_empty() { "—".to_string() } else { v.to_string() };
                s.extend([
                    Span::Text(pct),
                    Span::Dot,
                    Span::Text(or_dash(&job.speed)),
                    Span::Dot,
                    Span::Text(format!("ETA {}", or_dash(&job.eta))),
                ]);
            } else {
                s.push(Span::Log(pre_download_status(job)));
            }
        }
        Status::Merging => {
            s.push(Span::Log(if job.last_log.is_empty() { "Processing file…".into() } else { job.last_log.clone() }));
        }
        Status::Queued if !job.last_log.is_empty() => s.push(Span::Log(job.last_log.clone())),
        _ => {
            if let Some(e) = job.error_message.clone() {
                s.push(Span::Error(friendly_error(&e)));
            }
        }
    }
    s
}

/// Plain-English version of a download error. The original text stays
/// available on hover and via "Copy error".
pub fn friendly_error(raw: &str) -> String {
    let e = raw.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| e.contains(n));
    let msg = if has(&["cancelled by user"]) {
        "You cancelled this download."
    } else if has(&["unsupported url"]) {
        "Airfetch can't download from this website."
    } else if has(&[
        "sign in to confirm",
        "login required",
        "private video",
        "members-only",
        "this video is private",
        "requires authentication",
    ]) {
        "This video needs you to be signed in. Choose your browser in Settings › Browser."
    } else if has(&["http error 404", "not found", "does not exist"]) {
        "This link doesn't seem to exist any more."
    } else if has(&["video unavailable", "not available in your country", "geo restrict", "removed"]) {
        "This video isn't available."
    } else if has(&["requested format is not available"]) {
        "That quality isn't available for this video. Try a different quality in Settings."
    } else if has(&[
        "unable to download webpage",
        "timed out",
        "connection",
        "network is unreachable",
        "name or service not known",
        "getaddrinfo",
    ]) {
        "Couldn't reach the website. Check your internet connection."
    } else if has(&["no space left"]) {
        "Your disk is full."
    } else if has(&["permission denied"]) {
        "Airfetch couldn't save to your download folder."
    } else if has(&["exited with code"]) {
        "Something went wrong while downloading."
    } else {
        return raw.trim_start_matches("ERROR:").trim().to_string();
    };
    msg.to_string()
}

impl App {
    fn empty_state(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        let shortcut = super::onboarding::paste_shortcut();
        let folder = view.active_project().map(|p| super::widgets::pretty_path(&p.output_directory)).unwrap_or_default();
        ui.add_space((ui.available_height() / 2.0 - 150.0).max(30.0));
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(84.0, 84.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 42.0, p.accent.gamma_multiply(0.14));
            icons::paint_stroke(ui, "download", rect.shrink(22.0), p.accent, 2.2);
            ui.add_space(16.0);
            ui.label(RichText::new("Save your first video").font(egui::FontId::new(20.0, super::theme::bold())).color(p.text));
            ui.add_space(6.0);
            ui.label(
                RichText::new("Copy a link from YouTube, Vimeo, TikTok or thousands of other sites,\nthen paste it here.")
                    .size(13.0)
                    .color(p.text_dim),
            );
            ui.add_space(18.0);
            let ready = view.ytdlp_path.is_some();
            let label = if ready { "Paste Link" } else { "Getting ready…" };
            if super::widgets::pill_button(ui, p, Some("plus"), label, super::widgets::BtnKind::Primary, ready, 36.0).clicked() {
                self.paste_link();
            }
            ui.add_space(8.0);
            ui.label(RichText::new(format!("or press {shortcut}")).size(12.0).color(p.text_quiet));
            ui.add_space(28.0);
            let dir = view.active_project().map(|p| p.output_directory.clone()).unwrap_or_default();
            ui.horizontal(|ui| {
                let text = format!("Downloads are saved to {folder}");
                let max_text = (ui.available_width() - 140.0).clamp(120.0, 520.0);
                let tw = ui
                    .painter()
                    .layout_no_wrap(text.clone(), egui::FontId::proportional(12.0), p.text_dim)
                    .size()
                    .x
                    .min(max_text);
                ui.add_space(((ui.available_width() - tw - 96.0) / 2.0).max(0.0));
                ui.allocate_ui(vec2(tw, 16.0), |ui| {
                    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(p.text_dim)).truncate());
                });
                let open = ui.add(egui::Button::new(RichText::new("Open folder").size(12.0).color(p.accent)).frame(false));
                if open.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.push(move |_| {
                        platform::open_path(&dir);
                    });
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_read_as_plain_english() {
        assert_eq!(friendly_error("Cancelled by user"), "You cancelled this download.");
        assert!(friendly_error("ERROR: [youtube] abc: Sign in to confirm you're not a bot").contains("signed in"));
        assert!(friendly_error("ERROR: Unsupported URL: https://x").contains("can't download from this website"));
        assert!(friendly_error("ERROR: Unable to download webpage: HTTP Error 404: Not Found").contains("doesn't seem to exist"));
        assert_eq!(friendly_error("ERROR: something odd"), "something odd");
    }

    #[test]
    fn sizes_match_utils_js() {
        assert_eq!(format_size(0), "0.0 B");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(15 * 1024 * 1024), "15 MB");
    }

    #[test]
    fn text_on_artwork_has_a_dark_shadow() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let g = one_line(ui, "Title", FontId::proportional(13.0), Color32::WHITE, 200.0);
            draw_text(ui, pos2(10.0, 10.0), g, Color32::WHITE, true);
        });
        out.textures_delta.clear(); // Nothing is rendered here.
        let colors: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some(t.override_text_color) } else { None })
            .collect();
        assert_eq!(colors, [Some(Color32::from_black_alpha(150)), None]);
    }

    #[test]
    fn corner_inset_is_zero_mid_card() {
        assert_eq!(corner_inset(50.0, 100.0, 14.0), 0.0);
        assert!((corner_inset(0.0, 100.0, 14.0) - 14.0).abs() < 1e-4);
    }

    #[test]
    fn ramp_interpolates() {
        let pts = [(0.0, 1.0), (1.0, 0.0)];
        assert_eq!(ramp(-1.0, &pts), 1.0);
        assert_eq!(ramp(0.5, &pts), 0.5);
        assert_eq!(ramp(2.0, &pts), 0.0);
    }
}

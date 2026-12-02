//! Small custom widgets matching the Electron build's controls.

use egui::{
    Color32, CornerRadius, CursorIcon, FontId, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetText, pos2,
    vec2,
};

use super::icons;
use super::theme::{Palette, badge_color, semibold_size, status_label};

#[derive(Clone, Copy, Default)]
pub struct IconBtn {
    pub small: bool,
    /// Transparent at rest (the `plain` variant).
    pub plain: bool,
    pub disabled: bool,
    /// Icon colour override (e.g. the red cancel button).
    pub color: Option<Color32>,
}

/// `.icon-btn`: 28 px tall (24 small), icon 16 (14 small).
pub fn icon_btn(ui: &mut Ui, p: &Palette, icon: &str, title: &str, o: IconBtn) -> Response {
    let (h, pad, isz) = if o.small { (24.0, 6.0, 14.0) } else { (28.0, 8.0, 16.0) };
    let size = vec2(isz + pad * 2.0, h);
    let sense = if o.disabled { Sense::hover() } else { Sense::click() };
    let (rect, mut resp) = ui.allocate_exact_size(size, sense);
    let fill = if o.disabled {
        if o.plain { Color32::TRANSPARENT } else { p.bg3 }
    } else if resp.is_pointer_button_down_on() {
        p.pressed
    } else if resp.hovered() {
        if o.plain { p.subtle_hover } else { p.hover }
    } else if o.plain {
        Color32::TRANSPARENT
    } else {
        p.bg3
    };
    let stroke = if o.plain { Stroke::NONE } else { Stroke::new(1.0, p.border) };
    ui.painter().rect(rect, 8.0, fill, stroke, StrokeKind::Inside);
    let mut color = o.color.unwrap_or(p.text);
    if o.disabled {
        color = color.gamma_multiply(0.45);
    }
    icons::paint(ui, icon, Rect::from_center_size(rect.center(), Vec2::splat(isz)), color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !o.disabled, if title.is_empty() { icon } else { title }));
    if !title.is_empty() {
        resp = resp.on_hover_text(title);
    }
    if !o.disabled {
        resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    }
    resp
}

#[derive(Clone, Copy, PartialEq)]
pub enum BtnKind {
    Normal,
    Primary,
}

pub fn button_sized(ui: &mut Ui, p: &Palette, label: &str, kind: BtnKind, enabled: bool, size: f32) -> Response {
    let font = if kind == BtnKind::Primary { semibold_size(size) } else { FontId::proportional(size) };
    let text_color = match (kind, enabled) {
        (BtnKind::Primary, true) => Color32::WHITE,
        (BtnKind::Primary, false) => p.primary_disabled_text,
        (BtnKind::Normal, true) => p.text,
        (BtnKind::Normal, false) => p.text.gamma_multiply(0.45),
    };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, text_color);
    let size = galley.size() + vec2(20.0, 10.0);
    let (rect, resp) =
        ui.allocate_exact_size(vec2(size.x, size.y.max(26.0)), if enabled { Sense::click() } else { Sense::hover() });
    let down = enabled && resp.is_pointer_button_down_on();
    let hovered = enabled && resp.hovered();
    let (fill, stroke) = match kind {
        BtnKind::Primary => (
            if !enabled {
                p.primary_disabled
            } else if hovered || down {
                p.primary_hover
            } else {
                p.accent
            },
            Stroke::NONE,
        ),
        BtnKind::Normal => (
            if down {
                p.pressed
            } else if hovered {
                p.hover
            } else {
                p.bg3
            },
            Stroke::new(1.0, if enabled { p.border } else { p.border.gamma_multiply(0.45) }),
        ),
    };
    let fill = if kind == BtnKind::Normal && !enabled { fill.gamma_multiply(0.45) } else { fill };
    ui.painter().rect(rect, 8.0, fill, stroke, StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, text_color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

/// `.badge.<status>`: uppercase pill.
pub fn badge(ui: &mut Ui, status: &str) {
    let text = status_label(status).to_uppercase();
    let galley = ui.painter().layout_no_wrap(text, semibold_size(10.0), Color32::WHITE);
    let size = galley.size() + vec2(16.0, 4.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(255), badge_color(status));
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, Color32::WHITE);
}

/// Single-line text input in the app's style.
pub fn text_input(ui: &mut Ui, p: &Palette, value: &mut String, hint_text: &str, width: f32, enabled: bool) -> Response {
    let hint = WidgetText::from(RichText::new(hint_text).color(p.text_quiet));
    ui.add_enabled_ui(enabled, |ui| {
        super::menu::text_edit(ui, p, value, usize::MAX, |e| e.hint_text(hint).desired_width(width).margin(vec2(8.0, 4.0)))
    })
    .inner
}

/// Thin determinate progress bar.
pub fn progress_bar(ui: &mut Ui, p: &Palette, frac: f32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, p.bg3);
    let mut fill = rect;
    fill.set_width(rect.width() * frac.clamp(0.0, 1.0));
    ui.painter().rect_filled(fill, 3.0, p.accent);
}

/// The CSS spinner: a ring with an accent arc.
pub fn spinner(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
    let c = rect.center();
    let r = 11.5;
    ui.painter().circle_stroke(c, r, Stroke::new(3.0, p.border_strong));
    let t = ui.input(|i| i.time) as f32;
    let start = t * std::f32::consts::TAU / 0.8;
    let pts: Vec<_> = (0..=16)
        .map(|i| {
            let a = start + i as f32 / 16.0 * std::f32::consts::FRAC_PI_2;
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    ui.painter().add(egui::Shape::line(pts, Stroke::new(3.0, p.accent)));
    ui.ctx().request_repaint();
}

// ───────────────────────────────────────── redesign widgets ─────

/// A macOS-style on/off switch. Returns the new value when clicked.
pub fn switch(ui: &mut Ui, p: &Palette, on: bool, label: &str) -> Option<bool> {
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, on, label));
    let t = ui.ctx().animate_bool_with_time(resp.id, on, 0.12);
    let off_fill = if resp.hovered() { p.hover } else { p.border_strong };
    let fill = lerp_color(off_fill, p.accent, t);
    ui.painter().rect_filled(rect, CornerRadius::same(255), fill);
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t);
    ui.painter().circle_filled(pos2(x, rect.center().y + 0.5), 8.5, Color32::from_black_alpha(40));
    ui.painter().circle_filled(pos2(x, rect.center().y), 8.0, Color32::WHITE);
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    resp.clicked().then_some(!on)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// A button with an optional leading icon. `height` 28 for toolbars, 32
/// for sheet footers.
pub fn pill_button(
    ui: &mut Ui,
    p: &Palette,
    icon: Option<&str>,
    label: &str,
    kind: BtnKind,
    enabled: bool,
    height: f32,
) -> Response {
    let font = if kind == BtnKind::Primary { semibold_size(13.0) } else { FontId::proportional(13.0) };
    let text_color = match (kind, enabled) {
        (BtnKind::Primary, true) => Color32::WHITE,
        (BtnKind::Primary, false) => p.primary_disabled_text,
        (BtnKind::Normal, true) => p.text,
        (BtnKind::Normal, false) => p.text_quiet,
    };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, text_color);
    let icon_w = if icon.is_some() { 14.0 + 6.0 } else { 0.0 };
    let pad = if height >= 32.0 { 16.0 } else { 12.0 };
    let size = vec2(pad * 2.0 + icon_w + galley.size().x, height);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let (hovered, down) = (enabled && resp.hovered(), enabled && resp.is_pointer_button_down_on());
    let (fill, stroke) = match kind {
        BtnKind::Primary => (
            if !enabled {
                p.primary_disabled
            } else if hovered || down {
                p.primary_hover
            } else {
                p.accent
            },
            Stroke::NONE,
        ),
        BtnKind::Normal => (
            if down {
                p.pressed
            } else if hovered {
                p.hover
            } else {
                p.bg3
            },
            Stroke::new(1.0, p.border),
        ),
    };
    ui.painter().rect(rect, 8.0, fill, stroke, StrokeKind::Inside);
    let mut x = rect.left() + pad;
    if let Some(icon) = icon {
        icons::paint_stroke(ui, icon, Rect::from_min_size(pos2(x, rect.center().y - 7.0), Vec2::splat(14.0)), text_color, 2.2);
        x += icon_w;
    }
    ui.painter().galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, text_color);
    if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

/// Segmented control with icon + label per option. Returns the clicked value.
pub fn segmented_labeled<'a>(ui: &mut Ui, p: &Palette, value: &str, options: &[(&'a str, &str, &str)]) -> Option<&'a str> {
    let font = FontId::proportional(12.5);
    let widths: Vec<f32> = options
        .iter()
        .map(|(_, label, _)| {
            12.0 + 14.0 + 6.0 + ui.painter().layout_no_wrap(label.to_string(), font.clone(), p.text).size().x + 12.0
        })
        .collect();
    let total = vec2(widths.iter().sum::<f32>() + 2.0 * (options.len() as f32 - 1.0) + 4.0, 28.0);
    let (rect, _) = ui.allocate_exact_size(total, Sense::hover());
    ui.painter().rect_filled(rect, 8.0, p.bg3);
    let mut x = rect.left() + 2.0;
    let mut clicked = None;
    for ((val, label, icon), w) in options.iter().zip(widths) {
        let r = Rect::from_min_size(pos2(x, rect.top() + 2.0), vec2(w, 24.0));
        x += w + 2.0;
        let resp = ui.interact(r, ui.scope_id().with(("segl", *val)), Sense::click());
        let active = *val == value;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, *label));
        let fill = if active {
            p.selected
        } else if resp.hovered() {
            p.subtle_hover
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(r, 6.0, fill);
        let color = if active || resp.hovered() { p.text } else { p.text_dim };
        icons::paint(ui, icon, Rect::from_min_size(pos2(r.left() + 12.0, r.center().y - 7.0), Vec2::splat(14.0)), color);
        let g = ui.painter().layout_no_wrap(label.to_string(), font.clone(), color);
        ui.painter().galley(pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0), g, color);
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            clicked = Some(*val);
        }
    }
    clicked
}

/// Large title + one-line description at the top of a settings page.
pub fn page_header(ui: &mut Ui, p: &Palette, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).font(FontId::new(20.0, super::theme::bold())).color(p.text));
    ui.add_space(2.0);
    ui.label(RichText::new(subtitle).size(12.5).color(p.text_dim));
    ui.add_space(14.0);
}

/// Small caption above a group ("VIDEO", "AUDIO"…).
pub fn group_title(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).font(semibold_size(12.0)).color(p.text_dim));
    ui.add_space(2.0);
}

/// A System-Settings-style group: rows on a rounded panel, hairlines between.
pub struct Group<'p> {
    p: &'p Palette,
    rows: usize,
}

pub fn group(ui: &mut Ui, p: &Palette, add: impl FnOnce(&mut Ui, &mut Group<'_>)) {
    egui::Frame::new().fill(p.bg2).stroke(Stroke::new(1.0, p.border)).corner_radius(10.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut g = Group { p, rows: 0 };
        add(ui, &mut g);
    });
    ui.add_space(14.0);
}

impl Group<'_> {
    fn separator(&mut self, ui: &mut Ui) {
        if self.rows > 0 {
            let r = ui.available_rect_before_wrap();
            ui.painter().hline(r.left() + 14.0..=r.right() - 14.0, r.top(), Stroke::new(1.0, self.p.border));
        }
        self.rows += 1;
    }

    /// Label (and optional caption) on the left, `control` right-aligned.
    pub fn row(&mut self, ui: &mut Ui, label: &str, caption: Option<&str>, control: impl FnOnce(&mut Ui)) {
        self.separator(ui);
        let p = self.p;
        let width = ui.available_width();
        let pad = vec2(14.0, 10.0);
        let right_w = (width * 0.48).min(280.0);
        let text_w = width - right_w - pad.x * 2.0 - 12.0;
        let wrap = |text: &str, font: FontId, color: Color32| {
            let mut job = egui::text::LayoutJob::single_section(text.to_string(), egui::TextFormat::simple(font, color));
            job.wrap.max_width = text_w.max(40.0);
            ui.painter().layout_job(job)
        };
        let lg = wrap(label, FontId::proportional(13.0), p.text);
        let cg = caption.map(|c| wrap(c, FontId::proportional(11.5), p.text_dim));
        let text_h = lg.size().y + cg.as_ref().map(|g| g.size().y + 2.0).unwrap_or(0.0);
        let h = text_h.max(28.0) + pad.y * 2.0;
        let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
        let mut y = rect.center().y - text_h / 2.0;
        let lh = lg.size().y;
        ui.painter().galley(pos2(rect.left() + pad.x, y), lg, p.text);
        y += lh + 2.0;
        if let Some(cg) = cg {
            ui.painter().galley(pos2(rect.left() + pad.x, y), cg, p.text_dim);
        }
        let ctrl =
            Rect::from_min_max(pos2(rect.right() - pad.x - right_w, rect.top()), pos2(rect.right() - pad.x, rect.bottom()));
        let mut child =
            ui.new_child(egui::UiBuilder::new().max_rect(ctrl).layout(egui::Layout::right_to_left(egui::Align::Center)));
        child.spacing_mut().item_spacing.x = 8.0;
        control(&mut child);
    }

    /// A full-width row for custom content.
    pub fn full(&mut self, ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
        self.separator(ui);
        egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            add(ui);
        });
    }
}

/// `~/Downloads/Airfetch`-style display of a path.
pub fn pretty_path(path: &str) -> String {
    let home = crate::core::home_dir().to_string_lossy().into_owned();
    match path.strip_prefix(&home) {
        Some(rest) if !home.is_empty() && home != "/" => format!("~{rest}"),
        _ => path.to_string(),
    }
}

/// Folder icon + shortened path, truncated to `width`.
pub fn path_chip(ui: &mut Ui, p: &Palette, path: &str, width: f32) {
    let text = if path.is_empty() { "Not set".to_string() } else { pretty_path(path) };
    let font = FontId::proportional(12.5);
    let mut job = egui::text::LayoutJob::single_section(text, egui::TextFormat::simple(font, p.text_dim));
    job.wrap = egui::text::TextWrapping::truncate_at_width(width - 22.0);
    let g = ui.painter().layout_job(job);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 22.0, 20.0), Sense::hover());
    icons::paint(ui, "folder", Rect::from_min_size(pos2(rect.left(), rect.center().y - 7.0), Vec2::splat(14.0)), p.text_dim);
    ui.painter().galley(pos2(rect.left() + 20.0, rect.center().y - g.size().y / 2.0), g, p.text_dim);
    resp.on_hover_text(path);
}

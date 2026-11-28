//! Small custom widgets matching the Electron build's controls.

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetText,
    pos2, vec2,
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

/// `button` / `button.primary`.
pub fn button(ui: &mut Ui, p: &Palette, label: &str, kind: BtnKind, enabled: bool) -> Response {
    button_sized(ui, p, label, kind, enabled, 13.0)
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

/// `.segmented` with icon-only options. Returns the clicked value.
pub fn segmented<'a>(ui: &mut Ui, p: &Palette, value: &str, options: &[(&'a str, &str, &str)], small: bool) -> Option<&'a str> {
    let pad = if small { vec2(8.0, 3.0) } else { vec2(10.0, 4.0) };
    let btn = vec2(16.0 + pad.x * 2.0, 16.0 + pad.y * 2.0);
    let total = vec2(btn.x * options.len() as f32 + 2.0 * (options.len() as f32 - 1.0) + 4.0, btn.y + 4.0);
    let (rect, _) = ui.allocate_exact_size(total, Sense::hover());
    ui.painter().rect_filled(rect, 8.0, p.bg3);
    let mut clicked = None;
    for (i, (val, label, icon)) in options.iter().enumerate() {
        let min = rect.min + vec2(2.0 + i as f32 * (btn.x + 2.0), 2.0);
        let r = Rect::from_min_size(min, btn);
        let resp = ui.interact(r, ui.scope_id().with(("seg", *val)), Sense::click()).on_hover_text(*label);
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
        icons::paint(ui, icon, Rect::from_center_size(r.center(), Vec2::splat(16.0)), color);
        if resp.clicked() {
            clicked = Some(*val);
        }
    }
    clicked
}

/// A checkbox row (`Toggle.vue`). Returns the new value when clicked.
pub fn toggle(ui: &mut Ui, p: &Palette, value: bool, label: &str) -> Option<bool> {
    let font = FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, p.text);
    let size = vec2(16.0 + 8.0 + galley.size().x, 22.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, value, label));
    let box_rect = Rect::from_min_size(pos2(rect.min.x, rect.center().y - 8.0), Vec2::splat(16.0));
    let (fill, stroke) = if value {
        (p.accent, Stroke::NONE)
    } else {
        (if resp.hovered() { p.hover } else { p.bg3 }, Stroke::new(1.0, p.border_strong))
    };
    ui.painter().rect(box_rect, 4.0, fill, stroke, StrokeKind::Inside);
    if value {
        icons::paint_stroke(ui, "check", box_rect.shrink(2.0), Color32::WHITE, 3.0);
    }
    ui.painter().galley(pos2(box_rect.max.x + 8.0, rect.center().y - galley.size().y / 2.0), galley, p.text);
    resp.clicked().then_some(!value)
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

/// A `.row` in settings: dim 130 px label, then the controls.
pub fn settings_row(ui: &mut Ui, p: &Palette, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        let (rect, _) = ui.allocate_exact_size(vec2(130.0, 20.0), Sense::hover());
        if !label.is_empty() {
            ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, label, FontId::proportional(12.0), p.text_dim);
        }
        add(ui);
    });
    ui.add_space(4.0);
}

/// `.settings-body h3`: small uppercase section title.
pub fn section_title(ui: &mut Ui, p: &Palette, text: &str, first: bool) {
    if !first {
        ui.add_space(14.0);
    }
    ui.label(RichText::new(text.to_uppercase()).font(semibold_size(12.0)).color(p.text_dim).extra_letter_spacing(0.6));
    ui.add_space(2.0);
}

/// `.row > code`: a read-only path box.
pub fn code_box(ui: &mut Ui, p: &Palette, text: &str, width: f32) {
    let frame = egui::Frame::new().fill(p.bg3).corner_radius(6.0).inner_margin(egui::Margin::symmetric(8, 4));
    frame.show(ui, |ui| {
        ui.set_width(width);
        ui.add(egui::Label::new(RichText::new(text).monospace().size(11.0).color(p.text)).truncate());
    });
}

pub fn hint(ui: &mut Ui, p: &Palette, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).size(12.0).color(p.text_dim));
}

/// Single-line text input in the app's style.
pub fn text_input(ui: &mut Ui, p: &Palette, value: &mut String, hint_text: &str, width: f32, enabled: bool) -> Response {
    let edit = egui::TextEdit::singleline(value)
        .hint_text(WidgetText::from(RichText::new(hint_text).color(p.text_quiet)))
        .desired_width(width)
        .margin(vec2(8.0, 4.0));
    ui.add_enabled(enabled, edit)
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

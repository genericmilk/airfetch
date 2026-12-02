//! Right-click and "More" menus, and the Cut/Copy/Paste menu on text fields.

use egui::text::{CCursor, CCursorRange};
use egui::{FontId, Popup, Rect, Response, Sense, Stroke, TextEdit, Ui, Vec2, pos2, vec2};

use super::icons;
use super::theme::Palette;
use crate::core::platform;

const ITEM_H: f32 = 28.0;
const PAD: f32 = 8.0;
const ICON: f32 = 14.0;

/// "⌘V" on macOS, "Ctrl+V" elsewhere.
pub fn cmd(key: &str) -> String {
    if crate::core::platform() == "darwin" { format!("⌘{key}") } else { format!("Ctrl+{key}") }
}

/// Menu opened by right-clicking `resp`.
pub fn context(resp: &Response, width: f32, add: impl FnOnce(&mut Ui)) {
    show(Popup::context_menu(resp), width, add);
}

/// Menu opened by clicking the button `resp`.
pub fn button(resp: &Response, width: f32, add: impl FnOnce(&mut Ui)) {
    show(Popup::menu(resp).gap(4.0), width, add);
}

fn show(popup: Popup<'_>, width: f32, add: impl FnOnce(&mut Ui)) {
    let style = popup.ctx().global_style();
    popup.frame(egui::Frame::popup(&style).inner_margin(5).corner_radius(10)).show(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
        add(ui);
    });
}

/// One menu entry.
#[derive(Clone, Copy)]
pub struct Item<'a> {
    label: &'a str,
    icon: Option<&'a str>,
    shortcut: &'a str,
    destructive: bool,
    enabled: bool,
}

impl<'a> Item<'a> {
    pub fn new(label: &'a str) -> Self {
        Self { label, icon: None, shortcut: "", destructive: false, enabled: true }
    }

    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn shortcut(mut self, shortcut: &'a str) -> Self {
        self.shortcut = shortcut;
        self
    }

    /// Red: this throws something away.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Draw the entry. Returns true (and closes the menu) when chosen.
    pub fn show(self, ui: &mut Ui, p: &Palette) -> bool {
        let sense = if self.enabled { Sense::click() } else { Sense::hover() };
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ITEM_H), sense);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, self.enabled, self.label));
        let strong = if self.destructive { p.red } else { p.text };
        let (text, dim) = match (self.enabled, self.destructive) {
            (true, true) => (strong, strong),
            (true, false) => (strong, p.text_dim),
            (false, _) => (strong.gamma_multiply(0.4), p.text_quiet.gamma_multiply(0.6)),
        };
        if self.enabled && (resp.hovered() || resp.has_focus()) {
            let fill = if self.destructive { p.red.gamma_multiply(0.16) } else { p.hover };
            ui.painter().rect_filled(rect, 6.0, fill);
        }
        let mut x = rect.left() + PAD;
        if let Some(icon) = self.icon {
            let r = Rect::from_min_size(pos2(x, rect.center().y - ICON / 2.0), Vec2::splat(ICON));
            icons::paint(ui, icon, r, dim);
            x += ICON + PAD;
        }
        let label = ui.painter().layout_no_wrap(self.label.to_string(), FontId::proportional(13.0), text);
        ui.painter().galley(pos2(x, rect.center().y - label.size().y / 2.0), label, text);
        if !self.shortcut.is_empty() {
            let g = ui.painter().layout_no_wrap(self.shortcut.to_string(), FontId::proportional(12.0), p.text_quiet);
            let at = pos2(rect.right() - PAD - g.size().x, rect.center().y - g.size().y / 2.0);
            ui.painter().galley(at, g, p.text_quiet);
        }
        let clicked = self.enabled && resp.clicked();
        if clicked {
            ui.close();
        }
        clicked
    }
}

/// A thin line between groups of entries.
pub fn separator(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    let r = rect.shrink2(vec2(PAD, 0.0));
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, p.border));
}

#[derive(Clone, Copy, PartialEq)]
enum Edit {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// A single-line text field with a Cut/Copy/Paste right-click menu. `build`
/// styles the field. `changed()` also covers edits made from the menu.
pub fn text_edit(
    ui: &mut Ui,
    p: &Palette,
    value: &mut String,
    char_limit: usize,
    build: impl for<'t> FnOnce(TextEdit<'t>) -> TextEdit<'t>,
) -> Response {
    let mut out = build(TextEdit::singleline(value).char_limit(char_limit)).show(ui);
    let mut resp = out.response.response;
    let ctx = ui.ctx().clone();

    // egui drops the selection on any mouse press and on losing focus. Keep
    // it through the right-click and while the menu is open, so there is
    // still something to cut or copy.
    let keep = resp.id.with("selection");
    let right = ui.input(|i| {
        let b = egui::PointerButton::Secondary;
        i.pointer.button_pressed(b) || i.pointer.button_down(b) || i.pointer.button_released(b)
    });
    let range = out.state.cursor.char_range();
    if (right && resp.contains_pointer()) || resp.context_menu_opened() {
        let kept: Option<CCursorRange> = ctx.data(|d| d.get_temp(keep));
        if let Some(r) = kept.filter(|r| !r.is_empty()) {
            out.state.cursor.set_char_range(Some(r));
            out.state.clone().store(&ctx, resp.id);
        }
    } else if let Some(r) = range {
        ctx.data_mut(|d| d.insert_temp(keep, r));
    }

    let range = out.state.cursor.char_range();
    let len = value.chars().count();
    let sel = range.map_or(len..len, |r| {
        let (a, b) = (usize::from(r.primary.index).min(len), usize::from(r.secondary.index).min(len));
        a.min(b)..a.max(b)
    });

    let mut chosen = None;
    context(&resp, 170.0, |ui| {
        let some = !sel.is_empty();
        let mut entry = |ui: &mut Ui, label, key, enabled, edit| {
            if Item::new(label).shortcut(&cmd(key)).enabled(enabled).show(ui, p) {
                chosen = Some(edit);
            }
        };
        entry(ui, "Cut", "X", some, Edit::Cut);
        entry(ui, "Copy", "C", some, Edit::Copy);
        entry(ui, "Paste", "V", true, Edit::Paste);
        separator(ui, p);
        entry(ui, "Select All", "A", len > 0, Edit::SelectAll);
    });

    if let Some(edit) = chosen {
        let insert = if edit == Edit::Paste { platform::read_clipboard() } else { String::new() };
        if matches!(edit, Edit::Cut | Edit::Copy) {
            ctx.copy_text(value.chars().skip(sel.start).take(sel.len()).collect());
        }
        let cursor = match edit {
            Edit::SelectAll => CCursorRange::two(CCursor::new(0), CCursor::new(len)),
            Edit::Copy => CCursorRange::two(CCursor::new(sel.start), CCursor::new(sel.end)),
            // With an empty clipboard, pasting must not eat the selection.
            Edit::Paste if insert.is_empty() => CCursorRange::two(CCursor::new(sel.start), CCursor::new(sel.end)),
            Edit::Cut | Edit::Paste => {
                let end = splice(value, sel, &insert, char_limit);
                resp.mark_changed();
                CCursorRange::one(CCursor::new(end))
            }
        };
        out.state.cursor.set_char_range(Some(cursor));
        out.state.store(&ctx, resp.id);
        ctx.data_mut(|d| d.insert_temp(keep, cursor));
        resp.request_focus();
    }
    resp
}

/// Replace the characters in `sel` with `insert` as one line, keeping `value`
/// within `limit` characters. Returns where the cursor ends up.
fn splice(value: &mut String, sel: std::ops::Range<usize>, insert: &str, limit: usize) -> usize {
    let len = value.chars().count();
    let room = limit.saturating_sub(len - sel.len());
    let insert: String =
        insert.trim_end_matches(['\r', '\n']).replace("\r\n", " ").replace(['\r', '\n'], " ").chars().take(room).collect();
    let added = insert.chars().count();
    let head: String = value.chars().take(sel.start).collect();
    let tail: String = value.chars().skip(sel.end).collect();
    *value = format!("{head}{insert}{tail}");
    sel.start + added
}

#[cfg(test)]
mod tests {
    use super::splice;

    #[test]
    fn splice_replaces_characters_not_bytes() {
        let mut s = "a–é–b".to_string();
        assert_eq!(splice(&mut s, 1..4, "ü\n", usize::MAX), 2);
        assert_eq!(s, "aüb");
    }

    #[test]
    fn splice_flattens_lines_and_respects_the_limit() {
        let mut s = "ab".to_string();
        assert_eq!(splice(&mut s, 1..1, "x\r\ny", 4), 3);
        assert_eq!(s, "ax b");
    }
}

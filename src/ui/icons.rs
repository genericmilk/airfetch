//! Stroke icons (the Electron build's icons.js) rendered as tinted SVGs, and
//! the bundled raster assets (app and browser icons).

use egui::{Color32, Image, ImageSource, Rect, Ui, Vec2};

fn body(name: &str) -> &'static str {
    match name {
        "plus" => r#"<path d="M12 5v14M5 12h14"/>"#,
        "folder" => r#"<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7z"/>"#,
        "gear" => {
            r#"<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 0 1-4 0v-.1a1.7 1.7 0 0 0-1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 0 1 0-4h.1a1.7 1.7 0 0 0 1.5-1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 0 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 0 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>"#
        }
        "film" => r#"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M7 4v16M17 4v16M3 9h4M17 9h4M3 15h4M17 15h4"/>"#,
        "music" => r#"<path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>"#,
        "search" => r#"<circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/>"#,
        "more" => {
            r#"<circle cx="5" cy="12" r="1.4" fill="white" stroke="none"/><circle cx="12" cy="12" r="1.4" fill="white" stroke="none"/><circle cx="19" cy="12" r="1.4" fill="white" stroke="none"/>"#
        }
        "x" => r#"<path d="M6 6l12 12M18 6L6 18"/>"#,
        "warn" => r#"<path d="M12 3 2 21h20L12 3z"/><path d="M12 10v5M12 18h.01"/>"#,
        "download" => r#"<path d="M12 3v13M7 11l5 5 5-5M5 21h14"/>"#,
        "key" => r#"<circle cx="8" cy="14" r="4"/><path d="m11 11 10-10M18 4l2 2M15 7l2 2"/>"#,
        "tag" => {
            r#"<path d="M20 11.5 12.5 4H4v8.5L11.5 20a2 2 0 0 0 2.8 0l5.7-5.7a2 2 0 0 0 0-2.8z"/><circle cx="8" cy="8" r="1.3" fill="white" stroke="none"/>"#
        }
        "globe" => r#"<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/>"#,
        "info" => r#"<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>"#,
        "play" => r#"<path d="M7 5v14l12-7z" fill="white" stroke="none"/>"#,
        "pause" => {
            r#"<rect x="6" y="5" width="4" height="14" rx="1" fill="white" stroke="none"/><rect x="14" y="5" width="4" height="14" rx="1" fill="white" stroke="none"/>"#
        }
        "stop" => r#"<rect x="6" y="6" width="12" height="12" rx="2" fill="white" stroke="none"/>"#,
        "check" => r#"<path d="m5 12 5 5 9-11"/>"#,
        "retry" => r#"<path d="M21 12a9 9 0 1 1-3-6.7"/><path d="M21 3v6h-6"/>"#,
        "sliders" => {
            r#"<path d="M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M20 18h0"/><circle cx="16" cy="6" r="2"/><circle cx="10" cy="12" r="2"/><circle cx="18" cy="18" r="2"/>"#
        }
        "file" => r#"<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5"/>"#,
        "chevron" => r#"<path d="m6 9 6 6 6-6"/>"#,
        "pencil" => r#"<path d="M17 3a2.8 2.8 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5Z"/>"#,
        "copy" => {
            r#"<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15H4a1 1 0 0 1-1-1V5a2 2 0 0 1 2-2h9a1 1 0 0 1 1 1v1"/>"#
        }
        "link" => {
            r#"<path d="M10 13.5a4.5 4.5 0 0 0 6.6.4l3-3a4.5 4.5 0 0 0-6.4-6.4l-1.6 1.6"/><path d="M14 10.5a4.5 4.5 0 0 0-6.6-.4l-3 3a4.5 4.5 0 0 0 6.4 6.4l1.6-1.6"/>"#
        }
        "trash" => r#"<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5"/>"#,
        _ => "",
    }
}

/// A white SVG of the icon, tinted at paint time.
pub fn source(name: &str, stroke: f32) -> ImageSource<'static> {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="48" height="48" fill="none" stroke="white" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
        body(name)
    );
    ImageSource::Bytes { uri: format!("bytes://icon/{name}-{stroke}.svg").into(), bytes: svg.into_bytes().into() }
}

pub fn paint(ui: &Ui, name: &str, rect: Rect, color: Color32) {
    paint_stroke(ui, name, rect, color, 1.8);
}

pub fn paint_stroke(ui: &Ui, name: &str, rect: Rect, color: Color32, stroke: f32) {
    Image::new(source(name, stroke)).tint(color).paint_at(ui, rect);
}

/// Allocate and paint an icon inline.
pub fn show(ui: &mut Ui, name: &str, size: f32, color: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    paint(ui, name, rect, color);
    resp
}

pub fn show_stroke(ui: &mut Ui, name: &str, size: f32, color: Color32, stroke: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    paint_stroke(ui, name, rect, color, stroke);
    resp
}

pub const APP_ICON_PNG: &[u8] = include_bytes!("../../assets/app-icon.png");

pub fn app_icon() -> ImageSource<'static> {
    ImageSource::Bytes { uri: "bytes://app-icon.png".into(), bytes: APP_ICON_PNG.into() }
}

macro_rules! browser_png {
    ($($id:literal),* $(,)?) => {
        pub fn browser(id: &str) -> Option<ImageSource<'static>> {
            let bytes: &'static [u8] = match id {
                $($id => include_bytes!(concat!("../../assets/browsers/", $id, ".png")),)*
                _ => return None,
            };
            Some(ImageSource::Bytes { uri: format!("bytes://browser/{id}.png").into(), bytes: bytes.into() })
        }
    };
}

browser_png!("arc", "brave", "chrome", "chromeCanary", "chromium", "dia", "edge", "firefox", "opera", "safari", "vivaldi");

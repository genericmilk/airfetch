//! Colours and type, mirrored from the Electron build's styles.css tokens.

use egui::epaint::text::VariationCoords;
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, FontTweak, TextStyle};

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub bg2: Color32,
    pub bg3: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_quiet: Color32,
    pub accent: Color32,
    pub green: Color32,
    pub orange: Color32,
    pub red: Color32,
    pub chrome: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub selected: Color32,
    pub subtle_hover: Color32,
    pub primary_hover: Color32,
    pub primary_disabled: Color32,
    pub primary_disabled_text: Color32,
    pub scrim: Color32,
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, (a * 255.0).round() as u8)
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: hex(0x18181b),
            bg2: hex(0x222226),
            bg3: hex(0x2b2b30),
            border: rgba(255, 255, 255, 0.08),
            border_strong: rgba(255, 255, 255, 0.14),
            text: hex(0xebebed),
            text_dim: hex(0xa0a0a6),
            text_quiet: hex(0x6e6e75),
            accent: hex(0xff006e),
            green: hex(0x32d74b),
            orange: hex(0xff9f0a),
            red: hex(0xff453a),
            chrome: hex(0x1c1c20),
            hover: hex(0x34343a),
            pressed: hex(0x3d3d44),
            selected: hex(0x4a4a50),
            subtle_hover: rgba(255, 255, 255, 0.06),
            primary_hover: hex(0xff2e88),
            primary_disabled: hex(0x38383e),
            primary_disabled_text: hex(0x7a7a82),
            scrim: rgba(0, 0, 0, 0.55),
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            bg: hex(0xf5f5f7),
            bg2: hex(0xffffff),
            bg3: hex(0xeaeaee),
            border: rgba(0, 0, 0, 0.10),
            border_strong: rgba(0, 0, 0, 0.18),
            text: hex(0x1d1d20),
            text_dim: hex(0x606068),
            text_quiet: hex(0x76767e),
            accent: hex(0xe0005f),
            green: hex(0x197a30),
            orange: hex(0x975000),
            red: hex(0xc52b23),
            chrome: hex(0xededf0),
            hover: hex(0xdcdce2),
            pressed: hex(0xcfcfd6),
            selected: hex(0xffffff),
            subtle_hover: rgba(0, 0, 0, 0.06),
            primary_hover: hex(0xc70054),
            primary_disabled: hex(0xe2e2e7),
            primary_disabled_text: hex(0x8e8e95),
            scrim: rgba(0, 0, 0, 0.22),
        }
    }

    pub fn for_dark(dark: bool) -> Self {
        if dark { Self::dark() } else { Self::light() }
    }
}

/// Status badge fill (`.badge.<status>`).
pub fn badge_color(status: &str) -> Color32 {
    match status {
        "running" => rgba(10, 132, 255, 0.85),
        "merging" | "paused" => rgba(255, 159, 10, 0.85),
        "finished" => rgba(50, 215, 75, 0.85),
        "failed" => rgba(255, 69, 58, 0.85),
        _ => rgba(142, 142, 147, 0.85),
    }
}

pub fn status_label(status: &str) -> &str {
    match status {
        "queued" => "Queued",
        "running" => "Downloading",
        "merging" => "Processing",
        "paused" => "Paused",
        "finished" => "Finished",
        "failed" => "Failed",
        "cancelled" => "Cancelled",
        other => other,
    }
}

/// Font family for semibold text (SF Pro at weight 600 on macOS).
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn semibold_size(size: f32) -> FontId {
    FontId::new(size, semibold())
}

/// SF Pro / SF Mono on macOS (variable fonts at the weights the CSS used),
/// egui's bundled fonts elsewhere and as glyph fallback.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback_prop = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let fallback_mono = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();

    let mut prop = Vec::new();
    let mut semi = Vec::new();
    let mut heavy = Vec::new();
    let mut mono = Vec::new();
    let read = |p: &str| std::fs::read(p).ok();
    if cfg!(target_os = "macos")
        && let Some(sf) = read("/System/Library/Fonts/SFNS.ttf")
    {
        let blob: std::sync::Arc<Vec<u8>> = std::sync::Arc::new(sf);
        // SF's default optical size (28) is the tightly spaced headline cut,
        // right for the 20+ pt bold titles only; 17 is the wider cut meant
        // for small text. macOS doesn't hint its text either.
        for (name, weight, optical_size, list) in [
            ("sf-regular", 400.0, 17.0, &mut prop),
            ("sf-semibold", 600.0, 17.0, &mut semi),
            ("sf-bold", 700.0, 28.0, &mut heavy),
        ] {
            let coords = VariationCoords::new([(b"wght", weight), (b"opsz", optical_size)]);
            let tweak = FontTweak { coords, hinting: Some(false), ..Default::default() };
            fonts.font_data.insert(name.into(), std::sync::Arc::new(FontData::from_blob(blob.clone(), 0).tweak(tweak)));
            list.push(name.to_string());
        }
        if let Some(m) = read("/System/Library/Fonts/SFNSMono.ttf") {
            // SF Mono's default weight is Light.
            let coords = VariationCoords::new([(b"wght", 400.0)]);
            let tweak = FontTweak { coords, hinting: Some(false), ..Default::default() };
            fonts.font_data.insert("sf-mono".into(), std::sync::Arc::new(FontData::from_owned(m).tweak(tweak)));
            mono.push("sf-mono".to_string());
        }
    }
    prop.extend(fallback_prop.iter().cloned());
    semi.extend(fallback_prop.iter().cloned());
    heavy.extend(fallback_prop.iter().cloned());
    mono.extend(fallback_mono.iter().cloned());
    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(semibold(), semi);
    fonts.families.insert(bold(), heavy);
    fonts.families.insert(FontFamily::Monospace, mono);
    ctx.set_fonts(fonts);
}

/// Base visuals for one theme; widgets are mostly custom-painted on top.
pub fn visuals(p: &Palette) -> egui::Visuals {
    let mut v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = p.bg2;
    v.window_stroke = egui::Stroke::new(1.0, p.border_strong);
    v.window_corner_radius = 16.into();
    v.menu_corner_radius = 12.into();
    v.extreme_bg_color = p.bg3;
    v.faint_bg_color = p.bg3;
    v.override_text_color = Some(p.text);
    v.selection.bg_fill = p.accent.gamma_multiply(0.45);
    v.selection.stroke = egui::Stroke::new(1.0, Color32::WHITE);
    v.hyperlink_color = p.accent;
    let w = &mut v.widgets;
    for (state, fill) in [(&mut w.inactive, p.bg3), (&mut w.hovered, p.hover), (&mut w.active, p.pressed), (&mut w.open, p.hover)]
    {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = egui::Stroke::new(1.0, p.border);
        state.corner_radius = 8.into();
        state.fg_stroke.color = p.text;
    }
    w.noninteractive.bg_stroke = egui::Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke.color = p.text;
    w.noninteractive.corner_radius = 8.into();
    v
}

pub fn style(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Body, FontId::proportional(13.0)),
            (TextStyle::Button, FontId::proportional(13.0)),
            (TextStyle::Heading, FontId::new(17.0, semibold())),
            (TextStyle::Monospace, FontId::monospace(11.5)),
        ]
        .into();
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.interact_size.y = 26.0;
        s.interaction.selectable_labels = false;
    });
}

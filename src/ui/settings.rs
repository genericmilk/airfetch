//! Settings sheet: General, Cookies, Format, Processing, Network, About.

use egui::{Align, Color32, ComboBox, DragValue, Layout, RichText, Stroke, Ui, vec2};

use super::theme::{Palette, bold};
use super::view::View;
use super::widgets::{
    BtnKind, IconBtn, button, code_box, hint, icon_btn, section_title, segmented, settings_row, text_input, toggle,
};
use super::{App, Tab, icons, onboarding};
use crate::core::args::browser_label;
use crate::core::model::{AppUpdateStatus, Options, Prefs};
use crate::core::platform;

const TABS: [(Tab, &str, &str); 6] = [
    (Tab::General, "General", "gear"),
    (Tab::Cookies, "Cookies", "key"),
    (Tab::Format, "Format", "film"),
    (Tab::Processing, "Processing", "tag"),
    (Tab::Network, "Network", "globe"),
    (Tab::About, "About", "info"),
];

pub const SELECTABLE_BROWSERS: [&str; 11] =
    ["safari", "chrome", "chromeCanary", "arc", "dia", "firefox", "edge", "brave", "vivaldi", "opera", "chromium"];

const VIDEO_QUALITIES: [(&str, &str); 8] = [
    ("best", "Best available"),
    ("q2160", "2160p (4K)"),
    ("q1440", "1440p (2K)"),
    ("q1080", "1080p (Full HD)"),
    ("q720", "720p (HD)"),
    ("q480", "480p"),
    ("q360", "360p"),
    ("worst", "Worst (smallest)"),
];
const VIDEO_CONTAINERS: [(&str, &str); 4] = [("mp4", "MP4"), ("mkv", "MKV"), ("webm", "WEBM"), ("mov", "MOV")];
const AUDIO_FORMATS: [(&str, &str); 9] = [
    ("best", "Best (no re-encode)"),
    ("mp3", "MP3"),
    ("m4a", "M4A"),
    ("aac", "AAC"),
    ("opus", "OPUS"),
    ("flac", "FLAC"),
    ("wav", "WAV"),
    ("vorbis", "VORBIS"),
    ("alac", "ALAC"),
];
const RECODE_FORMATS: [(&str, &str); 8] = [
    ("none", "No re-encoding"),
    ("mp4", "MP4"),
    ("mkv", "MKV"),
    ("mov", "MOV"),
    ("avi", "AVI"),
    ("webm", "WEBM"),
    ("flv", "FLV"),
    ("gif", "GIF"),
];
const MODES: [(&str, &str, &str); 2] = [("video", "Video", "film"), ("audio", "Audio", "music")];
const FIELD_W: f32 = 360.0;

fn select(ui: &mut Ui, id: &str, value: &str, options: &[(&str, &str)]) -> Option<String> {
    let label = options.iter().find(|(v, _)| *v == value).map(|(_, l)| *l).unwrap_or(value);
    let mut out = None;
    ComboBox::from_id_salt(id).selected_text(label).width(FIELD_W).show_ui(ui, |ui| {
        for (v, l) in options {
            if ui.selectable_label(*v == value, *l).clicked() {
                out = Some(v.to_string());
            }
        }
    });
    out
}

impl App {
    fn set_default(&mut self, f: impl FnOnce(&mut Options) + 'static) {
        self.push(move |a| a.core.lock().update_defaults(f));
    }

    fn set_pref(&mut self, f: impl FnOnce(&mut Prefs) + 'static) {
        self.push(move |a| a.core.lock().update_prefs(f));
    }

    /// A text field bound to a defaults key; writes on every edit.
    #[expect(clippy::too_many_arguments, reason = "one call per settings row reads clearer than a builder")]
    fn default_text(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        label: &str,
        value: &str,
        placeholder: &str,
        enabled: bool,
        set: fn(&mut Options, String),
    ) {
        settings_row(ui, p, label, |ui| {
            let mut v = value.to_string();
            if text_input(ui, p, &mut v, placeholder, FIELD_W, enabled).changed() {
                self.set_default(move |o| set(o, v));
            }
        });
    }

    fn default_toggle(&mut self, ui: &mut Ui, p: &Palette, value: bool, label: &str, set: fn(&mut Options, bool)) {
        settings_row(ui, p, "", |ui| {
            if let Some(v) = toggle(ui, p, value, label) {
                self.set_default(move |o| set(o, v));
            }
        });
    }

    pub fn settings_sheet(&mut self, ctx: &egui::Context, p: &Palette, view: &View) {
        if !self.ui.settings_open {
            return;
        }
        let frame =
            egui::Frame::new().fill(p.bg2).corner_radius(16.0).stroke(Stroke::new(1.0, p.border_strong)).shadow(egui::Shadow {
                offset: [0, 20],
                blur: 60,
                spread: 0,
                color: Color32::from_black_alpha(if p.dark { 150 } else { 50 }),
            });
        let screen = ctx.content_rect();
        let size = vec2(720f32.min(screen.width() * 0.96), 600f32.min(screen.height() * 0.92));
        egui::Modal::new(egui::Id::unique("settings")).backdrop_color(p.scrim).frame(frame).show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_height(size.y);
            ui.spacing_mut().item_spacing.y = 0.0;
            // Header: tabs + close.
            egui::Frame::new()
                .fill(p.chrome)
                .corner_radius(egui::CornerRadius { nw: 16, ne: 16, sw: 0, se: 0 })
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(size.x - 24.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (tab, label, icon) in TABS {
                            if tab_button(ui, p, label, icon, self.ui.active_tab == tab).clicked() {
                                self.ui.active_tab = tab;
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_btn(ui, p, "x", "Close (Esc)", IconBtn { small: true, plain: true, ..Default::default() })
                                .clicked()
                            {
                                self.ui.settings_open = false;
                            }
                        });
                    });
                });
            ui.painter().hline(ui.min_rect().x_range(), ui.min_rect().bottom(), Stroke::new(1.0, p.border));
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 22 }).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    match self.ui.active_tab {
                        Tab::General => self.general_pane(ui, p, view),
                        Tab::Cookies => self.cookies_pane(ui, p, view),
                        Tab::Format => self.format_pane(ui, p, view),
                        Tab::Processing => self.processing_pane(ui, p, view),
                        Tab::Network => self.network_pane(ui, p, view),
                        Tab::About => self.about_pane(ui, p, view),
                    }
                });
            });
        });
    }

    fn general_pane(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        let d = &view.prefs.defaults;
        let active = view.active_project().cloned();
        settings_row(ui, p, "Folder", |ui| {
            code_box(ui, p, active.as_ref().map(|a| a.output_directory.as_str()).unwrap_or("—"), FIELD_W - 90.0);
            if button(ui, p, "Choose…", BtnKind::Normal, true).clicked()
                && let Some(proj) = active.clone()
            {
                self.push(move |a| {
                    if let Some(dir) = platform::choose_folder(Some(&proj.output_directory)) {
                        a.core.lock().set_project_folder(&proj.id, &dir);
                    }
                });
            }
        });
        hint(ui, p, "Each project keeps its own download folder. Switch projects from the titlebar.");
        ui.add_space(6.0);
        settings_row(ui, p, "Template", |ui| {
            let mut v = d.output_template.clone();
            let edit =
                egui::TextEdit::singleline(&mut v).font(egui::TextStyle::Monospace).desired_width(FIELD_W).margin(vec2(8.0, 4.0));
            if ui.add(edit).changed() {
                self.set_default(move |o| o.output_template = v);
            }
        });
        self.default_toggle(ui, p, d.restrict_filenames, "Restrict filenames to ASCII", |o, v| o.restrict_filenames = v);

        section_title(ui, p, "Notifications", false);
        settings_row(ui, p, "", |ui| {
            if let Some(v) = toggle(ui, p, view.prefs.notify_on_complete, "Notify when a download finishes") {
                self.set_pref(move |pr| pr.notify_on_complete = v);
            }
        });
        let fm = match crate::core::platform() {
            "win32" => "Explorer",
            "darwin" => "Finder",
            _ => "your file manager",
        };
        hint(ui, p, format!("Click the notification to reveal the file in {fm}."));

        section_title(ui, p, "Playlists", false);
        self.default_toggle(ui, p, d.download_playlist, "Download entire playlist when URL has one", |o, v| {
            o.download_playlist = v
        });
        self.default_text(ui, p, "Items", &d.playlist_items, "1-3,7 or -5::", d.download_playlist, |o, v| o.playlist_items = v);
        hint(ui, p, "When off, only the single video referenced by the URL is downloaded — the playlist is ignored.");
    }

    fn cookies_pane(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        let prefs = &view.prefs;
        hint(ui, p, "Choose the browser you're signed in with to download videos that require an account.");
        ui.add_space(6.0);
        settings_row(ui, p, "Browser", |ui| {
            let opts: Vec<(&str, &str)> = SELECTABLE_BROWSERS.iter().map(|id| (*id, browser_label(id))).collect();
            if let Some(v) = select(ui, "cookies-browser", &prefs.cookies_browser, &opts) {
                self.set_pref(move |pr| pr.cookies_browser = v);
            }
        });
        let safari = prefs.cookies_browser == "safari";
        settings_row(ui, p, if safari { "Cookies path" } else { "Profile" }, |ui| {
            let mut v = prefs.cookies_profile.clone();
            let placeholder = if safari { "Default Safari cookies" } else { "Profile name or full path" };
            if text_input(ui, p, &mut v, placeholder, FIELD_W - 90.0, true).changed() {
                self.set_pref(move |pr| pr.cookies_profile = v);
            }
            if button(ui, p, "Choose…", BtnKind::Normal, true).clicked() {
                self.push(move |a| {
                    let picked = if safari {
                        platform::choose_file(&[("Safari cookies", &["binarycookies"])])
                    } else {
                        platform::choose_folder(None)
                    };
                    if let Some(path) = picked {
                        a.core.lock().update_prefs(|pr| pr.cookies_profile = path);
                    }
                });
            }
        });
        if safari {
            onboarding::safari_access(self, ui, p, &prefs.cookies_profile.clone());
        }
        settings_row(ui, p, "", |ui| {
            if button(ui, p, "Re-run onboarding…", BtnKind::Normal, true).clicked() {
                self.ui.onboarding_phase =
                    if view.ytdlp_managed_installed { super::OnboardingPhase::Browser } else { super::OnboardingPhase::Install };
                self.ui.onboarding_selection = Some(prefs.cookies_browser.clone());
                self.ui.settings_open = false;
                self.set_pref(|pr| pr.onboarding_completed = false);
            }
        });

        section_title(ui, p, "Cookies file (optional)", false);
        let file = prefs.defaults.cookies_file.clone();
        settings_row(ui, p, "File", |ui| {
            code_box(ui, p, file.as_deref().unwrap_or("—"), FIELD_W - 160.0);
            if file.is_some() && button(ui, p, "Clear", BtnKind::Normal, true).clicked() {
                self.set_default(|o| o.cookies_file = None);
            }
            if button(ui, p, "Choose…", BtnKind::Normal, true).clicked() {
                self.push(|a| {
                    if let Some(path) = platform::choose_file(&[]) {
                        a.core.lock().update_defaults(|o| o.cookies_file = Some(path));
                    }
                });
            }
        });
        hint(ui, p, "Layered on top of the browser selection. Handy for exported cookies.txt files.");
    }

    fn format_pane(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        let d = &view.prefs.defaults;
        section_title(ui, p, "Default mode", true);
        settings_row(ui, p, "Mode", |ui| {
            if let Some(m) = segmented(ui, p, &d.mode, &MODES, true) {
                let m = m.to_string();
                self.set_default(move |o| o.mode = m);
            }
        });
        section_title(ui, p, "Video", false);
        settings_row(ui, p, "Quality", |ui| {
            if let Some(v) = select(ui, "video-quality", &d.video_quality, &VIDEO_QUALITIES) {
                self.set_default(move |o| o.video_quality = v);
            }
        });
        settings_row(ui, p, "Container", |ui| {
            if let Some(v) = select(ui, "video-container", &d.video_container, &VIDEO_CONTAINERS) {
                self.set_default(move |o| o.video_container = v);
            }
        });
        settings_row(ui, p, "Re-encode", |ui| {
            if let Some(v) = select(ui, "recode", &d.recode_format, &RECODE_FORMATS) {
                self.set_default(move |o| o.recode_format = v);
            }
        });
        section_title(ui, p, "Audio", false);
        settings_row(ui, p, "Format", |ui| {
            if let Some(v) = select(ui, "audio-format", &d.audio_format, &AUDIO_FORMATS) {
                self.set_default(move |o| o.audio_format = v);
            }
        });
        settings_row(ui, p, "Quality", |ui| {
            let mut q = d.audio_quality;
            if ui.add(DragValue::new(&mut q).range(0..=10)).changed() {
                self.set_default(move |o| o.audio_quality = q);
            }
            let note = match d.audio_quality {
                0 => "(best)",
                10 => "(worst)",
                _ => "",
            };
            hint(ui, p, note);
        });
    }

    fn processing_pane(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        let d = view.prefs.defaults.clone();
        section_title(ui, p, "Subtitles", true);
        self.default_toggle(ui, p, d.write_subtitles, "Write subtitle files", |o, v| o.write_subtitles = v);
        self.default_toggle(ui, p, d.auto_subtitles, "Include auto-generated", |o, v| o.auto_subtitles = v);
        self.default_toggle(ui, p, d.embed_subtitles, "Embed into video", |o, v| o.embed_subtitles = v);
        let langs_enabled = d.write_subtitles || d.auto_subtitles || d.embed_subtitles;
        self.default_text(ui, p, "Languages", &d.subtitle_languages, "en,en-US,fr", langs_enabled, |o, v| {
            o.subtitle_languages = v
        });

        section_title(ui, p, "Metadata", false);
        self.default_toggle(ui, p, d.embed_thumbnail, "Embed thumbnail", |o, v| o.embed_thumbnail = v);
        self.default_toggle(ui, p, d.embed_metadata, "Embed metadata", |o, v| o.embed_metadata = v);
        self.default_toggle(ui, p, d.embed_chapters, "Embed chapter markers", |o, v| o.embed_chapters = v);
        self.default_toggle(ui, p, d.sponsor_block_remove, "Remove sponsors (SponsorBlock)", |o, v| o.sponsor_block_remove = v);
        self.default_toggle(ui, p, d.split_by_chapters, "Split output by chapters", |o, v| o.split_by_chapters = v);

        section_title(ui, p, "Save alongside", false);
        self.default_toggle(ui, p, d.write_thumbnail, "Keep raw thumbnail file", |o, v| o.write_thumbnail = v);
        self.default_toggle(ui, p, d.write_description, "Save description", |o, v| o.write_description = v);
        self.default_toggle(ui, p, d.write_info_json, "Save .info.json", |o, v| o.write_info_json = v);
    }

    fn network_pane(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        let d = view.prefs.defaults.clone();
        section_title(ui, p, "Speed & reliability", true);
        settings_row(ui, p, "Concurrent fragments", |ui| {
            let mut v = d.concurrent_fragments;
            if ui.add(DragValue::new(&mut v).range(1..=16)).changed() {
                self.set_default(move |o| o.concurrent_fragments = v);
            }
        });
        self.default_text(ui, p, "Rate limit", &d.rate_limit, "4M", true, |o, v| o.rate_limit = v);
        settings_row(ui, p, "Retries", |ui| {
            let mut v = d.retries;
            if ui.add(DragValue::new(&mut v).range(0..=50)).changed() {
                self.set_default(move |o| o.retries = v);
            }
        });
        self.default_text(ui, p, "Proxy", &d.proxy, "socks5://user:pass@host:port", true, |o, v| o.proxy = v);

        section_title(ui, p, "Filters", false);
        self.default_text(ui, p, "Min filesize", &d.min_filesize, "50M", true, |o, v| o.min_filesize = v);
        self.default_text(ui, p, "Max filesize", &d.max_filesize, "500M", true, |o, v| o.max_filesize = v);
        self.default_text(ui, p, "Date after", &d.date_after, "YYYYMMDD", true, |o, v| o.date_after = v);
        self.default_text(ui, p, "Date before", &d.date_before, "YYYYMMDD", true, |o, v| o.date_before = v);
        self.default_text(ui, p, "Age limit", &d.age_limit, "", true, |o, v| o.age_limit = v);

        section_title(ui, p, "Time range (clip)", false);
        self.default_text(ui, p, "Start", &d.limit_start, "00:01:30", true, |o, v| o.limit_start = v);
        self.default_text(ui, p, "End", &d.limit_end, "00:03:00 or inf", true, |o, v| o.limit_end = v);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            hint(ui, p, "Uses");
            ui.label(RichText::new("--download-sections").monospace().size(11.0).color(p.code_text).background_color(p.code_bg));
            hint(ui, p, "to download only the specified range.");
        });
    }

    fn about_pane(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        let u = &view.app_update;
        ui.vertical_centered(|ui| {
            ui.add(egui::Image::new(icons::app_icon()).fit_to_exact_size(vec2(72.0, 72.0)).corner_radius(16.0));
            ui.label(RichText::new("Airfetch").font(egui::FontId::new(22.0, bold())));
            hint(ui, p, "Cross-platform video & audio downloader.");
        });
        ui.add_space(10.0);
        let kv = |ui: &mut Ui, k: &str, v: &str| {
            settings_row(ui, p, k, |ui| code_box(ui, p, if v.is_empty() { "—" } else { v }, FIELD_W));
        };
        kv(ui, "App version", &u.current_version);
        kv(ui, "Engine", view.ytdlp_path.as_deref().unwrap_or(""));
        kv(ui, "Engine version", &view.ytdlp_version);
        kv(ui, "Platform", crate::core::platform());

        ui.add_space(10.0);
        let (checking, downloading, downloaded) = (
            u.status == AppUpdateStatus::Checking,
            u.status == AppUpdateStatus::Downloading,
            u.status == AppUpdateStatus::Downloaded,
        );
        let percent = u.progress.percent.round();
        let status = match u.status {
            AppUpdateStatus::Checking => "Checking…".to_string(),
            AppUpdateStatus::Downloading => format!("Downloading v{}… {percent}%", u.latest_version),
            AppUpdateStatus::Downloaded => format!("v{} downloaded — restart to install", u.latest_version),
            AppUpdateStatus::UpToDate => "You're on the latest version".to_string(),
            AppUpdateStatus::Error => format!("Couldn't update: {}", u.error),
            AppUpdateStatus::Idle => String::new(),
        };
        ui.horizontal_wrapped(|ui| {
            let label = if checking {
                "Checking…"
            } else if downloading {
                "Downloading…"
            } else {
                "Check for updates"
            };
            if button(ui, p, label, BtnKind::Normal, !(checking || downloading)).clicked() {
                self.push(|a| a.core.lock().check_app_update());
            }
            if downloaded
                && button(ui, p, &format!("Restart and install v{}", u.latest_version), BtnKind::Primary, true).clicked()
            {
                self.push(|a| crate::core::app_update::install(a.core));
            }
            if !status.is_empty() {
                let color = if u.status == AppUpdateStatus::Error {
                    p.red
                } else if downloading || downloaded {
                    p.accent
                } else {
                    p.text_dim
                };
                ui.label(RichText::new(status).size(12.0).color(color));
            }
        });
    }
}

fn tab_button(ui: &mut Ui, p: &Palette, label: &str, icon: &str, active: bool) -> egui::Response {
    let font = egui::FontId::proportional(12.0);
    let g = ui.painter().layout_no_wrap(label.to_string(), font, p.text);
    let size = vec2(10.0 + 14.0 + 6.0 + g.size().x + 10.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, label));
    let fill = if active {
        p.bg3
    } else if resp.hovered() {
        p.subtle_hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 7.0, fill);
    let color = if active || resp.hovered() { p.text } else { p.text_dim };
    icons::paint(ui, icon, egui::Rect::from_min_size(rect.min + vec2(10.0, 6.0), egui::Vec2::splat(14.0)), color);
    ui.painter().galley(rect.min + vec2(30.0, (26.0 - g.size().y) / 2.0), g, color);
    resp
}

//! Settings: a sidebar of plain-language sections. Technical controls stay
//! hidden until "Advanced options" is switched on (saved in prefs).

use egui::{
    Align, Color32, ComboBox, CursorIcon, DragValue, FontId, Layout, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2,
};

use super::onboarding::{PickerUse, browser_picker, safari_access};
use super::theme::{Palette, bold, semibold_size};
use super::view::View;
use super::widgets::{
    BtnKind, Group, group, group_title, page_header, path_chip, pill_button, segmented_labeled, switch, text_input,
};
use super::{App, OnboardingPhase, Tab, icons};
use crate::core::model::{AppUpdateStatus, EngineCheck, Options, Prefs, UpgradeStatus};
use crate::core::platform;

const SIDEBAR_W: f32 = 200.0;
const FIELD_W: f32 = 210.0;

const SIMPLE_TABS: [(Tab, &str, &str); 3] =
    [(Tab::General, "General", "gear"), (Tab::Downloads, "Downloads", "download"), (Tab::Browser, "Browser", "globe")];
const ADVANCED_TABS: [(Tab, &str, &str); 2] =
    [(Tab::Files, "Files & Subtitles", "file"), (Tab::Network, "Network & Limits", "sliders")];

const VIDEO_QUALITIES: [(&str, &str); 8] = [
    ("best", "Best available"),
    ("q2160", "4K (2160p)"),
    ("q1440", "2K (1440p)"),
    ("q1080", "Full HD (1080p)"),
    ("q720", "HD (720p)"),
    ("q480", "Smaller (480p)"),
    ("q360", "Smallest (360p)"),
    ("worst", "Lowest quality"),
];
const VIDEO_CONTAINERS: [(&str, &str); 4] =
    [("mp4", "MP4 (plays everywhere)"), ("mkv", "MKV"), ("webm", "WebM"), ("mov", "MOV (QuickTime)")];
const AUDIO_FORMATS: [(&str, &str); 9] = [
    ("mp3", "MP3 (plays everywhere)"),
    ("m4a", "M4A"),
    ("aac", "AAC"),
    ("opus", "Opus"),
    ("flac", "FLAC (lossless)"),
    ("wav", "WAV (uncompressed)"),
    ("vorbis", "Ogg Vorbis"),
    ("alac", "Apple Lossless"),
    ("best", "Original (no conversion)"),
];
const RECODE_FORMATS: [(&str, &str); 8] = [
    ("none", "Don't convert"),
    ("mp4", "MP4"),
    ("mkv", "MKV"),
    ("mov", "MOV"),
    ("avi", "AVI"),
    ("webm", "WebM"),
    ("flv", "FLV"),
    ("gif", "GIF"),
];
const MODES: [(&str, &str, &str); 2] = [("video", "Video", "film"), ("audio", "Audio only", "music")];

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

fn file_manager() -> &'static str {
    match crate::core::platform() {
        "win32" => "Explorer",
        "darwin" => "Finder",
        _ => "your file manager",
    }
}

impl App {
    fn set_default(&mut self, f: impl FnOnce(&mut Options) + 'static) {
        self.push(move |a| a.core.lock().update_defaults(f));
    }

    fn set_pref(&mut self, f: impl FnOnce(&mut Prefs) + 'static) {
        self.push(move |a| a.core.lock().update_prefs(f));
    }

    #[expect(clippy::too_many_arguments, reason = "one call per settings row reads clearer than a builder")]
    fn opt_switch(
        &mut self,
        ui: &mut Ui,
        g: &mut Group<'_>,
        p: &Palette,
        label: &str,
        caption: Option<&str>,
        on: bool,
        set: fn(&mut Options, bool),
    ) {
        g.row(ui, label, caption, |ui| {
            if let Some(v) = switch(ui, p, on, label) {
                self.set_default(move |o| set(o, v));
            }
        });
    }

    #[expect(clippy::too_many_arguments, reason = "one call per settings row reads clearer than a builder")]
    fn opt_text(
        &mut self,
        ui: &mut Ui,
        g: &mut Group<'_>,
        p: &Palette,
        label: &str,
        caption: Option<&str>,
        value: &str,
        placeholder: &str,
        set: fn(&mut Options, String),
    ) {
        g.row(ui, label, caption, |ui| {
            let mut v = value.to_string();
            if text_input(ui, p, &mut v, placeholder, FIELD_W, true).changed() {
                self.set_default(move |o| set(o, v));
            }
        });
    }

    #[expect(clippy::too_many_arguments, reason = "one call per settings row reads clearer than a builder")]
    fn opt_number(
        &mut self,
        ui: &mut Ui,
        g: &mut Group<'_>,
        label: &str,
        caption: Option<&str>,
        value: i64,
        range: std::ops::RangeInclusive<i64>,
        set: fn(&mut Options, i64),
    ) {
        g.row(ui, label, caption, |ui| {
            let mut v = value;
            if ui.add(DragValue::new(&mut v).range(range)).changed() {
                self.set_default(move |o| set(o, v));
            }
        });
    }

    #[expect(clippy::too_many_arguments, reason = "one call per settings row reads clearer than a builder")]
    fn opt_select(
        &mut self,
        ui: &mut Ui,
        g: &mut Group<'_>,
        label: &str,
        caption: Option<&str>,
        value: &str,
        options: &[(&str, &str)],
        set: fn(&mut Options, String),
    ) {
        g.row(ui, label, caption, |ui| {
            let id = format!("{label}-{}", options.first().map(|o| o.0).unwrap_or_default());
            if let Some(v) = select(ui, &id, value, options) {
                self.set_default(move |o| set(o, v));
            }
        });
    }

    /// Settings live in their own window (a sheet inside the main window
    /// when the backend can't open more windows, e.g. in tests).
    pub fn settings_window(&mut self, ctx: &egui::Context, p: &Palette, view: &View) {
        if !self.ui.settings_open {
            return;
        }
        let advanced = view.prefs.advanced_options;
        // Leaving advanced mode while on an advanced page lands on General.
        if !advanced && matches!(self.ui.active_tab, Tab::Files | Tab::Network) {
            self.ui.active_tab = Tab::General;
        }
        let builder = egui::ViewportBuilder::default()
            .with_title("Airfetch Settings")
            .with_decorations(true)
            .with_titlebar_shown(true)
            .with_title_shown(true)
            .with_fullsize_content_view(false)
            .with_inner_size([780.0, 580.0])
            .with_min_inner_size([640.0, 440.0])
            .with_resizable(true);
        let id = egui::ViewportId::from_hash_of("airfetch-settings");
        ctx.show_viewport_immediate(id, builder, |ui, class| {
            let close = ui.input_mut(|i| {
                i.viewport().close_requested()
                    || i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                    || i.consume_key(egui::Modifiers::COMMAND, egui::Key::W)
            });
            if close {
                self.ui.settings_open = false;
                if class != egui::ViewportClass::EmbeddedWindow {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            let native_theme = if p.dark { egui::SystemTheme::Dark } else { egui::SystemTheme::Light };
            let current_theme = ui.input(|i| i.raw.system_theme);
            if self.ui.focus_settings || current_theme != Some(if p.dark { egui::Theme::Dark } else { egui::Theme::Light }) {
                #[cfg(target_os = "macos")]
                if class != egui::ViewportClass::EmbeddedWindow {
                    super::macos::style_settings_window(p.dark);
                }
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::SetTheme(native_theme));
            }
            if self.ui.focus_settings {
                self.ui.focus_settings = false;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            let full = if class == egui::ViewportClass::EmbeddedWindow {
                ui.set_min_size(vec2(780.0, 560.0));
                Rect::from_min_size(ui.max_rect().min, vec2(780.0, 560.0))
            } else {
                ui.max_rect()
            };
            ui.painter().rect_filled(full, 0.0, p.bg);
            let side = Rect::from_min_size(full.min, vec2(SIDEBAR_W, full.height()));
            let content = Rect::from_min_max(pos2(side.right(), full.top()), full.max);
            ui.painter().rect_filled(side, 0.0, p.chrome);
            ui.painter().vline(side.right(), side.y_range(), Stroke::new(1.0, p.border));
            let mut side_ui = ui.new_child(egui::UiBuilder::new().max_rect(side.shrink2(vec2(12.0, 14.0))));
            self.settings_sidebar(&mut side_ui, p, advanced);
            let mut content_ui = ui.new_child(egui::UiBuilder::new().max_rect(content));
            self.settings_content(&mut content_ui, p, view);
        });
    }

    fn settings_sidebar(&mut self, ui: &mut Ui, p: &Palette, advanced: bool) {
        let area = ui.max_rect();
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add_space(4.0);
        for (tab, label, icon) in SIMPLE_TABS {
            if sidebar_item(ui, p, label, icon, self.ui.active_tab == tab).clicked() {
                self.ui.active_tab = tab;
            }
        }
        if advanced {
            ui.add_space(12.0);
            ui.label(RichText::new("Advanced").font(semibold_size(11.0)).color(p.text_quiet));
            ui.add_space(2.0);
            for (tab, label, icon) in ADVANCED_TABS {
                if sidebar_item(ui, p, label, icon, self.ui.active_tab == tab).clicked() {
                    self.ui.active_tab = tab;
                }
            }
        }
        ui.add_space(12.0);
        if sidebar_item(ui, p, "About", "info", self.ui.active_tab == Tab::About).clicked() {
            self.ui.active_tab = Tab::About;
        }
        // The advanced switch sits at the bottom of the sidebar.
        let r = Rect::from_min_max(pos2(area.left(), area.bottom() - 40.0), area.max);
        ui.painter().hline(r.x_range(), r.top() - 10.0, Stroke::new(1.0, p.border));
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(Layout::left_to_right(Align::Center)));
        row.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new("Advanced options").font(semibold_size(12.5)).color(p.text));
            ui.label(RichText::new("Formats, network and more").size(11.0).color(p.text_dim));
        });
        row.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(v) = switch(ui, p, advanced, "Show advanced options") {
                self.set_pref(move |pr| pr.advanced_options = v);
            }
        });
    }

    fn settings_content(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        let rect = ui.max_rect();
        let body = Rect::from_min_max(pos2(rect.left(), rect.top() + 8.0), pos2(rect.right(), rect.bottom() - 8.0));
        let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(body));
        egui::ScrollArea::vertical().auto_shrink(false).id_salt(("settings-scroll", self.ui.active_tab as u8)).show(
            &mut body_ui,
            |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: 28, right: 28, top: 16, bottom: 12 }).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let advanced = view.prefs.advanced_options;
                    match self.ui.active_tab {
                        Tab::General => self.general_page(ui, p, view, advanced),
                        Tab::Downloads => self.downloads_page(ui, p, view, advanced),
                        Tab::Browser => self.browser_page(ui, p, view, advanced),
                        Tab::Files => self.files_page(ui, p, view),
                        Tab::Network => self.network_page(ui, p, view),
                        Tab::About => self.about_page(ui, p, view, advanced),
                    }
                });
            },
        );
    }

    fn general_page(&mut self, ui: &mut Ui, p: &Palette, view: &View, advanced: bool) {
        page_header(ui, p, "General", "Where your downloads go and how Airfetch keeps you posted.");
        let d = view.prefs.defaults.clone();
        let project = view.active_project().cloned();
        group(ui, p, |ui, g| {
            let caption = match &project {
                Some(pr) if view.projects.len() > 1 => format!("For the “{}” project. Each project has its own folder.", pr.name),
                _ => "Every download is saved here.".to_string(),
            };
            g.row(ui, "Save downloads to", Some(&caption), |ui| {
                if pill_button(ui, p, None, "Change…", BtnKind::Normal, true, 28.0).clicked()
                    && let Some(pr) = project.clone()
                {
                    self.push(move |a| {
                        if let Some(dir) = platform::choose_folder(Some(&pr.output_directory)) {
                            a.core.lock().set_project_folder(&pr.id, &dir);
                        }
                    });
                }
                path_chip(ui, p, project.as_ref().map(|p| p.output_directory.as_str()).unwrap_or(""), 150.0);
            });
            let notify = view.prefs.notify_on_complete;
            let caption = format!("Click the notification to show the file in {}.", file_manager());
            g.row(ui, "Notify me when a download finishes", Some(&caption), |ui| {
                if let Some(v) = switch(ui, p, notify, "Notify me when a download finishes") {
                    self.set_pref(move |pr| pr.notify_on_complete = v);
                }
            });
        });

        group_title(ui, p, "Playlists");
        group(ui, p, |ui, g| {
            self.opt_switch(
                ui,
                g,
                p,
                "Download the whole playlist",
                Some("When a link is part of a playlist, save every video in it. When off, only the video you linked is saved."),
                d.download_playlist,
                |o, v| o.download_playlist = v,
            );
            if advanced && d.download_playlist {
                self.opt_text(
                    ui,
                    g,
                    p,
                    "Only these items",
                    Some("Positions in the playlist, e.g. 1-3,7"),
                    &d.playlist_items,
                    "All items",
                    |o, v| o.playlist_items = v,
                );
            }
        });

        if advanced {
            group_title(ui, p, "File names");
            group(ui, p, |ui, g| {
                g.row(ui, "Name files using", Some("A yt-dlp output template."), |ui| {
                    let mut v = d.output_template.clone();
                    let edit = egui::TextEdit::singleline(&mut v)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(FIELD_W)
                        .margin(vec2(8.0, 4.0));
                    if ui.add(edit).changed() {
                        self.set_default(move |o| o.output_template = v);
                    }
                });
                self.opt_switch(
                    ui,
                    g,
                    p,
                    "Use simple file names",
                    Some("Only plain letters, numbers and underscores. Helps with older devices."),
                    d.restrict_filenames,
                    |o, v| o.restrict_filenames = v,
                );
            });
        }
    }

    fn downloads_page(&mut self, ui: &mut Ui, p: &Palette, view: &View, advanced: bool) {
        page_header(ui, p, "Downloads", "Choose what you get when you paste a link.");
        let d = view.prefs.defaults.clone();
        group(ui, p, |ui, g| {
            g.row(ui, "When I paste a link, save", Some("You can also switch this at the top of the window."), |ui| {
                if let Some(m) = segmented_labeled(ui, p, &d.mode, &MODES) {
                    let m = m.to_string();
                    self.set_default(move |o| o.mode = m);
                }
            });
        });

        group_title(ui, p, "Video");
        group(ui, p, |ui, g| {
            self.opt_select(
                ui,
                g,
                "Quality",
                Some("Higher quality means bigger files."),
                &d.video_quality,
                &VIDEO_QUALITIES,
                |o, v| o.video_quality = v,
            );
            self.opt_select(
                ui,
                g,
                "File type",
                Some("MP4 works on almost every device."),
                &d.video_container,
                &VIDEO_CONTAINERS,
                |o, v| o.video_container = v,
            );
            if advanced {
                self.opt_select(
                    ui,
                    g,
                    "Convert video to",
                    Some("Re-encode after download. Slow."),
                    &d.recode_format,
                    &RECODE_FORMATS,
                    |o, v| o.recode_format = v,
                );
                self.opt_text(
                    ui,
                    g,
                    p,
                    "Custom format",
                    Some("A yt-dlp -f selector. Overrides quality."),
                    &d.custom_format,
                    "e.g. bv*+ba",
                    |o, v| o.custom_format = v,
                );
            }
        });

        group_title(ui, p, "Audio");
        group(ui, p, |ui, g| {
            self.opt_select(ui, g, "File type", Some("MP3 plays almost everywhere."), &d.audio_format, &AUDIO_FORMATS, |o, v| {
                o.audio_format = v
            });
            if advanced {
                self.opt_number(
                    ui,
                    g,
                    "Audio quality",
                    Some("0 is the best, 10 the smallest file."),
                    d.audio_quality,
                    0..=10,
                    |o, v| o.audio_quality = v,
                );
            }
        });

        group_title(ui, p, "Extras");
        group(ui, p, |ui, g| {
            self.opt_switch(
                ui,
                g,
                p,
                "Add cover art",
                Some("Shows the video's thumbnail in your music or video player."),
                d.embed_thumbnail,
                |o, v| o.embed_thumbnail = v,
            );
            self.opt_switch(ui, g, p, "Add title and artist details", None, d.embed_metadata, |o, v| o.embed_metadata = v);
            self.opt_switch(
                ui,
                g,
                p,
                "Skip sponsor segments",
                Some("Cuts out sponsored sections in YouTube videos, using SponsorBlock."),
                d.sponsor_block_remove,
                |o, v| o.sponsor_block_remove = v,
            );
        });
    }

    fn browser_page(&mut self, ui: &mut Ui, p: &Palette, view: &View, advanced: bool) {
        page_header(ui, p, "Browser", "Choose the browser where you watch videos that need an account.");
        let prefs = &view.prefs;
        if let Some(id) = browser_picker(self, ui, p, Some(&prefs.cookies_browser), view, PickerUse::Settings) {
            self.set_pref(move |pr| {
                pr.cookies_browser = id;
                pr.cookies_profile.clear();
            });
        }
        if prefs.cookies_browser == "safari" {
            let profile = prefs.cookies_profile.clone();
            safari_access(self, ui, p, &profile);
        }
        ui.add_space(16.0);
        let browser = prefs.cookies_browser.clone();
        group(ui, p, |ui, g| {
            if advanced && browser != "none" {
                let safari = browser == "safari";
                let (label, caption) = if safari {
                    ("Safari cookies file", "Leave empty to use Safari's usual location.")
                } else {
                    ("Browser profile", "A profile name or folder. Leave empty for the one you used last.")
                };
                g.row(ui, label, Some(caption), |ui| {
                    if pill_button(ui, p, None, "Choose…", BtnKind::Normal, true, 28.0).clicked() {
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
                    let mut v = view.prefs.cookies_profile.clone();
                    if text_input(ui, p, &mut v, "Automatic", 120.0, true).changed() {
                        self.set_pref(move |pr| pr.cookies_profile = v);
                    }
                });
            }
            if advanced {
                let file = view.prefs.defaults.cookies_file.clone();
                g.row(ui, "Cookies file", Some("An exported cookies.txt, used as well as your browser."), |ui| {
                    if pill_button(ui, p, None, "Choose…", BtnKind::Normal, true, 28.0).clicked() {
                        self.push(|a| {
                            if let Some(path) = platform::choose_file(&[]) {
                                a.core.lock().update_defaults(|o| o.cookies_file = Some(path));
                            }
                        });
                    }
                    if file.is_some() && pill_button(ui, p, None, "Remove", BtnKind::Normal, true, 28.0).clicked() {
                        self.set_default(|o| o.cookies_file = None);
                    }
                    if let Some(f) = &file {
                        path_chip(ui, p, f, 90.0);
                    }
                });
            }
            g.row(ui, "Set up Airfetch again", Some("Walk through the welcome steps once more."), |ui| {
                if pill_button(ui, p, None, "Start Setup…", BtnKind::Normal, true, 28.0).clicked() {
                    self.ui.onboarding_phase = OnboardingPhase::Browser;
                    self.ui.onboarding_selection = Some(browser.clone());
                    self.ui.settings_open = false;
                    self.set_pref(|pr| pr.onboarding_completed = false);
                }
            });
        });
    }

    fn files_page(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        page_header(ui, p, "Files & Subtitles", "Subtitles, chapters and the extra files saved next to each download.");
        let d = view.prefs.defaults.clone();
        group_title(ui, p, "Subtitles");
        group(ui, p, |ui, g| {
            self.opt_switch(ui, g, p, "Save subtitle files", None, d.write_subtitles, |o, v| o.write_subtitles = v);
            self.opt_switch(
                ui,
                g,
                p,
                "Include automatic subtitles",
                Some("Machine-generated captions."),
                d.auto_subtitles,
                |o, v| o.auto_subtitles = v,
            );
            self.opt_switch(ui, g, p, "Put subtitles inside the video", None, d.embed_subtitles, |o, v| o.embed_subtitles = v);
            if d.write_subtitles || d.auto_subtitles || d.embed_subtitles {
                self.opt_text(
                    ui,
                    g,
                    p,
                    "Languages",
                    Some("Comma-separated language codes."),
                    &d.subtitle_languages,
                    "en,fr",
                    |o, v| o.subtitle_languages = v,
                );
            }
        });
        group_title(ui, p, "Chapters");
        group(ui, p, |ui, g| {
            self.opt_switch(ui, g, p, "Add chapter markers", None, d.embed_chapters, |o, v| o.embed_chapters = v);
            self.opt_switch(ui, g, p, "Save each chapter as its own file", None, d.split_by_chapters, |o, v| {
                o.split_by_chapters = v
            });
        });
        group_title(ui, p, "Also save");
        group(ui, p, |ui, g| {
            self.opt_switch(ui, g, p, "Thumbnail image", None, d.write_thumbnail, |o, v| o.write_thumbnail = v);
            self.opt_switch(ui, g, p, "Description", None, d.write_description, |o, v| o.write_description = v);
            self.opt_switch(ui, g, p, "Video information (.info.json)", None, d.write_info_json, |o, v| o.write_info_json = v);
        });
    }

    fn network_page(&mut self, ui: &mut Ui, p: &Palette, view: &View) {
        page_header(ui, p, "Network & Limits", "Connection speed, download filters and extra yt-dlp options.");
        let d = view.prefs.defaults.clone();
        group_title(ui, p, "Connection");
        group(ui, p, |ui, g| {
            self.opt_number(
                ui,
                g,
                "Parallel connections",
                Some("Pieces downloaded at once per video."),
                d.concurrent_fragments,
                1..=16,
                |o, v| o.concurrent_fragments = v,
            );
            self.opt_text(
                ui,
                g,
                p,
                "Speed limit",
                Some("e.g. 4M for 4 MB/s. Empty means no limit."),
                &d.rate_limit,
                "No limit",
                |o, v| o.rate_limit = v,
            );
            self.opt_number(ui, g, "Retries", Some("How often to retry a failed download."), d.retries, 0..=50, |o, v| {
                o.retries = v
            });
            self.opt_text(ui, g, p, "Proxy", None, &d.proxy, "socks5://host:port", |o, v| o.proxy = v);
        });
        group_title(ui, p, "Only download when");
        group(ui, p, |ui, g| {
            self.opt_text(ui, g, p, "File is at least", None, &d.min_filesize, "e.g. 50M", |o, v| o.min_filesize = v);
            self.opt_text(ui, g, p, "File is at most", None, &d.max_filesize, "e.g. 500M", |o, v| o.max_filesize = v);
            self.opt_text(ui, g, p, "Uploaded after", None, &d.date_after, "YYYYMMDD", |o, v| o.date_after = v);
            self.opt_text(ui, g, p, "Uploaded before", None, &d.date_before, "YYYYMMDD", |o, v| o.date_before = v);
            self.opt_text(ui, g, p, "Suitable for age", None, &d.age_limit, "Any age", |o, v| o.age_limit = v);
        });
        group_title(ui, p, "Save only part of a video");
        group(ui, p, |ui, g| {
            self.opt_text(ui, g, p, "Start at", None, &d.limit_start, "00:01:30", |o, v| o.limit_start = v);
            self.opt_text(ui, g, p, "End at", None, &d.limit_end, "00:03:00", |o, v| o.limit_end = v);
        });
        group_title(ui, p, "Extra options");
        group(ui, p, |ui, g| {
            self.opt_text(
                ui,
                g,
                p,
                "Additional yt-dlp arguments",
                Some("Passed to yt-dlp as-is."),
                &d.custom_args,
                "--flag value",
                |o, v| o.custom_args = v,
            );
        });
    }

    fn about_page(&mut self, ui: &mut Ui, p: &Palette, view: &View, advanced: bool) {
        let u = &view.app_update;
        ui.add_space(12.0);
        ui.vertical_centered(|ui| {
            ui.add(egui::Image::new(icons::app_icon()).fit_to_exact_size(Vec2::splat(80.0)).corner_radius(18.0));
            ui.add_space(10.0);
            ui.label(RichText::new("Airfetch").font(FontId::new(22.0, bold())).color(p.text));
            ui.add_space(2.0);
            ui.label(RichText::new(format!("Version {}", u.current_version)).size(12.5).color(p.text_dim));
        });
        ui.add_space(22.0);
        let (checking, downloading, downloaded) = (
            u.status == AppUpdateStatus::Checking,
            u.status == AppUpdateStatus::Downloading,
            u.status == AppUpdateStatus::Downloaded,
        );
        let status = match u.status {
            AppUpdateStatus::Checking => "Checking for updates…".to_string(),
            AppUpdateStatus::Downloading => format!("Downloading version {}… {}%", u.latest_version, u.progress.percent.round()),
            AppUpdateStatus::Downloaded => format!("Version {} is ready to install.", u.latest_version),
            AppUpdateStatus::UpToDate => "You have the latest version.".to_string(),
            AppUpdateStatus::Error => format!("Couldn't check for updates: {}", u.error),
            AppUpdateStatus::Idle => "Airfetch checks for updates automatically.".to_string(),
        };
        let latest = u.latest_version.clone();
        group(ui, p, |ui, g| {
            g.row(ui, "Airfetch updates", Some(&status), |ui| {
                if downloaded {
                    if pill_button(ui, p, None, &format!("Restart to Update to {latest}"), BtnKind::Primary, true, 28.0).clicked()
                    {
                        self.push(|a| crate::core::app_update::install(a.core));
                    }
                } else if pill_button(ui, p, None, "Check Now", BtnKind::Normal, !(checking || downloading), 28.0).clicked() {
                    self.push(|a| a.core.lock().check_app_update());
                }
            });
            let version = if view.ytdlp_version.is_empty() { "not installed".to_string() } else { view.ytdlp_version.clone() };
            let installing = view.upgrade.status == UpgradeStatus::Running;
            let mut caption = match (&view.engine_check, installing) {
                (_, true) => format!("Updating… {}%", (view.upgrade.progress * 100.0).round()),
                (EngineCheck::Checking, _) => "Checking for a newer version…".to_string(),
                (EngineCheck::UpToDate(v), _) => format!("You have the latest version ({v})."),
                (EngineCheck::Updating(tag), _) if view.upgrade.status == UpgradeStatus::Success => format!("Updated to {tag}."),
                (EngineCheck::Updating(_), _) if view.upgrade.status == UpgradeStatus::Failed => {
                    format!("Couldn't update: {}", view.upgrade.output)
                }
                (EngineCheck::Error(e), _) => format!("Couldn't check for updates: {e}"),
                _ => format!("yt-dlp {version}. Also updates itself in the background."),
            };
            if advanced && let Some(path) = &view.ytdlp_path {
                caption = format!("{caption}\n{path}");
            }
            let busy = installing || view.engine_check == EngineCheck::Checking;
            g.row(ui, "Download engine", Some(&caption), |ui| {
                if pill_button(ui, p, None, "Check for Updates", BtnKind::Normal, !busy, 28.0).clicked() {
                    self.push(|a| a.core.lock().check_engine_update());
                }
            });
        });
    }
}

fn sidebar_item(ui: &mut Ui, p: &Palette, label: &str, icon: &str, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, label));
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let fill = if active {
        p.accent.gamma_multiply(0.16)
    } else if resp.hovered() {
        p.subtle_hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 7.0, fill);
    let icon_color = if active { p.accent } else { p.text_dim };
    icons::paint(ui, icon, Rect::from_min_size(pos2(rect.left() + 10.0, rect.center().y - 8.0), Vec2::splat(16.0)), icon_color);
    let font = if active { semibold_size(13.0) } else { FontId::proportional(13.0) };
    ui.painter().text(pos2(rect.left() + 36.0, rect.center().y), egui::Align2::LEFT_CENTER, label, font, p.text);
    resp
}

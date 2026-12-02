//! The egui front end. Replaces the Vue renderer.
//!
//! Each frame renders from a `View` snapshot of the manager, and every user
//! action is queued as a closure that runs after rendering, outside the
//! snapshot borrow (and for dialogs, outside the manager lock).

mod icons;
#[cfg(target_os = "macos")]
mod macos;
mod menu;
mod onboarding;
mod rows;
mod settings;
mod theme;
mod thumbs;
mod toolbar;
mod view;
mod widgets;

#[cfg(test)]
mod tests;

use egui::{Key, Modifiers};

use crate::core::cookies::SafariAccess;
use crate::core::manager::Shared;
use theme::Palette;
use view::View;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    General,
    Downloads,
    Browser,
    /// Advanced: subtitles, chapters, side files.
    Files,
    /// Advanced: connection, filters, extra arguments.
    Network,
    About,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OnboardingPhase {
    /// Welcome; the download engine installs in the background.
    Welcome,
    Browser,
    Done,
}

/// Renderer-local UI state that resets on relaunch (the Vue `ui` store).
pub struct UiState {
    pub search_text: String,
    pub settings_open: bool,
    pub active_tab: Tab,
    pub onboarding_phase: OnboardingPhase,
    pub onboarding_selection: Option<String>,
    pub onboarding_custom_path: String,
    pub onboarding_initialised: bool,
    pub install_kicked: bool,
    pub project_menu_open: bool,
    pub editing_project: Option<String>,
    pub edit_name: String,
    pub focus_rename: bool,
    /// Last Safari check: (profile it was for, result).
    pub safari: Option<(String, SafariAccess)>,
    pub safari_recheck: bool,
    pub was_focused: bool,
    /// Browsers found on this computer (detected once, on demand).
    pub detected_browsers: Option<Vec<crate::core::browsers::InstalledBrowser>>,
    /// PNG icons of user-added browsers, by app path (None: no icon).
    pub custom_icons: std::collections::HashMap<String, Option<std::sync::Arc<[u8]>>>,
    /// Bring the settings window to the front on the next frame.
    pub focus_settings: bool,
    /// Browsers found in /Applications that Airfetch doesn't know by name.
    pub discovered_browsers: Option<Vec<crate::core::model::CustomBrowser>>,
    /// Error from the last "Add another browser…" attempt.
    pub add_browser_error: Option<String>,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            search_text: String::new(),
            settings_open: false,
            active_tab: Tab::General,
            onboarding_phase: OnboardingPhase::Welcome,
            onboarding_selection: None,
            onboarding_custom_path: String::new(),
            onboarding_initialised: false,
            install_kicked: false,
            project_menu_open: false,
            editing_project: None,
            edit_name: String::new(),
            focus_rename: false,
            safari: None,
            safari_recheck: false,
            was_focused: true,
            detected_browsers: None,
            custom_icons: Default::default(),
            focus_settings: false,
            discovered_browsers: None,
            add_browser_error: None,
        }
    }
}

/// What a queued action gets to work with.
pub struct Act<'a> {
    pub core: &'a Shared,
    pub ui: &'a mut UiState,
    pub ctx: &'a egui::Context,
}

type Action = Box<dyn FnOnce(&mut Act<'_>)>;

pub struct App {
    core: Shared,
    view: Option<View>,
    ui: UiState,
    thumbs: thumbs::ThumbCache,
    actions: Vec<Action>,
    #[cfg(target_os = "macos")]
    chrome: Option<macos::Chrome>,
    chrome_tried: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, core: Shared) -> Self {
        let app = Self::with_core(cc, core);
        app.core.startup();
        app
    }

    /// Set up the UI without the start-up probes and network checks.
    fn with_core(cc: &eframe::CreationContext<'_>, core: Shared) -> Self {
        let ctx = &cc.egui_ctx;
        egui_extras::install_image_loaders(ctx);
        theme::install_fonts(ctx);
        theme::style(ctx);
        ctx.set_visuals_of(egui::Theme::Dark, theme::visuals(&Palette::dark()));
        ctx.set_visuals_of(egui::Theme::Light, theme::visuals(&Palette::light()));
        ctx.options_mut(|o| o.theme_preference = egui::ThemePreference::System);

        core.lock().attach(ctx.clone());
        Self {
            core,
            view: None,
            ui: UiState::default(),
            thumbs: thumbs::ThumbCache::new(ctx),
            actions: Vec::new(),
            #[cfg(target_os = "macos")]
            chrome: None,
            chrome_tried: false,
        }
    }

    fn open_settings(&mut self) {
        self.ui.settings_open = true;
        self.ui.focus_settings = true;
    }

    /// The window shows the system blur (macOS) behind a transparent UI.
    fn blurred(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.chrome.as_ref().is_some_and(|c| c.blurred)
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    /// The empty toolbar was pressed: move the window (or double-click
    /// action). On macOS this has to happen during the mouse-down.
    fn title_bar_pressed(&self, ctx: &egui::Context) {
        #[cfg(target_os = "macos")]
        if let Some(c) = &self.chrome {
            c.title_bar_pressed();
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }

    fn push(&mut self, f: impl FnOnce(&mut Act<'_>) + 'static) {
        self.actions.push(Box::new(f));
    }

    fn refresh_view(&mut self) -> View {
        let m = self.core.lock();
        match self.view.take() {
            Some(v) if v.revision == m.revision => v,
            _ => View::build(&m),
        }
    }

    /// ⌘V / Ctrl+V downloads the clipboard, ⌘1–9 switch projects, ⌘,
    /// opens settings, Escape closes the settings sheet.
    fn shortcuts(&mut self, ctx: &egui::Context, view: &View) {
        let typing = ctx.egui_wants_keyboard_input();
        let pasted: Vec<String> = ctx.input(|i| {
            i.events.iter().filter_map(|e| if let egui::Event::Paste(t) = e { Some(t.clone()) } else { None }).collect()
        });
        if !typing && view.prefs.onboarding_completed {
            for text in pasted {
                self.push(move |a| toolbar::start_from_text(a.core, &text));
            }
        }
        if !typing {
            let keys = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
            for (i, key) in keys.into_iter().enumerate() {
                if ctx.input_mut(|inp| inp.consume_key(Modifiers::COMMAND, key))
                    && let Some(p) = view.projects.get(i)
                    && Some(&p.id) != view.active_project_id.as_ref()
                {
                    let id = p.id.clone();
                    self.push(move |a| {
                        a.core.lock().switch_project(&id);
                    });
                }
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Comma)) {
            self.open_settings();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.chrome_tried {
            self.chrome_tried = true;
            #[cfg(target_os = "macos")]
            {
                let blur = std::env::var_os("AIRFETCH_NO_BLUR").is_none();
                self.chrome = macos::Chrome::attach(&*frame, blur);
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(c) = &self.chrome {
            c.place_traffic_lights(toolbar::TOOLBAR_H as f64);
        }
        let _ = &frame;
        self.thumbs.poll(&ctx);
        let view = self.refresh_view();
        let p = Palette::for_dark(ui.visuals().dark_mode);
        self.shortcuts(&ctx, &view);

        egui::Panel::top("toolbar").exact_size(toolbar::TOOLBAR_H).show_separator_line(false).frame(egui::Frame::NONE).show(
            ui,
            |ui| {
                self.toolbar(ui, &p, &view);
            },
        );
        let page = if self.blurred() { egui::Color32::TRANSPARENT } else { p.bg };
        egui::CentralPanel::no_frame().frame(egui::Frame::new().fill(page)).show(ui, |ui| {
            self.update_banner(ui, &p, &view);
            self.error_banner(ui, &p, &view);
            self.page(ui, &p, &view);
        });
        self.onboarding_sheet(&ctx, &p, &view);
        self.settings_window(&ctx, &p, &view);

        self.ui.was_focused = ctx.input(|i| i.focused);
        self.view = Some(view);
        let actions = std::mem::take(&mut self.actions);
        let mut act = Act { core: &self.core, ui: &mut self.ui, ctx: &ctx };
        for a in actions {
            a(&mut act);
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        if self.blurred() { [0.0; 4] } else { Palette::for_dark(visuals.dark_mode).bg.to_normalized_gamma_f32() }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::core::app_update::install_on_quit(&self.core);
        self.core.lock().shutdown();
    }
}

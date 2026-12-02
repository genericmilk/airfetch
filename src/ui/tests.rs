//! Headless UI tests: the real `App` driven through egui_kittest, with the
//! manager's process spawning turned off.

use std::path::PathBuf;

use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::App;
use crate::core::manager::{Core, Paths, Shared};
use crate::core::model::Status;

struct Fixture {
    core: Shared,
    paths: Paths,
}

/// A manager over a temp data folder. `prefs` seeds prefs.json; `managed`
/// puts a fake managed yt-dlp in place so onboarding skips the install.
fn fixture(prefs: Option<&str>, managed: bool) -> Fixture {
    let base = std::env::temp_dir().join(format!("airfetch-ui-{}", crate::core::uuid()));
    let paths = Paths { user_data: base.join("data"), downloads: base.join("Downloads") };
    std::fs::create_dir_all(paths.user_data.join("bin")).unwrap();
    if let Some(p) = prefs {
        std::fs::write(paths.prefs(), p).unwrap();
    }
    if managed {
        std::fs::write(paths.user_data.join("bin").join(crate::core::ytdlp::BIN_NAME), b"").unwrap();
    }
    let core = Core::new(paths.clone());
    {
        let mut m = core.lock();
        m.spawn_jobs = false;
        m.ytdlp_path = Some(PathBuf::from("/bin/yt-dlp"));
    }
    Fixture { core, paths }
}

fn harness(core: &Shared) -> Harness<'static, App> {
    let core = core.clone();
    let mut h = Harness::builder().with_size([1000.0, 680.0]).build_eframe(move |cc| App::with_core(cc, core));
    // Don't depend on what's installed on the machine running the tests.
    h.state_mut().ui.discovered_browsers = Some(Vec::new());
    h.state_mut().ui.detected_browsers = Some(Vec::new());
    h
}

fn right_click_at(h: &mut Harness<'_, App>, pos: egui::Pos2) {
    h.event(Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(2);
}

const DONE: &str = r#"{"onboardingCompleted":true}"#;

#[test]
fn onboarding_picks_a_browser_and_finishes() {
    let f = fixture(None, true);
    let mut h = harness(&f.core);
    // Pretend Chrome (used recently) and Safari are installed.
    let found = |id: &str, profile: bool| crate::core::browsers::InstalledBrowser {
        id: id.into(),
        has_profile: profile,
        last_used: profile.then(std::time::SystemTime::now),
    };
    let state = h.state_mut();
    state.ui.detected_browsers = Some(vec![found("chrome", true), found("safari", false)]);
    state.ui.onboarding_initialised = false;
    state.ui.onboarding_selection = None;
    h.run_steps(3);
    assert!(h.query_by_label("Welcome to Airfetch").is_some());
    h.get_by_label("Get Started").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.onboarding_selection.as_deref(), Some("chrome"), "most recently used browser is pre-selected");
    assert!(h.query_by_label("Firefox").is_none(), "browsers not on this computer stay folded away");
    h.get_by_label("Safari").click();
    h.run_steps(2);
    h.get_by_label("Continue").click();
    h.run_steps(3);
    assert!(h.query_by_label("You're all set").is_some());
    h.get_by_label("Back").click();
    h.run_steps(2);
    h.get_by_label("Don't use a browser").click();
    h.run_steps(2);
    h.get_by_label("Continue").click();
    h.run_steps(2);
    assert!(!f.core.lock().prefs.onboarding_completed, "nothing is saved until the last step");
    h.get_by_label("Start Downloading").click();
    h.run_steps(3);
    let m = f.core.lock();
    assert!(m.prefs.onboarding_completed);
    assert_eq!(m.prefs.cookies_browser, "none");
    let saved = std::fs::read_to_string(f.paths.prefs()).unwrap();
    assert!(saved.contains(r#""onboardingCompleted": true"#));
}

#[test]
fn paste_starts_one_download_per_line_unless_typing() {
    let f = fixture(Some(DONE), true);
    let mut h = harness(&f.core);
    h.run_steps(2);
    h.event(Event::Paste("https://example.com/a\n\n https://example.com/b \r\n".into()));
    h.run_steps(2);
    assert_eq!(f.core.lock().jobs.len(), 2);
    assert!(h.query_by_label("History").is_some(), "rows replace the empty state");

    // With the search box focused, a paste is text, not a download.
    h.get_by_role(egui::Role::TextInput).click();
    h.run_steps(1);
    h.event(Event::Paste("https://example.com/c".into()));
    h.run_steps(2);
    assert_eq!(f.core.lock().jobs.len(), 2);
}

#[test]
fn row_actions_pause_resume_and_cancel() {
    let f = fixture(Some(DONE), true);
    let id = f.core.lock().start("https://example.com/v").unwrap();
    let mut h = harness(&f.core);
    h.run_steps(2);
    h.get_by_label("Pause download").click();
    h.run_steps(2);
    assert_eq!(f.core.lock().jobs[0].status, Status::Paused);
    h.get_by_label("Resume download").click();
    h.run_steps(2);
    assert_eq!(f.core.lock().jobs[0].status, Status::Running);
    h.get_by_label("Cancel download").click();
    h.run_steps(2);
    let m = f.core.lock();
    assert!(m.jobs.is_empty());
    let item = &m.active_project().unwrap().history[0];
    assert_eq!((item.id.as_str(), item.status.as_str()), (id.as_str(), "cancelled"));
}

#[test]
fn history_menu_removes_an_item() {
    let f = fixture(Some(DONE), true);
    {
        let mut m = f.core.lock();
        let id = m.start("https://example.com/keep").unwrap();
        m.on_exit(&id, 1);
        let id = m.start("https://example.com/drop").unwrap();
        m.on_exit(&id, 1);
    }
    let mut h = harness(&f.core);
    h.run_steps(2);
    // [header "More", row 1 "More", row 2 "More"]; row 1 is the newest.
    h.get_all_by_label("More").nth(1).unwrap().click();
    h.run_steps(2);
    h.get_by_label("Remove from history").click();
    h.run_steps(2);
    let m = f.core.lock();
    let hist = &m.active_project().unwrap().history;
    assert_eq!(hist.len(), 1);
    assert_eq!(hist[0].url, "https://example.com/keep");
}

#[test]
fn shortcuts_switch_projects_and_toggle_settings() {
    let f = fixture(Some(DONE), true);
    let (first, second) = {
        let mut m = f.core.lock();
        let first = m.prefs.projects[0].id.clone();
        let second = m.create_project("Second");
        m.switch_project(&first);
        (first, second)
    };
    let mut h = harness(&f.core);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num2);
    h.run_steps(2);
    assert_eq!(f.core.lock().prefs.active_project_id.as_deref(), Some(second.as_str()));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num1);
    h.run_steps(2);
    assert_eq!(f.core.lock().prefs.active_project_id.as_deref(), Some(first.as_str()));

    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    h.run_steps(2);
    assert!(h.state().ui.settings_open);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().ui.settings_open);
}

#[test]
fn settings_toggles_and_mode_write_prefs() {
    let f = fixture(Some(DONE), true);
    let mut h = harness(&f.core);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    h.run_steps(2);
    assert!(h.query_by_label("Files & Subtitles").is_none(), "advanced pages are hidden by default");
    h.get_by_label("Show advanced options").click();
    h.run_steps(2);
    assert!(f.core.lock().prefs.advanced_options);
    h.get_by_label("Files & Subtitles").click();
    h.run_steps(2);
    h.get_by_label("Add chapter markers").click();
    h.run_steps(2);
    assert!(f.core.lock().prefs.defaults.embed_chapters);
    h.get_by_label("Downloads").click();
    h.run_steps(2);
    h.get_by_label("Skip sponsor segments").scroll_to_me();
    h.run_steps(3);
    h.get_by_label("Skip sponsor segments").click();
    h.run_steps(2);
    assert!(f.core.lock().prefs.defaults.sponsor_block_remove);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().ui.settings_open);
    h.get_by_label("Audio").click();
    h.run_steps(2);
    let m = f.core.lock();
    assert_eq!(m.prefs.defaults.mode, "audio");
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(f.paths.prefs()).unwrap()).unwrap();
    assert_eq!(saved["defaults"]["embedChapters"], true);
    assert_eq!(saved["advancedOptions"], true);
    assert!(saved["defaults"].get("outputDirectory").is_none());
}

#[test]
fn custom_browsers_are_listed_selectable_and_removable() {
    use crate::core::model::{BrowserEngine, CustomBrowser};
    let f = fixture(Some(DONE), true);
    let mut h = harness(&f.core);
    let ardia = CustomBrowser {
        id: "custom:ardia".into(),
        name: "Ardia".into(),
        app_path: "/nonexistent/Ardia.app".into(),
        engine: BrowserEngine::Chromium,
        data_dir: "/nonexistent/data".into(),
        keychain_service: Some("Ardia Safe Storage".into()),
    };
    h.state_mut().ui.discovered_browsers = Some(vec![ardia.clone()]);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    h.run_steps(2);
    h.get_by_label("Browser").click();
    h.run_steps(2);
    assert!(h.query_by_label("Add another browser…").is_some());
    h.get_by_label("Ardia").click();
    h.run_steps(3);
    {
        let m = f.core.lock();
        assert_eq!(m.prefs.cookies_browser, "custom:ardia");
        assert_eq!(m.prefs.custom_browsers, vec![ardia.clone()], "a found browser is remembered once chosen");
    }
    // Jobs carry the browser's details for the cookie step.
    let id = f.core.lock().start("https://example.com/v").unwrap();
    assert_eq!(f.core.lock().jobs.iter().find(|j| j.id == id).unwrap().options.custom_browser.as_ref(), Some(&ardia));
    h.state_mut().ui.discovered_browsers = Some(Vec::new());
    h.run_steps(2);
    h.get_by_label("Remove Ardia").click();
    h.run_steps(3);
    let m = f.core.lock();
    assert!(m.prefs.custom_browsers.is_empty());
    assert_eq!(m.prefs.cookies_browser, "none");
}

#[test]
fn project_menu_creates_and_switches() {
    let f = fixture(Some(DONE), true);
    let mut h = harness(&f.core);
    h.run_steps(2);
    h.get_by_label("Project Default").click();
    h.run_steps(2);
    h.get_by_label("New project").click();
    h.run_steps(3);
    {
        let m = f.core.lock();
        assert_eq!(m.prefs.projects.len(), 2);
        assert_eq!(m.active_project().unwrap().name, "Project 2");
    }
    assert!(h.state().ui.editing_project.is_some(), "a new project opens in rename mode");
}

#[test]
fn right_click_menus_on_downloads_and_empty_space() {
    let f = fixture(Some(DONE), true);
    let mut h = harness(&f.core);
    h.run_steps(2);
    right_click_at(&mut h, egui::pos2(60.0, 640.0));
    h.get_by_label("Settings…").click();
    h.run_steps(2);
    assert!(h.state().ui.settings_open);
    h.state_mut().ui.settings_open = false;

    f.core.lock().start("https://example.com/v").unwrap();
    h.run_steps(2);
    h.get_by_role(egui::Role::ListItem).click_secondary();
    h.run_steps(2);
    assert!(h.query_by_label("Settings…").is_none(), "the row's menu, not the page's");
    h.get_by_label("Pause").click();
    h.run_steps(2);
    assert_eq!(f.core.lock().jobs[0].status, Status::Paused);
    h.get_by_role(egui::Role::ListItem).click_secondary();
    h.run_steps(2);
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(f.core.lock().jobs.is_empty());
}

#[test]
fn an_open_menu_stays_with_its_item_when_the_list_moves() {
    let f = fixture(Some(DONE), true);
    let fail = |url: &str| {
        let mut m = f.core.lock();
        let id = m.start(url).unwrap();
        m.on_exit(&id, 1);
    };
    fail("https://example.com/keep");
    fail("https://example.com/drop");
    let mut h = harness(&f.core);
    h.run_steps(2);
    h.get_all_by_role(egui::Role::ListItem).next().unwrap().click_secondary();
    h.run_steps(2);
    fail("https://example.com/newer");
    h.run_steps(2);
    h.get_by_label("Remove from history").click();
    h.run_steps(2);
    let m = f.core.lock();
    let urls: Vec<_> = m.active_project().unwrap().history.iter().map(|i| i.url.as_str()).collect();
    assert_eq!(urls, ["https://example.com/newer", "https://example.com/keep"]);
}

#[test]
fn text_field_menu_keeps_the_selection_and_edits() {
    let f = fixture(Some(DONE), true);
    f.core.lock().start("https://example.com/v").unwrap();
    let mut h = harness(&f.core);
    h.run_steps(2);
    h.get_by_role(egui::Role::TextInput).click();
    h.run_steps(1);
    h.event(Event::Text("example".into()));
    h.run_steps(2);
    h.get_by_role(egui::Role::TextInput).click_secondary();
    h.run_steps(2);
    h.get_by_label("Select All").click();
    h.run_steps(2);
    h.get_by_role(egui::Role::TextInput).click_secondary();
    h.run_steps(2);
    h.get_by_label("Cut").click();
    h.run_steps(1);
    assert_eq!(h.state().ui.search_text, "");
    h.event(Event::Text("again".into()));
    h.run_steps(2);
    assert_eq!(h.state().ui.search_text, "again", "the field is focused again after the menu");
}

#[test]
fn right_click_menus_inside_the_project_menu_leave_it_open() {
    let f = fixture(Some(DONE), true);
    let mut h = harness(&f.core);
    h.run_steps(2);
    h.get_by_label("Project Default").click();
    h.run_steps(2);
    h.get_by_label("Default").click_secondary();
    h.run_steps(2);
    h.get_by_label("Rename…").click();
    h.run_steps(3);
    assert!(h.state().ui.project_menu_open);
    assert!(h.state().ui.editing_project.is_some());
    h.get_by_role(egui::Role::TextInput).click_secondary();
    h.run_steps(2);
    h.get_by_label("Select All").click();
    h.run_steps(2);
    assert!(h.state().ui.project_menu_open);
    h.event(Event::Text("Music".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(f.core.lock().active_project().unwrap().name, "Music");
}

/// Renders key screens to PNGs for eyeballing:
/// `AIRFETCH_SNAPSHOT_DIR=/tmp/shots cargo test render_screens -- --ignored`.
/// Set `AIRFETCH_TEST_THUMB` to an image URL to see real thumbnails.
#[test]
#[ignore = "visual check; writes PNGs"]
fn render_screens() {
    let dir = PathBuf::from(std::env::var("AIRFETCH_SNAPSHOT_DIR").expect("AIRFETCH_SNAPSHOT_DIR"));
    std::fs::create_dir_all(&dir).unwrap();
    let thumb = std::env::var("AIRFETCH_TEST_THUMB").ok();
    let f = fixture(Some(DONE), true);
    {
        let mut m = f.core.lock();
        let meta = |id: &str, title: &str| {
            format!(
                "[AFMETA]{id}\x1f{title}\x1fNA\x1fSome Uploader\x1f{}\x1fNA\x1fNA\x1fNA",
                thumb.clone().unwrap_or("NA".into())
            )
        };
        for (title, status) in [("Finished clip", 0), ("Broken clip", 1)] {
            let id = m.start("https://example.com/watch?v=x").unwrap();
            m.on_stdout(&id, &meta("abc", title));
            m.on_stderr(&id, "ERROR: [generic] Unable to download webpage: HTTP Error 404: Not Found");
            m.on_exit(&id, status);
        }
        m.prefs.max_concurrent_downloads = serde_json::Value::from(3);
        let a = m.start("https://example.com/a").unwrap();
        m.on_stdout(&a, &meta("a1", "Downloading something long enough to need an ellipsis at the end of the row title"));
        m.on_stdout(&a, "[AFPROG]downloading\x1f 62.0%\x1f00:42\x1f3.1MiB/s\x1f30MiB\x1f48MiB\x1fa1\x1fNA");
        let b = m.start("https://example.com/b").unwrap();
        m.on_stdout(&b, "[youtube] Extracting URL: https://example.com/b");
        let c = m.start("https://example.com/c").unwrap();
        m.on_stdout(&c, &meta("c1", "Paused at a third"));
        m.on_stdout(&c, "[AFPROG]downloading\x1f 33%\x1f\x1f\x1f\x1f\x1fc1\x1fNA");
        m.pause(&c);
        m.start("https://example.com/queued").unwrap();
    }
    let core = f.core.clone();
    let mut h = Harness::builder().with_size([1000.0, 680.0]).wgpu().build_eframe(move |cc| App::with_core(cc, core));
    let shot = |h: &mut Harness<'_, App>, name: &str| {
        for _ in 0..40 {
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        h.render().unwrap().save(dir.join(format!("{name}.png"))).unwrap();
    };
    shot(&mut h, "main");
    h.get_all_by_role(egui::Role::ListItem).next().unwrap().click_secondary();
    shot(&mut h, "menu-job");
    h.key_press(Key::Escape);
    h.run_steps(2);
    h.get_all_by_role(egui::Role::ListItem).nth(4).unwrap().click_secondary();
    h.run_steps(3);
    h.get_by_label("Remove from history").hover();
    shot(&mut h, "menu-history");
    h.key_press(Key::Escape);
    h.run_steps(2);
    h.get_by_role(egui::Role::TextInput).click_secondary();
    shot(&mut h, "menu-text");
    h.key_press(Key::Escape);
    h.run_steps(2);
    h.get_by_label("Project Default").click();
    shot(&mut h, "projects");
    h.get_by_label("Default").click_secondary();
    shot(&mut h, "menu-project");
    h.key_press(Key::Escape);
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    shot(&mut h, "settings-general");
    h.get_by_label("Downloads").click();
    shot(&mut h, "settings-downloads");
    h.get_by_label("Browser").click();
    shot(&mut h, "settings-browser");
    h.get_by_label("Show advanced options").click();
    h.run_steps(3);
    h.get_by_label("Network & Limits").click();
    shot(&mut h, "settings-network");
    h.get_by_label("About").click();
    shot(&mut h, "settings-about");

    // Fresh install: empty window and the three setup steps.
    let f = fixture(None, true);
    let core = f.core.clone();
    let mut h = Harness::builder().with_size([1000.0, 680.0]).wgpu().build_eframe(move |cc| App::with_core(cc, core));
    shot(&mut h, "onboarding-1-welcome");
    h.get_by_label("Get Started").click();
    shot(&mut h, "onboarding-2-browser");
    h.get_by_label("Continue").click();
    h.run_steps(2);
    shot(&mut h, "onboarding-3-done");
    h.get_by_label("Start Downloading").click();
    h.run_steps(2);
    shot(&mut h, "empty");
    h.ctx.set_theme(egui::Theme::Light);
    shot(&mut h, "empty-light");
    right_click_at(&mut h, egui::pos2(60.0, 500.0));
    shot(&mut h, "menu-page-light");
    h.key_press(Key::Escape);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    h.run_steps(2);
    h.get_by_label("Downloads").click();
    shot(&mut h, "settings-light");
}

#[test]
fn onboarding_without_installed_browsers_defaults_to_public_downloads() {
    let f = fixture(None, true);
    let mut h = harness(&f.core);
    h.state_mut().ui.onboarding_initialised = false;
    h.state_mut().ui.onboarding_selection = None;
    h.run_steps(3);
    h.get_by_label("Get Started").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.onboarding_selection.as_deref(), Some("none"));
    assert!(h.query_by_label("Safari").is_none());
    assert!(h.query_by_label("Add another browser…").is_some());
}

#[test]
fn switching_browser_discards_the_previous_browsers_profile() {
    let f =
        fixture(Some(r#"{"onboardingCompleted":true,"cookiesBrowser":"firefox","cookiesProfile":"/old/firefox/profile"}"#), true);
    let mut h = harness(&f.core);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    h.run_steps(2);
    h.get_by_label("Browser").click();
    h.run_steps(2);
    h.get_by_label("Don't use a browser").click();
    h.run_steps(3);
    assert_eq!(f.core.lock().prefs.cookies_browser, "none");
    assert!(f.core.lock().prefs.cookies_profile.is_empty());
}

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
    Harness::builder().with_size([1000.0, 680.0]).build_eframe(move |cc| App::with_core(cc, core))
}

const DONE: &str = r#"{"onboardingCompleted":true}"#;

#[test]
fn onboarding_picks_a_browser_and_finishes() {
    let f = fixture(None, true);
    let mut h = harness(&f.core);
    h.run_steps(3);
    assert!(h.query_by_label("Welcome to Airfetch").is_some(), "browser phase shows when the engine is installed");
    h.get_by_label("Firefox").click();
    h.run_steps(2);
    h.get_by_label("Continue").click();
    h.run_steps(3);
    let m = f.core.lock();
    assert!(m.prefs.onboarding_completed);
    assert_eq!(m.prefs.cookies_browser, "firefox");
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
    h.get_by_label("Processing").click();
    h.run_steps(2);
    h.get_by_label("Embed chapter markers").click();
    h.run_steps(2);
    assert!(f.core.lock().prefs.defaults.embed_chapters);
    h.get_by_label("Close (Esc)").click();
    h.run_steps(2);
    h.get_by_label("Audio").click();
    h.run_steps(2);
    let m = f.core.lock();
    assert_eq!(m.prefs.defaults.mode, "audio");
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(f.paths.prefs()).unwrap()).unwrap();
    assert_eq!(saved["defaults"]["embedChapters"], true);
    assert!(saved["defaults"].get("outputDirectory").is_none());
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
    h.get_by_label("Project Default").click();
    shot(&mut h, "projects");
    h.key_press(Key::Escape);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    shot(&mut h, "settings-general");
    h.get_by_label("Cookies").click();
    shot(&mut h, "settings-cookies");
    h.get_by_label("About").click();
    shot(&mut h, "settings-about");
}

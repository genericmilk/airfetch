//! OS integration: notifications, Finder/Explorer, clipboard, file dialogs.

use std::path::PathBuf;

use super::log;

pub const BUNDLE_ID: &str = "com.peterday.airfetch";

/// What a notification click should do.
pub enum ClickAction {
    Reveal(String),
    Focus,
    InstallUpdate,
}

/// Show a desktop notification. Clicks are delivered to `on_click` on a
/// background thread (macOS and Linux; Windows toasts have no click hook).
pub fn notify(title: &str, body: &str, action: ClickAction, on_click: impl FnOnce(ClickAction) + Send + 'static) {
    let (title, body) = (title.to_string(), body.to_string());
    std::thread::spawn(move || {
        #[cfg(target_os = "macos")]
        {
            let _ = mac_notification_sys::set_application(BUNDLE_ID);
            let mut n = mac_notification_sys::Notification::new();
            n.wait_for_click(true);
            match mac_notification_sys::send_notification(&title, None, &body, Some(&n)) {
                Ok(mac_notification_sys::NotificationResponse::Click) => on_click(action),
                Ok(_) => {}
                Err(e) => log("info", &format!("notification failed: {e}")),
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let mut n = notify_rust::Notification::new();
            n.summary(&title).body(&body).appname("Airfetch").action("default", "Open");
            match n.show() {
                Ok(handle) => handle.wait_for_action(|a| {
                    if a == "default" {
                        on_click(action);
                    }
                }),
                Err(e) => log("info", &format!("notification failed: {e}")),
            }
        }
        #[cfg(windows)]
        {
            let _ = (action, on_click);
            let mut n = notify_rust::Notification::new();
            n.summary(&title).body(&body).app_id(BUNDLE_ID);
            if let Err(e) = n.show() {
                log("info", &format!("notification failed: {e}"));
            }
        }
    });
}

/// `shell.showItemInFolder`.
pub fn reveal(path: &str) {
    if path.is_empty() {
        return;
    }
    if let Err(e) = opener::reveal(path) {
        log("info", &format!("reveal failed: {e}"));
    }
}

/// `shell.openPath`: returns an error message on failure.
pub fn open_path(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    opener::open(path).err().map(|e| e.to_string())
}

pub fn open_full_disk_access() {
    if cfg!(target_os = "macos") {
        let _ = opener::open("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles");
    }
}

pub fn read_clipboard() -> String {
    arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default()
}

/// Pick an application (a `.app` on macOS, an `.exe` on Windows).
pub fn choose_app() -> Option<String> {
    let mut d = rfd::FileDialog::new().set_title("Choose a browser");
    if cfg!(target_os = "macos") {
        d = d.set_directory("/Applications").add_filter("Applications", &["app"]);
    } else if cfg!(windows) {
        d = d.add_filter("Programs", &["exe"]);
    }
    d.pick_file().map(path_string)
}

pub fn choose_folder(initial: Option<&str>) -> Option<String> {
    let mut d = rfd::FileDialog::new();
    if let Some(dir) = initial.filter(|s| !s.is_empty()) {
        d = d.set_directory(dir);
    }
    d.set_can_create_directories(true).pick_folder().map(path_string)
}

/// `filters`: (name, extensions); an empty list allows every file.
pub fn choose_file(filters: &[(&str, &[&str])]) -> Option<String> {
    let mut d = rfd::FileDialog::new();
    for (name, exts) in filters {
        d = d.add_filter(*name, exts);
    }
    d.pick_file().map(path_string)
}

fn path_string(p: PathBuf) -> String {
    p.to_string_lossy().into_owned()
}

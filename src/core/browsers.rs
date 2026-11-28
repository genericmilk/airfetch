//! Local browser discovery. Checks application/profile locations only; never reads cookies.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::args::BROWSERS;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledBrowser {
    pub id: String,
    /// A profile directory suggests this browser has been used on this account.
    pub has_profile: bool,
    /// Newest modification time among its profile folders: a hint for which
    /// browser the person actually uses.
    pub last_used: Option<SystemTime>,
}

pub fn detect() -> Vec<InstalledBrowser> {
    let home = super::home_dir();
    let mut roots = vec![PathBuf::from("/Applications"), home.join("Applications"), PathBuf::from("/System/Applications")];
    if cfg!(windows) {
        roots = ["LOCALAPPDATA", "PROGRAMFILES", "PROGRAMFILES(X86)"]
            .iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from)
            .collect();
    }
    let config = dirs::config_dir().unwrap_or_else(|| home.join(".config"));
    detect_at(super::platform(), &home, &config, &roots)
}

fn detect_at(platform: &str, home: &Path, config: &Path, app_roots: &[PathBuf]) -> Vec<InstalledBrowser> {
    let mut found = Vec::new();
    for b in BROWSERS.iter().filter(|b| b.id != "none") {
        let (app, profiles): (&str, Vec<PathBuf>) = match platform {
            "darwin" => {
                let (app, profile) = match b.id {
                    "safari" => ("Safari.app", "Safari"),
                    "chrome" => ("Google Chrome.app", "Application Support/Google/Chrome"),
                    "chromeCanary" => ("Google Chrome Canary.app", "Application Support/Google/Chrome Canary"),
                    "arc" => ("Arc.app", "Application Support/Arc/User Data"),
                    "dia" => ("Dia.app", "Application Support/Dia/User Data"),
                    "firefox" => ("Firefox.app", "Application Support/Firefox/Profiles"),
                    "edge" => ("Microsoft Edge.app", "Application Support/Microsoft Edge"),
                    "brave" => ("Brave Browser.app", "Application Support/BraveSoftware/Brave-Browser"),
                    "vivaldi" => ("Vivaldi.app", "Application Support/Vivaldi"),
                    "opera" => ("Opera.app", "Application Support/com.operasoftware.Opera"),
                    "chromium" => ("Chromium.app", "Application Support/Chromium"),
                    _ => continue,
                };
                (app, vec![home.join("Library").join(profile)])
            }
            "win32" => {
                let (app, profile) = match b.id {
                    "chrome" => ("Google/Chrome/Application/chrome.exe", "Google/Chrome/User Data"),
                    "chromeCanary" => ("Google/Chrome SxS/Application/chrome.exe", "Google/Chrome SxS/User Data"),
                    "firefox" => ("Mozilla Firefox/firefox.exe", "Mozilla/Firefox/Profiles"),
                    "edge" => ("Microsoft/Edge/Application/msedge.exe", "Microsoft/Edge/User Data"),
                    "brave" => ("BraveSoftware/Brave-Browser/Application/brave.exe", "BraveSoftware/Brave-Browser/User Data"),
                    "vivaldi" => ("Vivaldi/Application/vivaldi.exe", "Vivaldi/User Data"),
                    "opera" => ("Programs/Opera/opera.exe", "Opera Software/Opera Stable"),
                    "chromium" => ("Chromium/Application/chrome.exe", "Chromium/User Data"),
                    _ => continue,
                };
                let mut profiles = vec![config.join(profile)];
                profiles.extend(app_roots.iter().map(|r| r.join(profile)));
                (app, profiles)
            }
            _ => {
                let (app, profile) = match b.id {
                    "chrome" => ("google-chrome", "google-chrome"),
                    "chromeCanary" => ("google-chrome-unstable", "google-chrome-unstable"),
                    "firefox" => ("firefox", "../.mozilla/firefox"),
                    "edge" => ("microsoft-edge", "microsoft-edge"),
                    "brave" => ("brave-browser", "BraveSoftware/Brave-Browser"),
                    "vivaldi" => ("vivaldi", "vivaldi"),
                    "opera" => ("opera", "opera"),
                    "chromium" => ("chromium", "chromium"),
                    _ => continue,
                };
                let mut profiles = vec![config.join(profile)];
                if b.id == "firefox" {
                    profiles = vec![home.join(".mozilla/firefox")];
                    profiles.extend([
                        home.join("snap/firefox/common/.mozilla/firefox"),
                        home.join(".var/app/org.mozilla.firefox/.mozilla/firefox"),
                    ]);
                }
                if b.id == "chromium" {
                    profiles.push(home.join("snap/chromium/common/chromium"));
                }
                (app, profiles)
            }
        };
        let has_profile = profiles.iter().any(|p| p.is_dir());
        let last_used = profiles.iter().filter_map(|p| last_modified(p)).max();
        let installed = if platform == "linux" {
            ["/usr/bin", "/usr/local/bin", "/snap/bin", "/opt/bin"].iter().any(|r| Path::new(r).join(app).is_file())
        } else {
            app_roots.iter().any(|r| r.join(app).exists())
        };
        if installed || has_profile {
            found.push(InstalledBrowser { id: b.id.into(), has_profile, last_used });
        }
    }
    // Most recently used first; browsers without a profile last.
    found.sort_by_key(|b| (!b.has_profile, std::cmp::Reverse(b.last_used)));
    found
}

/// The folder's own mtime, or that of its newest direct child (profile
/// roots often stay put while files inside them change).
fn last_modified(dir: &Path) -> Option<SystemTime> {
    let own = std::fs::metadata(dir).ok().filter(|m| m.is_dir())?.modified().ok();
    let child = std::fs::read_dir(dir).ok()?.flatten().take(64).filter_map(|e| e.metadata().ok()?.modified().ok()).max();
    own.max(child)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_apps_and_profiles_without_reading_private_data() {
        let root = std::env::temp_dir().join(format!("airfetch-browsers-{}", super::super::uuid()));
        let home = root.join("home");
        let apps = root.join("Applications");
        std::fs::create_dir_all(apps.join("Safari.app")).unwrap();
        std::fs::create_dir_all(home.join("Library/Application Support/Firefox/Profiles")).unwrap();
        let found = detect_at("darwin", &home, &home.join(".config"), &[apps]);
        let ids: Vec<(&str, bool)> = found.iter().map(|b| (b.id.as_str(), b.has_profile)).collect();
        assert_eq!(ids, vec![("firefox", true), ("safari", false)]);
        assert!(found[0].last_used.is_some() && found[1].last_used.is_none());
        assert!(detect_at("win32", &home, &home.join(".config"), &[]).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn most_recently_used_browser_comes_first() {
        let root = std::env::temp_dir().join(format!("airfetch-browsers-{}", super::super::uuid()));
        let home = root.join("home");
        std::fs::create_dir_all(home.join("Library/Safari")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::create_dir_all(home.join("Library/Application Support/Google/Chrome")).unwrap();
        std::fs::write(home.join("Library/Application Support/Google/Chrome/Local State"), b"{}").unwrap();
        let found = detect_at("darwin", &home, &home.join(".config"), &[]);
        assert_eq!(found.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["chrome", "safari"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn detects_windows_local_profiles_and_linux_sandbox_profiles() {
        let root = std::env::temp_dir().join(format!("airfetch-browsers-{}", super::super::uuid()));
        let local = root.join("AppData/Local");
        let roaming = root.join("AppData/Roaming");
        std::fs::create_dir_all(local.join("Google/Chrome/User Data")).unwrap();
        assert!(detect_at("win32", &root, &roaming, &[local]).iter().any(|b| b.id == "chrome" && b.has_profile));
        std::fs::create_dir_all(root.join(".var/app/org.mozilla.firefox/.mozilla/firefox")).unwrap();
        assert!(detect_at("linux", &root, &root.join(".config"), &[]).iter().any(|b| b.id == "firefox" && b.has_profile));
        std::fs::remove_dir_all(root).unwrap();
    }
}

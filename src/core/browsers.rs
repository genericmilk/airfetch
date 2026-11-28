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
    } else if !cfg!(target_os = "macos") {
        roots = ["/usr/bin", "/usr/local/bin", "/snap/bin", "/opt/bin"].iter().map(PathBuf::from).collect();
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
        let installed = app_roots.iter().any(|r| r.join(app).exists());
        // Only browsers that are actually installed; a leftover profile
        // folder from an uninstalled browser isn't worth offering.
        if installed {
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

// ───────────────────────────────────────── user-added browsers ─────

use super::model::{BrowserEngine, CustomBrowser};

/// Turn a browser app the user picked (or one found on disk) into a
/// `CustomBrowser`: its name, engine, data folder and Keychain entry.
/// Reads only app metadata and folder names, never cookies.
pub fn inspect_app(app: &Path) -> Result<CustomBrowser, String> {
    let home = super::home_dir();
    let support = dirs::config_dir().unwrap_or_else(|| home.join(".config"));
    let local = dirs::data_local_dir().unwrap_or_else(|| support.clone());
    inspect_app_in(app, &[support, local, home.clone()])
}

fn plist_value(app: &Path, key: &str) -> Option<String> {
    let plist = std::fs::read_to_string(app.join("Contents/Info.plist")).ok()?;
    // Info.plist is XML here; a tiny scan avoids a plist dependency.
    let at = plist.find(&format!("<key>{key}</key>"))?;
    let rest = &plist[at..];
    let start = rest.find("<string>")? + "<string>".len();
    let end = rest[start..].find("</string>")?;
    Some(rest[start..start + end].trim().to_string()).filter(|s| !s.is_empty())
}

fn engine_of(app: &Path) -> Option<BrowserEngine> {
    let frameworks = app.join("Contents/Frameworks");
    if let Ok(entries) = std::fs::read_dir(&frameworks) {
        for e in entries.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            // Electron and CEF apps embed Chromium too, but aren't browsers.
            let framework = n.ends_with("framework.framework") && !n.contains("electron") && !n.contains("embedded");
            if framework && (n.contains("chrom") || n.contains("browser") || n.contains("edge") || n.contains("opera")) {
                return Some(BrowserEngine::Chromium);
            }
        }
    }
    let macos = app.join("Contents/MacOS");
    if macos.join("XUL").exists() || macos.join("libxul.dylib").exists() {
        return Some(BrowserEngine::Firefox);
    }
    None
}

/// Find a folder under `root` (up to 3 levels) holding `marker`.
fn find_marker(root: &Path, marker: &str, depth: usize) -> Option<PathBuf> {
    if root.join(marker).is_file() {
        return Some(root.to_path_buf());
    }
    if depth == 0 {
        return None;
    }
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    dirs.iter().take(40).find_map(|d| find_marker(d, marker, depth - 1))
}

fn slug(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

fn inspect_app_in(app: &Path, roots: &[PathBuf]) -> Result<CustomBrowser, String> {
    let stem = app.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = plist_value(app, "CFBundleName").unwrap_or_else(|| stem.clone());
    let bundle_id = plist_value(app, "CFBundleIdentifier");
    let engine = engine_of(app);
    let marker_for = |e: BrowserEngine| if e == BrowserEngine::Firefox { "profiles.ini" } else { "Local State" };
    let mut candidates: Vec<String> = vec![name.clone(), name.replace(' ', ""), stem.clone()];
    candidates.extend(bundle_id.clone());
    let mut data_dir = None;
    let mut found_engine = engine;
    'outer: for root in roots {
        for c in &candidates {
            let dir = root.join(c);
            if !dir.is_dir() {
                continue;
            }
            for e in engine.map(|e| vec![e]).unwrap_or_else(|| vec![BrowserEngine::Chromium, BrowserEngine::Firefox]) {
                if let Some(d) = find_marker(&dir, marker_for(e), 3) {
                    data_dir = Some(d);
                    found_engine = Some(e);
                    break 'outer;
                }
            }
        }
    }
    let Some(engine) = found_engine else {
        return Err(format!("{name} doesn't look like a Chromium or Firefox based browser."));
    };
    let data_dir =
        data_dir.ok_or_else(|| format!("Couldn't find where {name} keeps its sign-ins. Open {name} once, then try again."))?;
    let keychain_service =
        (engine == BrowserEngine::Chromium && cfg!(target_os = "macos")).then(|| format!("{name} Safe Storage"));
    Ok(CustomBrowser {
        id: format!("custom:{}", slug(&name)),
        name,
        app_path: app.to_string_lossy().into_owned(),
        engine,
        data_dir: data_dir.to_string_lossy().into_owned(),
        keychain_service,
    })
}

/// The app's icon as PNG bytes (macOS: converted from its .icns with
/// `sips`, cached in the temp folder).
pub fn app_icon_png(app: &Path) -> Option<Vec<u8>> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let file = plist_value(app, "CFBundleIconFile")?;
    let file = if file.ends_with(".icns") { file } else { format!("{file}.icns") };
    let icns = app.join("Contents/Resources").join(file);
    let out = std::env::temp_dir().join(format!("airfetch-icon-{}.png", slug(&app.to_string_lossy())));
    if !out.exists() {
        let ok = super::command("/usr/bin/sips")
            .args(["-s", "format", "png", "-Z", "64"])
            .arg(&icns)
            .arg("--out")
            .arg(&out)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return None;
        }
    }
    std::fs::read(out).ok()
}

/// Chromium-based browsers in /Applications that Airfetch doesn't know by
/// name (e.g. new Chromium forks). macOS only.
pub fn discover_custom(known: &[CustomBrowser]) -> Vec<CustomBrowser> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    let home = super::home_dir();
    let mut out = Vec::new();
    for root in [PathBuf::from("/Applications"), home.join("Applications")] {
        let Ok(entries) = std::fs::read_dir(&root) else { continue };
        for e in entries.flatten() {
            let app = e.path();
            let fname = e.file_name().to_string_lossy().into_owned();
            if !fname.ends_with(".app") || KNOWN_APPS.contains(&fname.as_str()) {
                continue;
            }
            if known.iter().any(|k| Path::new(&k.app_path) == app) || engine_of(&app) != Some(BrowserEngine::Chromium) {
                continue;
            }
            if let Ok(cb) = inspect_app(&app) {
                out.push(cb);
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// App bundles of the browsers Airfetch already lists by name.
const KNOWN_APPS: &[&str] = &[
    "Safari.app",
    "Google Chrome.app",
    "Google Chrome Canary.app",
    "Arc.app",
    "Dia.app",
    "Firefox.app",
    "Microsoft Edge.app",
    "Brave Browser.app",
    "Vivaldi.app",
    "Opera.app",
    "Chromium.app",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_apps_and_profiles_without_reading_private_data() {
        let root = std::env::temp_dir().join(format!("airfetch-browsers-{}", super::super::uuid()));
        let home = root.join("home");
        let apps = root.join("Applications");
        std::fs::create_dir_all(apps.join("Safari.app")).unwrap();
        std::fs::create_dir_all(apps.join("Firefox.app")).unwrap();
        // A leftover profile of an uninstalled browser is not offered.
        std::fs::create_dir_all(home.join("Library/Application Support/Vivaldi")).unwrap();
        std::fs::create_dir_all(home.join("Library/Application Support/Firefox/Profiles")).unwrap();
        let found = detect_at("darwin", &home, &home.join(".config"), &[apps]);
        let ids: Vec<(&str, bool)> = found.iter().map(|b| (b.id.as_str(), b.has_profile)).collect();
        assert_eq!(ids, vec![("firefox", true), ("safari", false)]);
        assert!(found[0].last_used.is_some() && found[1].last_used.is_none());
        assert!(detect_at("win32", &home, &home.join(".config"), &[]).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn inspects_a_custom_chromium_browser() {
        let root = std::env::temp_dir().join(format!("airfetch-browsers-{}", super::super::uuid()));
        let app = root.join("Ardia.app");
        std::fs::create_dir_all(app.join("Contents/Frameworks/Chromium Framework.framework")).unwrap();
        std::fs::write(
            app.join("Contents/Info.plist"),
            "<plist><dict><key>CFBundleName</key><string>Ardia</string><key>CFBundleIdentifier</key><string>com.ardia.browser</string></dict></plist>",
        )
        .unwrap();
        let support = root.join("Support");
        std::fs::create_dir_all(support.join("com.ardia.browser/Chromium/Default")).unwrap();
        std::fs::write(support.join("com.ardia.browser/Chromium/Local State"), b"{}").unwrap();
        let cb = inspect_app_in(&app, std::slice::from_ref(&support)).unwrap();
        assert_eq!(cb.id, "custom:ardia");
        assert_eq!(cb.name, "Ardia");
        assert_eq!(cb.engine, BrowserEngine::Chromium);
        assert!(cb.data_dir.ends_with("com.ardia.browser/Chromium"));
        // No data folder yet: a clear message instead of a broken entry.
        std::fs::remove_dir_all(support.join("com.ardia.browser")).unwrap();
        assert!(inspect_app_in(&app, &[support]).unwrap_err().contains("Open Ardia once"));
        // Electron apps are not browsers.
        let electron = root.join("Slack.app");
        std::fs::create_dir_all(electron.join("Contents/Frameworks/Electron Framework.framework")).unwrap();
        assert_eq!(engine_of(&electron), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn most_recently_used_browser_comes_first() {
        let root = std::env::temp_dir().join(format!("airfetch-browsers-{}", super::super::uuid()));
        let home = root.join("home");
        let apps = root.join("Applications");
        std::fs::create_dir_all(apps.join("Safari.app")).unwrap();
        std::fs::create_dir_all(apps.join("Google Chrome.app")).unwrap();
        std::fs::create_dir_all(home.join("Library/Safari")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::create_dir_all(home.join("Library/Application Support/Google/Chrome")).unwrap();
        std::fs::write(home.join("Library/Application Support/Google/Chrome/Local State"), b"{}").unwrap();
        let found = detect_at("darwin", &home, &home.join(".config"), &[apps]);
        assert_eq!(found.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["chrome", "safari"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn detects_windows_local_profiles_and_linux_sandbox_profiles() {
        let root = std::env::temp_dir().join(format!("airfetch-browsers-{}", super::super::uuid()));
        let local = root.join("AppData/Local");
        let roaming = root.join("AppData/Roaming");
        std::fs::create_dir_all(local.join("Google/Chrome/User Data")).unwrap();
        std::fs::create_dir_all(local.join("Google/Chrome/Application")).unwrap();
        std::fs::write(local.join("Google/Chrome/Application/chrome.exe"), b"").unwrap();
        assert!(detect_at("win32", &root, &roaming, &[local]).iter().any(|b| b.id == "chrome" && b.has_profile));
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("firefox"), b"").unwrap();
        std::fs::create_dir_all(root.join(".var/app/org.mozilla.firefox/.mozilla/firefox")).unwrap();
        assert!(detect_at("linux", &root, &root.join(".config"), &[bin]).iter().any(|b| b.id == "firefox" && b.has_profile));
        std::fs::remove_dir_all(root).unwrap();
    }
}

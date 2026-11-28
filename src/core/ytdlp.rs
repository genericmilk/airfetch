//! Finding, probing, installing and upgrading the yt-dlp binary.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde::Deserialize;

use super::{args, command, log, run_capture, uuid};

pub const BIN_NAME: &str = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" };
/// Sibling written by the background updater; swapped in on the next launch
/// so the binary is never replaced while in use.
pub const BIN_UPGRADE_NAME: &str = if cfg!(windows) { "yt-dlp-upgrade.exe" } else { "yt-dlp-upgrade" };

const LATEST_RELEASE: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
const PROBE_TIMEOUT: Duration = Duration::from_secs(15);

pub fn bin_dir(user_data: &Path) -> PathBuf {
    user_data.join("bin")
}
pub fn bin_path(user_data: &Path) -> PathBuf {
    bin_dir(user_data).join(BIN_NAME)
}
pub fn bin_upgrade_path(user_data: &Path) -> PathBuf {
    bin_dir(user_data).join(BIN_UPGRADE_NAME)
}

/// Managed copy first, then the usual install locations, then `which`.
pub fn locate(user_data: &Path) -> Option<PathBuf> {
    let managed = bin_path(user_data);
    if managed.exists() {
        return Some(managed);
    }
    let candidates: &[&str] = if cfg!(windows) {
        &["yt-dlp.exe"]
    } else {
        &["/opt/homebrew/bin/yt-dlp", "/usr/local/bin/yt-dlp", "/usr/bin/yt-dlp", "/opt/local/bin/yt-dlp"]
    };
    for p in candidates {
        if Path::new(p).exists() {
            return Some(PathBuf::from(p));
        }
    }
    let which = if cfg!(windows) { "where" } else { "which" };
    if let Ok(res) = run_capture(Path::new(which), &["yt-dlp"], None)
        && res.status == Some(0)
    {
        let hit = res.stdout.lines().map(str::trim).find(|s| !s.is_empty()).map(PathBuf::from);
        if let Some(hit) = hit.filter(|h| h.exists()) {
            return Some(hit);
        }
    }
    None
}

/// `yt-dlp --version`, or "" when it fails.
pub fn probe_version(bin: &Path) -> String {
    match run_capture(bin, &["--version"], Some(PROBE_TIMEOUT)) {
        Ok(r) if r.status == Some(0) => r.stdout.trim().to_string(),
        _ => String::new(),
    }
}

/// Impersonation families per binary. The answer never changes for a given
/// binary, so it is cached; only clean exits are cached.
static IMPERSONATE_CACHE: LazyLock<Mutex<HashMap<PathBuf, BTreeSet<String>>>> = LazyLock::new(Default::default);

pub fn probe_impersonate_targets(bin: Option<&Path>) -> BTreeSet<String> {
    let Some(bin) = bin else { return BTreeSet::new() };
    if let Some(hit) = IMPERSONATE_CACHE.lock().unwrap_or_else(|e| e.into_inner()).get(bin) {
        return hit.clone();
    }
    match run_capture(bin, &["--list-impersonate-targets"], Some(PROBE_TIMEOUT)) {
        Ok(r) => {
            let set = args::parse_impersonate_targets(&r.stdout);
            if r.status == Some(0) {
                IMPERSONATE_CACHE.lock().unwrap_or_else(|e| e.into_inner()).insert(bin.to_path_buf(), set.clone());
            }
            set
        }
        Err(_) => BTreeSet::new(),
    }
}

pub fn forget_impersonate_targets(bin: &Path) {
    IMPERSONATE_CACHE.lock().unwrap_or_else(|e| e.into_inner()).remove(bin);
}

fn pick_asset_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "yt-dlp_macos"
    } else if cfg!(windows) {
        "yt-dlp.exe"
    } else if cfg!(target_arch = "aarch64") {
        "yt-dlp_linux_aarch64"
    } else if cfg!(target_arch = "arm") {
        "yt-dlp_linux_armv7l"
    } else {
        "yt-dlp_linux"
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

fn http_status(err: &ureq::Error) -> Option<u16> {
    match err {
        ureq::Error::StatusCode(c) => Some(*c),
        _ => None,
    }
}

fn fetch_latest_release() -> Result<Release, String> {
    let resp = ureq::get(LATEST_RELEASE).header("User-Agent", "Airfetch").header("Accept", "application/vnd.github+json").call();
    match resp {
        Ok(mut r) => r.body_mut().read_json::<Release>().map_err(|e| e.to_string()),
        Err(e) => Err(match http_status(&e) {
            Some(code) => format!("GitHub returned HTTP {code}"),
            None => e.to_string(),
        }),
    }
}

/// Tag of the newest yt-dlp release on GitHub.
pub fn latest_tag() -> Result<String, String> {
    fetch_latest_release()?.tag_name.filter(|t| !t.is_empty()).ok_or_else(|| "GitHub returned no release".to_string())
}

/// Stream `url` to `dest`, reporting the fraction done when the size is known.
fn download_to(url: &str, dest: &Path, on_progress: &mut dyn FnMut(f64)) -> Result<(), String> {
    let mut resp = ureq::get(url).header("User-Agent", "Airfetch").call().map_err(|e| match http_status(&e) {
        Some(code) => format!("Download failed: HTTP {code}"),
        None => e.to_string(),
    })?;
    let total: u64 = resp.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(0);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut out = fs::File::create(dest).map_err(|e| e.to_string())?;
    let mut reader = resp.body_mut().with_config().limit(u64::MAX).reader();
    let mut buf = vec![0u8; 64 * 1024];
    let mut written: u64 = 0;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        written += n as u64;
        if total > 0 {
            on_progress((written as f64 / total as f64).min(1.0));
        }
    }
    out.flush().map_err(|e| e.to_string())
}

/// rename(), falling back to copy+delete across filesystems (the temp dir
/// may sit on another volume than the app's data folder).
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to)?;
    let _ = fs::remove_file(from);
    Ok(())
}

/// chmod 755 and clear macOS quarantine so the binary runs without a prompt.
fn make_runnable(p: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o755));
    }
    if cfg!(target_os = "macos") {
        let _ = command("/usr/bin/xattr").arg("-c").arg(p).status();
    }
}

fn temp_download_path() -> PathBuf {
    std::env::temp_dir().join(format!("airfetch-ytdlp-{}", uuid()))
}

/// Install the latest release as the managed copy. Returns (path, tag).
pub fn install(user_data: &Path, on_progress: &mut dyn FnMut(f64)) -> Result<(PathBuf, String), String> {
    let release = fetch_latest_release()?;
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == pick_asset_name())
        .ok_or_else(|| format!("Latest release has no asset named {}", pick_asset_name()))?;
    let tag = release.tag_name.clone().unwrap_or_default();
    let tmp = temp_download_path();
    download_to(&asset.browser_download_url, &tmp, on_progress)?;
    fs::create_dir_all(bin_dir(user_data)).map_err(|e| e.to_string())?;
    let dest = bin_path(user_data);
    let _ = fs::remove_file(&dest);
    move_file(&tmp, &dest).map_err(|e| e.to_string())?;
    if !cfg!(windows) {
        make_runnable(&dest);
    }
    // A manual install supersedes any background-staged upgrade.
    let _ = fs::remove_file(bin_upgrade_path(user_data));
    Ok((dest, tag))
}

/// Calendar-version compare ("YYYY.MM.DD[.PATCH]"), numeric per component.
pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> Vec<i64> { s.split('.').map(js_parse_int).collect() };
    let (pa, pb) = (parse(a), parse(b));
    let len = pa.len().max(pb.len());
    for i in 0..len {
        let (da, db) = (pa.get(i).copied().unwrap_or(0), pb.get(i).copied().unwrap_or(0));
        if da != db {
            return da.cmp(&db);
        }
    }
    std::cmp::Ordering::Equal
}

/// `parseInt(n, 10) || 0`: leading optional sign and digits, after whitespace.
fn js_parse_int(s: &str) -> i64 {
    let t = s.trim_start();
    let (neg, rest) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let n: i64 = digits.parse().unwrap_or(0);
    if neg { -n } else { n }
}

/// "v0.1.2" → "0.1.2", dropping any pre-release suffix.
pub fn normalize_app_version(s: &str) -> String {
    let t = s.trim();
    let t = t.strip_prefix('v').or_else(|| t.strip_prefix('V')).unwrap_or(t);
    t.split('-').next().unwrap_or("").to_string()
}

/// On launch: swap a staged newer binary over the live one, or discard a
/// stale stage.
pub fn apply_staged_upgrade(user_data: &Path) {
    let staged = bin_upgrade_path(user_data);
    if !staged.exists() {
        log("info", "yt-dlp updater: no staged upgrade waiting");
        return;
    }
    let dest = bin_path(user_data);
    if dest.exists() {
        let current = probe_version(&dest);
        let next = probe_version(&staged);
        if !next.is_empty() && !current.is_empty() && compare_versions(&next, &current).is_le() {
            log("info", &format!("yt-dlp updater: discarding stale stage (staged={next} ≤ current={current})"));
            let _ = fs::remove_file(&staged);
            return;
        }
        let or_q = |s: &str| if s.is_empty() { "?".to_string() } else { s.to_string() };
        log("info", &format!("yt-dlp updater: applying staged upgrade {} → {}", or_q(&current), or_q(&next)));
    } else {
        log("info", "yt-dlp updater: applying staged binary (no live binary present)");
    }
    let _ = fs::remove_file(&dest);
    match fs::rename(&staged, &dest) {
        Ok(()) => {
            if !cfg!(windows) {
                make_runnable(&dest);
            }
            log("info", &format!("yt-dlp updater: swap complete → {}", dest.display()));
        }
        Err(e) => {
            log("error", &format!("yt-dlp updater: applyStagedUpgrade failed: {e}"));
            let _ = fs::remove_file(&staged);
        }
    }
}

/// Download the latest release next to the live binary when it is newer.
/// The swap happens on the next launch.
pub fn stage_background_upgrade(user_data: &Path, current: &str) -> Result<Option<String>, String> {
    let shown = if current.is_empty() { "unknown" } else { current };
    log("info", &format!("yt-dlp updater: querying GitHub for latest release (current={shown})"));
    let release = fetch_latest_release()?;
    let Some(tag) = release.tag_name.clone().filter(|t| !t.is_empty()) else {
        log("info", "yt-dlp updater: GitHub returned no tag_name");
        return Ok(None);
    };
    if !current.is_empty() && compare_versions(&tag, current).is_le() {
        log("info", &format!("yt-dlp updater: already up to date (current={current}, latest={tag})"));
        return Ok(None);
    }
    let Some(asset) = release.assets.iter().find(|a| a.name == pick_asset_name()) else {
        log("info", &format!("yt-dlp updater: release {tag} has no asset for {}", pick_asset_name()));
        return Ok(None);
    };
    log("info", &format!("yt-dlp updater: downloading {tag} ({}) for next-launch swap", asset.name));
    fs::create_dir_all(bin_dir(user_data)).map_err(|e| e.to_string())?;
    let tmp = temp_download_path();
    download_to(&asset.browser_download_url, &tmp, &mut |_| {})?;
    let staged = bin_upgrade_path(user_data);
    let _ = fs::remove_file(&staged);
    move_file(&tmp, &staged).map_err(|e| e.to_string())?;
    if !cfg!(windows) {
        make_runnable(&staged);
    }
    log("info", &format!("yt-dlp updater: staged {tag} at {}", staged.display()));
    Ok(Some(tag))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering::*;

    #[test]
    fn compares_calendar_versions() {
        assert_eq!(compare_versions("2025.01.15", "2024.12.31"), Greater);
        assert_eq!(compare_versions("2025.01.15", "2025.01.15.1"), Less);
        assert_eq!(compare_versions("2025.1.15", "2025.01.15"), Equal);
        assert_eq!(compare_versions("", "0"), Equal);
        assert_eq!(compare_versions("2025.x", "2025.0"), Equal);
        assert_eq!(compare_versions("1.2abc", "1.2"), Equal);
    }

    #[test]
    fn normalizes_app_versions() {
        assert_eq!(normalize_app_version(" v0.1.2-beta.1 "), "0.1.2");
        assert_eq!(normalize_app_version("V1.0.0"), "1.0.0");
        assert_eq!(normalize_app_version("0.1.5"), "0.1.5");
    }
}

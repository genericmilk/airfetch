//! Browser cookie access: Safari's Full Disk Access check, and Arc/Dia jars,
//! which Airfetch decrypts itself on macOS because yt-dlp looks up the wrong
//! Keychain entry for them ("Chrome Safe Storage").

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

use aes::cipher::{BlockDecryptMut, KeyIvInit, block_padding::Pkcs7};
use regex::Regex;

use super::{home_dir, is_packaged, log, run_capture, uuid};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccessStatus {
    Ready,
    Denied,
    Missing,
    Error,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafariAccess {
    pub status: AccessStatus,
    pub path: Option<String>,
    pub message: String,
}

/// Check Safari's cookie jar by opening it: `exists()` reports a macOS
/// privacy denial as a missing file. Never reads the cookie contents.
pub fn safari_cookie_access(profile: &str) -> SafariAccess {
    if !cfg!(target_os = "macos") {
        return SafariAccess {
            status: AccessStatus::Unsupported,
            path: None,
            message: "Safari cookies are available on macOS.".into(),
        };
    }
    safari_cookie_access_in(profile, &home_dir(), is_packaged())
}

pub(crate) fn safari_cookie_access_in(profile: &str, home: &Path, packaged: bool) -> SafariAccess {
    let custom = profile.trim();
    let candidates: Vec<PathBuf> = if !custom.is_empty() {
        // `~/…` expands to the home directory, like the Electron build.
        let expanded = match custom.strip_prefix('~') {
            Some(rest) if rest.starts_with('/') => format!("{}{rest}", home.display()),
            _ => custom.to_string(),
        };
        vec![PathBuf::from(expanded)]
    } else {
        vec![
            home.join("Library/Cookies/Cookies.binarycookies"),
            home.join("Library/Containers/com.apple.Safari/Data/Library/Cookies/Cookies.binarycookies"),
        ]
    };
    let mut denied = false;
    for mut candidate in candidates {
        let attempt = fs::metadata(&candidate).and_then(|m| {
            // Accept previously saved directory selections as well as files.
            if m.is_dir() {
                candidate = candidate.join("Cookies.binarycookies");
            }
            fs::File::open(&candidate)
        });
        match attempt {
            Ok(_file) => {
                return SafariAccess {
                    status: AccessStatus::Ready,
                    path: Some(candidate.to_string_lossy().into_owned()),
                    message: "Safari is connected.".into(),
                };
            }
            Err(e) if e.kind() == ErrorKind::PermissionDenied => denied = true,
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {}
            Err(_) => {
                return SafariAccess {
                    status: AccessStatus::Error,
                    path: None,
                    message: "Safari cookies could not be opened. Choose another cookies file or browser.".into(),
                };
            }
        }
    }
    if denied {
        let host = if packaged { "Airfetch" } else { "your terminal (which runs the Airfetch development build)" };
        return SafariAccess {
            status: AccessStatus::Denied,
            path: None,
            message: format!(
                "Allow {host} in System Settings → Privacy & Security → Full Disk Access, then quit and reopen Airfetch to use Safari sign-ins."
            ),
        };
    }
    SafariAccess {
        status: AccessStatus::Missing,
        path: None,
        message: if !custom.is_empty() {
            "Safari cookies were not found at this path. Choose a Cookies.binarycookies file or clear the path to use the default.".into()
        } else {
            "No Safari cookies were found. Open Safari and sign in to the video site first.".into()
        },
    }
}

// ─────────────────────────────────────────────── Arc / Dia ──────

/// Arc's Chromium user-data root. macOS: Application Support. Windows: the
/// MSIX package's LocalCache. Linux: Arc doesn't ship there.
pub fn arc_user_data() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        return Some(home_dir().join("Library/Application Support/Arc/User Data"));
    }
    if cfg!(windows) {
        let local =
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| home_dir().join("AppData").join("Local"));
        let packages = local.join("Packages");
        if let Ok(entries) = fs::read_dir(&packages) {
            for e in entries.flatten() {
                if e.file_name().to_string_lossy().starts_with("TheBrowserCompany.Arc_") {
                    return Some(packages.join(e.file_name()).join("LocalCache").join("Local").join("Arc").join("User Data"));
                }
            }
        }
        return Some(
            packages.join("TheBrowserCompany.Arc_ttt1ap7aakyb4").join("LocalCache").join("Local").join("Arc").join("User Data"),
        );
    }
    None
}

pub fn dia_user_data() -> Option<PathBuf> {
    cfg!(target_os = "macos").then(|| home_dir().join("Library/Application Support/Dia/User Data"))
}

static PROFILE_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^Profile \d+$").expect("static regex"));

/// The profile to read cookies from: the user's hint (name or absolute path),
/// else the profile whose Cookies file was written most recently.
fn pick_profile_dir(base: Option<PathBuf>, hint: &str) -> Option<PathBuf> {
    let base = base?;
    let trimmed = hint.trim();
    if !trimmed.is_empty() {
        let p = Path::new(trimmed);
        return Some(if p.is_absolute() { p.to_path_buf() } else { base.join(trimmed) });
    }
    let mut best: Option<(PathBuf, SystemTime)> = None;
    for e in fs::read_dir(&base).ok()?.flatten() {
        if !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if name != "Default" && !PROFILE_NAME.is_match(&name) {
            continue;
        }
        let Ok(mtime) = fs::metadata(base.join(&name).join("Cookies")).and_then(|m| m.modified()) else { continue };
        if best.as_ref().is_none_or(|(_, t)| mtime > *t) {
            best = Some((base.join(&name), mtime));
        }
    }
    best.map(|(p, _)| p)
}

pub fn pick_arc_profile_dir(hint: &str) -> Option<PathBuf> {
    pick_profile_dir(arc_user_data(), hint)
}

pub fn pick_dia_profile_dir(hint: &str) -> Option<PathBuf> {
    pick_profile_dir(dia_user_data(), hint)
}

const PBKDF2_SALT: &[u8] = b"saltysalt";
const PBKDF2_ITER: u32 = 1003;
/// Chromium uses an IV of 16 spaces for cookie encryption on macOS/Linux.
const CHROMIUM_IV: [u8; 16] = [0x20; 16];

fn chromium_aes_key(keychain_service: &str, browser_name: &str) -> Result<[u8; 16], String> {
    let res = run_capture(Path::new("/usr/bin/security"), &["find-generic-password", "-w", "-s", keychain_service], None);
    let password = match res {
        Ok(r) if r.status == Some(0) && !r.stdout.is_empty() => r.stdout.trim_end_matches(['\r', '\n']).to_string(),
        _ => return Err(format!("{browser_name} Safe Storage password not found in macOS Keychain")),
    };
    Ok(derive_key(&password))
}

fn derive_key(password: &str) -> [u8; 16] {
    let mut key = [0u8; 16];
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(password.as_bytes(), PBKDF2_SALT, PBKDF2_ITER, &mut key);
    key
}

/// Decrypt one `hex(encrypted_value)`. `None` when decryption fails.
pub(crate) fn decrypt_cookie_value(key: &[u8; 16], hex_value: &str) -> Option<String> {
    if hex_value.is_empty() {
        return Some(String::new());
    }
    // Buffer.from(hex, 'hex') stops at the first invalid pair; mirror that.
    let valid: String = {
        let b = hex_value.as_bytes();
        let mut n = 0;
        while n + 1 < b.len() && b[n].is_ascii_hexdigit() && b[n + 1].is_ascii_hexdigit() {
            n += 2;
        }
        hex_value[..n].to_string()
    };
    let buf = hex::decode(valid).unwrap_or_default();
    if buf.is_empty() {
        return Some(String::new());
    }
    let version = &buf[..buf.len().min(3)];
    if version != b"v10" && version != b"v11" {
        return Some(String::from_utf8_lossy(&buf).into_owned());
    }
    let ct = &buf[3..];
    if ct.is_empty() || !ct.len().is_multiple_of(16) {
        return None;
    }
    let mut data = ct.to_vec();
    let pt = cbc::Decryptor::<aes::Aes128>::new(key.into(), &CHROMIUM_IV.into()).decrypt_padded_mut::<Pkcs7>(&mut data).ok()?;
    // Chromium 130+ on macOS prefixes a 32-byte SHA-256 of (host || name):
    // a binary head followed by a printable tail means strip the head.
    if pt.len() > 32 {
        let head_binary = pt[..32].iter().any(|&b| !(0x20..=0x7e).contains(&b));
        if head_binary {
            let tail_printable = pt[32..].iter().all(|&b| (0x09..=0x0d).contains(&b) || (0x20..=0x7e).contains(&b));
            if tail_printable {
                return Some(String::from_utf8_lossy(&pt[32..]).into_owned());
            }
        }
    }
    Some(String::from_utf8_lossy(pt).into_owned())
}

/// Seconds between 1601-01-01 and 1970-01-01.
const CHROMIUM_EPOCH_OFFSET: f64 = 11_644_473_600.0;

/// Turn `sqlite3 -separator '\t'` rows into a Netscape cookies.txt body.
/// Returns (file text, rows seen, rows kept).
pub(crate) fn netscape_from_rows(key: &[u8; 16], rows: &str) -> (String, usize, usize) {
    let mut lines = vec!["# Netscape HTTP Cookie File".to_string(), "# Generated by Airfetch".to_string(), String::new()];
    let (mut total, mut ok) = (0, 0);
    for row in rows.split('\n') {
        if row.is_empty() {
            continue;
        }
        total += 1;
        let parts: Vec<&str> = row.split('\t').collect();
        if parts.len() < 7 {
            continue;
        }
        let (host, ck_path, is_sec, expires, name, hex_value, httponly) =
            (parts[0], parts[1], parts[2], parts[3], parts[4], parts[5], parts[6]);
        if host.is_empty() || name.is_empty() {
            continue;
        }
        // None = decrypt failed; skip. Empty is a legitimate value.
        let Some(value) = decrypt_cookie_value(key, hex_value) else { continue };
        if value.contains(['\t', '\r', '\n']) {
            continue;
        }
        ok += 1;
        // Chromium: microseconds since 1601; Netscape: seconds since 1970.
        let exp = if expires == "0" {
            "0".to_string()
        } else {
            let n: f64 = expires.trim().parse().unwrap_or(f64::NAN);
            let secs = (n / 1_000_000.0 - CHROMIUM_EPOCH_OFFSET).floor();
            // Math.max(0, NaN) is NaN in JS; keep that spelling for bad rows.
            if secs.is_nan() { "NaN".to_string() } else { format!("{}", secs.max(0.0) as i64) }
        };
        let flag = if host.starts_with('.') { "TRUE" } else { "FALSE" };
        let secure = if is_sec == "1" { "TRUE" } else { "FALSE" };
        let prefix = if httponly == "1" { "#HttpOnly_" } else { "" };
        let path = if ck_path.is_empty() { "/" } else { ck_path };
        lines.push([format!("{prefix}{host}"), flag.into(), path.into(), secure.into(), exp, name.into(), value].join("\t"));
    }
    (lines.join("\n") + "\n", total, ok)
}

/// Decrypt every cookie in the chosen profile into a Netscape cookies.txt in
/// the temp dir. Returns its path; the caller owns cleanup.
fn export_chromium_cookies(kind: &str, label: &str, service: &str, profile_dir: Option<PathBuf>) -> Result<String, String> {
    let profile_dir = profile_dir.ok_or_else(|| format!("No {label} profile directory found"))?;
    let cookies_db = profile_dir.join("Cookies");
    if !cookies_db.exists() {
        return Err(format!("{label} cookies database missing: {}", cookies_db.display()));
    }
    let key = chromium_aes_key(service, label)?;

    // VACUUM INTO gives a consistent snapshot even while the browser holds
    // the live DB open with WAL pages outstanding.
    let tmp_db = std::env::temp_dir().join(format!("airfetch-{kind}-{}.db", uuid()));
    let tmp_s = tmp_db.to_string_lossy().into_owned();
    let sqlite = Path::new("/usr/bin/sqlite3");
    let db_s = cookies_db.to_string_lossy().into_owned();
    let vac = run_capture(sqlite, &[&db_s, &format!("VACUUM INTO '{}'", tmp_s.replace('\'', "''"))], None);
    let vac_failed = !matches!(&vac, Ok(r) if r.status == Some(0));
    if vac_failed && let Err(e) = fs::copy(&cookies_db, &tmp_db) {
        let detail = match &vac {
            Ok(r) if !r.stderr.is_empty() => r.stderr.clone(),
            Err(err) => err.to_string(),
            _ => e.to_string(),
        };
        return Err(format!("Cannot snapshot {label} cookies DB: {detail}"));
    }
    let sql = "SELECT host_key, path, is_secure, expires_utc, name, hex(encrypted_value), is_httponly FROM cookies;";
    let sq = run_capture(sqlite, &["-separator", "\t", &tmp_s, sql], None);
    let _ = fs::remove_file(&tmp_db);
    let rows = match sq {
        Ok(r) if r.status == Some(0) => r.stdout,
        Ok(r) => return Err(format!("sqlite3 read failed: {}", if r.stderr.is_empty() { "unknown" } else { &r.stderr })),
        Err(e) => return Err(format!("sqlite3 read failed: {e}")),
    };
    let (text, total, ok) = netscape_from_rows(&key, &rows);
    let base = profile_dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    log("info", &format!("{label} cookies export: {ok}/{total} from {base}"));
    let out = std::env::temp_dir().join(format!("airfetch-{kind}-cookies-{}.txt", uuid()));
    write_private(&out, &text).map_err(|e| e.to_string())?;
    Ok(out.to_string_lossy().into_owned())
}

fn write_private(p: &Path, text: &str) -> std::io::Result<()> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    std::io::Write::write_all(&mut opts.open(p)?, text.as_bytes())
}

/// Cookies of a user-added Chromium browser (macOS: its own Keychain key).
pub fn export_custom_cookies(cb: &super::model::CustomBrowser, hint: &str) -> Result<String, String> {
    let service = cb.keychain_service.clone().unwrap_or_else(|| format!("{} Safe Storage", cb.name));
    let dir = pick_profile_dir(Some(PathBuf::from(&cb.data_dir)), hint);
    export_chromium_cookies("custom", &cb.name, &service, dir)
}

pub fn export_dia_cookies(hint: &str) -> Result<String, String> {
    export_chromium_cookies("dia", "Dia", "Dia Safe Storage", pick_dia_profile_dir(hint))
}

pub fn cleanup_cookie_file(p: Option<&str>) {
    if let Some(p) = p.filter(|p| !p.is_empty()) {
        let _ = fs::remove_file(p);
    }
}

struct ArcCache {
    profile_dir: PathBuf,
    mtime: SystemTime,
    path: String,
}

/// Exported Arc jar, reused while Arc's Cookies DB mtime is unchanged. The
/// mutex is held during an export, so concurrent callers share one export.
static ARC_CACHE: LazyLock<Mutex<Option<ArcCache>>> = LazyLock::new(|| Mutex::new(None));

pub fn get_arc_cookies_file(hint: &str) -> Result<String, String> {
    let profile_dir = pick_arc_profile_dir(hint).ok_or("No Arc profile directory found")?;
    let cookies_db = profile_dir.join("Cookies");
    let mtime = fs::metadata(&cookies_db)
        .and_then(|m| m.modified())
        .map_err(|_| format!("Arc cookies database missing: {}", cookies_db.display()))?;
    let mut cache = ARC_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = cache.as_ref()
        && c.profile_dir == profile_dir
        && c.mtime == mtime
        && Path::new(&c.path).exists()
    {
        return Ok(c.path.clone());
    }
    let fresh = export_chromium_cookies("arc", "Arc", "Arc Safe Storage", pick_arc_profile_dir(hint))?;
    // Replace the old file only after a successful export. yt-dlp reads the
    // file at start-up, so running downloads are not disturbed.
    if let Some(old) = cache.take() {
        cleanup_cookie_file(Some(&old.path));
    }
    *cache = Some(ArcCache { profile_dir, mtime, path: fresh.clone() });
    Ok(fresh)
}

static ORPHAN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^airfetch-(arc|dia|custom)-(cookies-.*\.txt|.*\.db)$").expect("static regex"));

/// Remove decrypted-cookie temp files left by a crash in an earlier run.
pub fn cleanup_orphaned_cookie_files() {
    let tmp = std::env::temp_dir();
    let Ok(entries) = fs::read_dir(&tmp) else { return };
    for e in entries.flatten() {
        if ORPHAN.is_match(&e.file_name().to_string_lossy()) {
            let _ = fs::remove_file(tmp.join(e.file_name()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::cipher::BlockEncryptMut;

    fn encrypt(key: &[u8; 16], pt: &[u8]) -> String {
        let mut buf = vec![0u8; pt.len() + 16];
        buf[..pt.len()].copy_from_slice(pt);
        let ct = cbc::Encryptor::<aes::Aes128>::new(key.into(), &CHROMIUM_IV.into())
            .encrypt_padded_mut::<Pkcs7>(&mut buf, pt.len())
            .unwrap()
            .to_vec();
        let mut v = b"v10".to_vec();
        v.extend(ct);
        hex::encode_upper(v)
    }

    #[test]
    fn decrypts_plain_prefixed_and_hashed_values() {
        let key = derive_key("secret");
        assert_eq!(decrypt_cookie_value(&key, ""), Some(String::new()));
        assert_eq!(decrypt_cookie_value(&key, &hex::encode("plain")), Some("plain".into()));
        assert_eq!(decrypt_cookie_value(&key, &encrypt(&key, b"session=abc")), Some("session=abc".into()));
        let mut hashed = vec![0x01u8; 32];
        hashed.extend(b"tok123");
        assert_eq!(decrypt_cookie_value(&key, &encrypt(&key, &hashed)), Some("tok123".into()));
        assert_eq!(decrypt_cookie_value(&key, &hex::encode(b"v10short")), None);
        let wrong = derive_key("other");
        assert_eq!(decrypt_cookie_value(&wrong, &encrypt(&key, b"x")), None);
    }

    #[test]
    fn netscape_rows() {
        let key = derive_key("k");
        let rows = format!(
            ".example.com\t/\t1\t13300000000000000\tsid\t{}\t1\nhost.com\t\t0\t0\tn\t{}\t0\nbad\nnohost\t/\t0\t0\t\t\t0\n",
            encrypt(&key, b"v"),
            hex::encode("p")
        );
        let (text, total, ok) = netscape_from_rows(&key, &rows);
        assert_eq!((total, ok), (4, 2));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[3], "#HttpOnly_.example.com\tTRUE\t/\tTRUE\t1655526400\tsid\tv");
        assert_eq!(lines[4], "host.com\tFALSE\t/\tFALSE\t0\tn\tp");
        assert!(text.ends_with('\n'));
    }

    #[test]
    fn safari_access_states() {
        let dir = std::env::temp_dir().join(format!("airfetch-test-{}", uuid()));
        fs::create_dir_all(dir.join("Library/Cookies")).unwrap();
        let missing = safari_cookie_access_in("", &dir, true);
        assert_eq!(missing.status, AccessStatus::Missing);
        assert!(missing.message.starts_with("No Safari cookies"));
        fs::write(dir.join("Library/Cookies/Cookies.binarycookies"), b"x").unwrap();
        let ready = safari_cookie_access_in("", &dir, true);
        assert_eq!(ready.status, AccessStatus::Ready);
        // A saved directory selection resolves to the file inside it.
        let via_dir = safari_cookie_access_in("~/Library/Cookies", &dir, true);
        assert_eq!(via_dir.path.as_deref(), ready.path.as_deref());
        let custom_missing = safari_cookie_access_in("/nope/x.binarycookies", &dir, true);
        assert!(custom_missing.message.starts_with("Safari cookies were not found at this path"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn picks_most_recent_profile() {
        let base = std::env::temp_dir().join(format!("airfetch-test-{}", uuid()));
        for p in ["Default", "Profile 2", "Guest"] {
            fs::create_dir_all(base.join(p)).unwrap();
        }
        fs::write(base.join("Default/Cookies"), b"").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(base.join("Profile 2/Cookies"), b"").unwrap();
        fs::write(base.join("Guest/Cookies"), b"").unwrap();
        assert_eq!(pick_profile_dir(Some(base.clone()), ""), Some(base.join("Profile 2")));
        assert_eq!(pick_profile_dir(Some(base.clone()), " Default "), Some(base.join("Default")));
        assert_eq!(pick_profile_dir(Some(base.clone()), "/abs"), Some(PathBuf::from("/abs")));
        assert_eq!(pick_profile_dir(None, "x"), None);
        let _ = fs::remove_dir_all(&base);
    }
}

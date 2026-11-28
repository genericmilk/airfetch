//! App self-update from GitHub releases via cargo-packager-updater. Keeps
//! the state machine the Electron build exposed through electron-updater:
//! idle → checking → downloading → downloaded (or up-to-date / error).
//!
//! Releases carry a signed `latest.json` (written by scripts/release.sh).
//! The public key is baked in at build time from `AIRFETCH_UPDATER_PUBKEY`.

use std::time::Duration;

use super::manager::{Manager, Shared};
use super::model::{AppUpdate, AppUpdateStatus, UpdateProgress};
use super::platform::ClickAction;
use super::{is_packaged, log, now_iso, ytdlp::normalize_app_version};

const MANIFEST_URL: &str = "https://github.com/genericmilk/airfetch/releases/latest/download/latest.json";
const PUBKEY: Option<&str> = option_env!("AIRFETCH_UPDATER_PUBKEY");
const SIX_HOURS: Duration = Duration::from_secs(6 * 60 * 60);

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn initial_state() -> AppUpdate {
    AppUpdate {
        status: AppUpdateStatus::Idle,
        current_version: current_version().into(),
        latest_version: String::new(),
        release_notes: String::new(),
        published_at: String::new(),
        error: String::new(),
        checked_at: String::new(),
        dismissed: false,
        progress: UpdateProgress::default(),
    }
}

fn set_error(m: &mut Manager, err: String) {
    m.app_update.status = AppUpdateStatus::Error;
    m.app_update.error = err;
    m.app_update.checked_at = now_iso();
    m.broadcast();
}

impl Manager {
    /// Check for an update; when one exists, download it in the background.
    pub fn check_app_update(&mut self) {
        if !is_packaged() {
            log("info", "app updater: skipping check (running unpackaged / dev)");
            self.app_update.status = AppUpdateStatus::UpToDate;
            self.app_update.error.clear();
            self.app_update.checked_at = now_iso();
            self.broadcast();
            return;
        }
        if matches!(self.app_update.status, AppUpdateStatus::Checking | AppUpdateStatus::Downloading) {
            return;
        }
        // A downloaded update waits for the user (or the next quit).
        if self.staged_app_update.is_some() {
            return;
        }
        let Some(core) = self.core.upgrade() else { return };
        self.app_update.status = AppUpdateStatus::Checking;
        self.app_update.error.clear();
        self.broadcast();
        std::thread::spawn(move || run_check(&core));
    }

    pub fn dismiss_app_update(&mut self) {
        self.app_update.dismissed = true;
        self.broadcast();
    }
}

fn updater_config() -> Result<cargo_packager_updater::Config, String> {
    let pubkey = PUBKEY.filter(|k| !k.is_empty()).ok_or("This build has no update signing key, so it can't self-update.")?;
    Ok(cargo_packager_updater::Config {
        endpoints: vec![MANIFEST_URL.parse().map_err(|e| format!("{e}"))?],
        pubkey: pubkey.into(),
        ..Default::default()
    })
}

fn run_check(core: &Shared) {
    log("info", "app updater: checking for update");
    let result = (|| -> Result<Option<cargo_packager_updater::Update>, String> {
        let version = current_version().parse().map_err(|e| format!("{e}"))?;
        cargo_packager_updater::check_update(version, updater_config()?).map_err(|e| e.to_string())
    })();
    let update = match result {
        Ok(Some(u)) => u,
        Ok(None) => {
            let mut m = core.lock();
            m.app_update.status = AppUpdateStatus::UpToDate;
            m.app_update.latest_version = m.app_update.current_version.clone();
            m.app_update.error.clear();
            m.app_update.checked_at = now_iso();
            m.broadcast();
            return;
        }
        Err(e) => {
            log("error", &format!("app updater: {e}"));
            set_error(&mut core.lock(), e);
            return;
        }
    };
    let latest = normalize_app_version(&update.version);
    {
        let mut m = core.lock();
        m.app_update.status = AppUpdateStatus::Downloading;
        m.app_update.latest_version = latest.clone();
        m.app_update.release_notes = update.body.clone().unwrap_or_default();
        m.app_update.published_at = update.date.map(|d| d.to_string()).unwrap_or_default();
        m.app_update.error.clear();
        m.app_update.checked_at = now_iso();
        m.app_update.progress = UpdateProgress::default();
        if m.app_update_notified_for != latest {
            m.notify_simple(
                &format!("Airfetch {latest} is downloading"),
                "It will install the next time you quit Airfetch.",
                ClickAction::Focus,
            );
            m.app_update_notified_for = latest.clone();
        }
        m.broadcast();
    }
    let transferred = std::sync::atomic::AtomicU64::new(0);
    let progress_core = core.clone();
    let bytes = update.download_extended(
        |chunk, total| {
            let done = transferred.fetch_add(chunk as u64, std::sync::atomic::Ordering::Relaxed) + chunk as u64;
            let total = total.unwrap_or(0);
            let mut m = progress_core.lock();
            m.app_update.progress = UpdateProgress { percent: if total > 0 { done as f64 * 100.0 / total as f64 } else { 0.0 } };
            m.broadcast();
        },
        || {},
    );
    let mut m = core.lock();
    match bytes {
        Ok(bytes) => {
            m.app_update.status = AppUpdateStatus::Downloaded;
            m.app_update.progress = UpdateProgress { percent: 100.0 };
            m.staged_app_update = Some((update, bytes));
            m.notify_simple(
                &format!("Airfetch {} is ready to install", m.app_update.latest_version),
                "Click to restart Airfetch and apply the update.",
                ClickAction::InstallUpdate,
            );
            m.broadcast();
        }
        Err(e) => {
            log("error", &format!("app updater: {e}"));
            set_error(&mut m, e.to_string());
        }
    }
}

/// "Restart now": install the downloaded update and relaunch.
pub fn install(core: &Shared) {
    let staged = {
        let mut m = core.lock();
        if !is_packaged() || m.app_update.status != AppUpdateStatus::Downloaded {
            return;
        }
        m.shutdown();
        m.staged_app_update.take()
    };
    let Some((update, bytes)) = staged else { return };
    match update.install(bytes) {
        Ok(()) => relaunch(),
        Err(e) => set_error(&mut core.lock(), e.to_string()),
    }
}

/// On quit: apply a downloaded update without relaunching
/// (electron-updater's autoInstallOnAppQuit).
pub fn install_on_quit(core: &Shared) {
    let staged = core.lock().staged_app_update.take();
    if let Some((update, bytes)) = staged
        && let Err(e) = update.install(bytes)
    {
        log("error", &format!("app updater: install on quit failed: {e}"));
    }
}

fn relaunch() {
    let Ok(exe) = std::env::current_exe() else { std::process::exit(0) };
    #[cfg(target_os = "macos")]
    {
        // …/Airfetch.app/Contents/MacOS/airfetch → reopen the bundle.
        if let Some(bundle) = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")) {
            let _ = std::process::Command::new("/usr/bin/open").arg("-n").arg(bundle).spawn();
            std::process::exit(0);
        }
    }
    let target = std::env::var_os("APPIMAGE").map(std::path::PathBuf::from).unwrap_or(exe);
    let _ = std::process::Command::new(target).spawn();
    std::process::exit(0);
}

/// Re-check every six hours while the app is open.
pub fn start_timer(core: &Shared) {
    let core = core.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(SIX_HOURS);
            core.lock().check_app_update();
        }
    });
}

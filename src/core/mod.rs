//! Everything the Electron main process did: download manager, yt-dlp
//! install/upgrade, browser cookies, app self-update and OS integration.

pub mod app_update;
pub mod args;
pub mod browsers;
pub mod cookies;
pub mod manager;
pub mod model;
pub mod platform;
pub mod ytdlp;

#[cfg(test)]
mod recorded;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// `AIRFETCH_DEV=1` turns on debug logging (the Electron build's VERBOSE).
pub fn verbose() -> bool {
    std::env::var_os("AIRFETCH_DEV").is_some_and(|v| !v.is_empty())
}

pub fn log(level: &str, msg: &str) {
    if level == "debug" && !verbose() {
        return;
    }
    println!("[{}] {msg}", level.to_uppercase());
}

pub fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

/// Where the app keeps its state. Same folder as the Electron build's
/// `app.getPath('userData')`: `<config dir>/Airfetch`.
pub fn default_user_data() -> PathBuf {
    if let Some(dir) = std::env::var_os("AIRFETCH_USER_DATA") {
        return PathBuf::from(dir);
    }
    dirs::config_dir().unwrap_or_else(home_dir).join("Airfetch")
}

/// `app.getPath('downloads')`.
pub fn default_downloads() -> PathBuf {
    dirs::download_dir().unwrap_or_else(|| home_dir().join("Downloads"))
}

/// `new Date().toISOString()`.
pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Platform name as Node's `process.platform` spells it.
pub fn platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(windows) {
        "win32"
    } else {
        "linux"
    }
}

/// True for an installed build; false when run from `cargo run`/`target/`.
/// Stands in for Electron's `app.isPackaged`.
pub fn is_packaged() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let s = exe.to_string_lossy().replace('\\', "/");
    !(s.contains("/target/debug/") || s.contains("/target/release/") || s.contains("/target/"))
}

/// A `Command` that never flashes a console window on Windows.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Result of a captured child run (`spawnSync`-shaped).
#[derive(Debug, Clone)]
pub struct Captured {
    /// Exit code; `None` when the process died from a signal or timed out.
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Run a command to completion, capturing stdout/stderr. `Err` when it could
/// not be spawned. With a timeout, the child is killed when it runs over.
pub fn run_capture(program: &Path, args: &[&str], timeout: Option<Duration>) -> std::io::Result<Captured> {
    let mut child = command(program).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let out_t = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(o) = out.as_mut() {
            let _ = o.read_to_end(&mut s);
        }
        s
    });
    let err_t = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(e) = err.as_mut() {
            let _ = e.read_to_end(&mut s);
        }
        s
    });
    let child = std::sync::Arc::new(shared_child::SharedChild::new(child)?);
    let status = match timeout {
        None => child.wait()?.code(),
        Some(t) => {
            let (tx, rx) = mpsc::channel();
            let waiter = child.clone();
            std::thread::spawn(move || {
                let _ = tx.send(waiter.wait().map(|s| s.code()));
            });
            match rx.recv_timeout(t) {
                Ok(r) => r?,
                Err(_) => {
                    let _ = child.kill();
                    None
                }
            }
        }
    };
    let stdout = String::from_utf8_lossy(&out_t.join().unwrap_or_default()).into_owned();
    let stderr = String::from_utf8_lossy(&err_t.join().unwrap_or_default()).into_owned();
    Ok(Captured { status, stdout, stderr })
}

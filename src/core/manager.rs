//! The download manager: jobs, the concurrency queue, projects, history, and
//! the yt-dlp child processes. Port of the Electron build's `Manager` class.
//!
//! State lives in one `Manager` behind a mutex (`Core`). Work that blocked or
//! awaited in the original (spawning, cookie export, network) runs on
//! background threads that lock the manager only to read or apply results.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, Weak};
use std::time::Duration;

use regex::Regex;
use serde_json::Value;
use shared_child::SharedChild;

use super::cookies::{self, AccessStatus};
use super::model::*;
use super::platform::{self, ClickAction};
use super::{args, command, log, now_iso, uuid, ytdlp};

/// Per-job log buffer cap, so a runaway process can't pin unbounded memory.
const MAX_LOG_LINES: usize = 2000;

/// Where the app keeps state and where downloads go by default.
#[derive(Debug, Clone)]
pub struct Paths {
    pub user_data: PathBuf,
    pub downloads: PathBuf,
}

impl Paths {
    pub fn system() -> Self {
        Self { user_data: super::default_user_data(), downloads: super::default_downloads() }
    }
    pub fn prefs(&self) -> PathBuf {
        self.user_data.join("prefs.json")
    }
    fn legacy_history(&self) -> PathBuf {
        self.user_data.join("history.json")
    }
    /// `~/Downloads/Airfetch`: per-project folders live under here.
    pub fn download_root(&self) -> PathBuf {
        self.downloads.join("Airfetch")
    }
}

/// Shared handle: the manager plus the UI context to wake on changes.
pub struct Core {
    state: Mutex<Manager>,
}

pub type Shared = Arc<Core>;

impl Core {
    pub fn new(paths: Paths) -> Shared {
        Arc::new_cyclic(|weak| Core { state: Mutex::new(Manager::new(paths, weak.clone())) })
    }

    pub fn lock(&self) -> MutexGuard<'_, Manager> {
        // A panic while holding the lock leaves state usable; keep going.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// After the window is up: swap a staged yt-dlp, find and probe the
    /// engine, then the background checks. Mirrors `did-finish-load`.
    pub fn startup(self: &Arc<Self>) {
        let core = self.clone();
        std::thread::spawn(move || {
            let user_data = core.lock().paths.user_data.clone();
            ytdlp::apply_staged_upgrade(&user_data);
            Manager::resolve_ytdlp(&core);
            core.lock().broadcast();
            core.lock().warm_arc_cookies();
            let bg = core.clone();
            std::thread::spawn(move || Manager::background_update_check(&bg));
            core.lock().check_app_update();
            super::app_update::start_timer(&core);
        });
    }
}

struct Run {
    child: Arc<SharedChild>,
    last_stderr: String,
    /// Node's `child.killed`: a kill signal was delivered successfully.
    killed: bool,
}

/// What a finished-download notification needs.
struct NotifyInfo {
    status: String,
    title: String,
    url: String,
    file_path: Option<String>,
}

pub struct Manager {
    pub paths: Paths,
    pub prefs: Prefs,
    pub jobs: Vec<Job>,
    job_seq: u64,
    runs: HashMap<String, Run>,
    pub ytdlp_path: Option<PathBuf>,
    pub ytdlp_version: String,
    pub ytdlp_impersonate: BTreeSet<String>,
    pub launch_error: Option<String>,
    pub upgrade_state: UpgradeState,
    pub engine_check: EngineCheck,
    pub app_update: AppUpdate,
    pub(crate) app_update_notified_for: String,
    pub(crate) staged_app_update: Option<(cargo_packager_updater::Update, Vec<u8>)>,
    /// Bumped on every state change; the UI rebuilds its view when it moves.
    pub revision: u64,
    pub(crate) core: Weak<Core>,
    ctx: Option<egui::Context>,
    /// Tests turn this off to drive job state without spawning yt-dlp.
    pub(crate) spawn_jobs: bool,
}

fn load_json(file: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(file).ok()?).ok()
}

fn save_json(file: &Path, value: &impl serde::Serialize) {
    let res = (|| -> Result<(), String> {
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
        fs::write(file, text).map_err(|e| e.to_string())
    })();
    if let Err(e) = res {
        log("error", &format!("saveJSON {}: {e}", file.display()));
    }
}

/// Trim, drop path separators, cap at 60 chars: safe as a folder name.
pub fn sanitize_project_name(name: &str) -> String {
    name.trim().replace(['\\', '/'], "").chars().take(60).collect()
}

/// JS truthiness for a JSON value used as a string.
fn truthy_str(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn history_from_value(v: Option<&Value>) -> Vec<Arc<HistoryItem>> {
    match v {
        Some(Value::Array(items)) => items
            .iter()
            .filter(|i| i.is_object())
            .filter_map(|i| serde_json::from_value::<HistoryItem>(i.clone()).ok())
            .map(Arc::new)
            .collect(),
        _ => Vec::new(),
    }
}

/// Fill missing fields, drop malformed entries, guarantee one project.
fn normalize_projects(raw: Option<&Value>, fallback_dir: &str) -> Vec<Project> {
    let mut list = Vec::new();
    if let Some(Value::Array(items)) = raw {
        for p in items {
            let Value::Object(o) = p else { continue };
            let name = o.get("name").and_then(Value::as_str).map(sanitize_project_name).unwrap_or_default();
            list.push(Project {
                id: truthy_str(o.get("id")).unwrap_or_else(uuid),
                name: if name.is_empty() { "Untitled".into() } else { name },
                output_directory: truthy_str(o.get("outputDirectory")).unwrap_or_else(|| fallback_dir.to_string()),
                history: history_from_value(o.get("history")),
            });
        }
    }
    if list.is_empty() {
        list.push(Project { id: uuid(), name: "Default".into(), output_directory: fallback_dir.into(), history: Vec::new() });
    }
    list
}

/// `parseFloat`: the longest numeric prefix after leading whitespace.
fn js_parse_float(s: &str) -> Option<f64> {
    static NUM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[+-]?(Infinity|\d+\.?\d*(?:[eE][+-]?\d+)?|\.\d+(?:[eE][+-]?\d+)?)").expect("static regex")
    });
    let t = s.trim_start();
    let m = NUM.find(t)?;
    let txt = m.as_str();
    if txt.ends_with("Infinity") {
        return Some(if txt.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY });
    }
    txt.parse().ok()
}

/// `parseInt(s, 10)`; `None` for NaN.
fn js_parse_int(s: &str) -> Option<i64> {
    static INT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[+-]?\d+").expect("static regex"));
    INT.find(s.trim_start()).and_then(|m| m.as_str().parse().ok())
}

pub(crate) fn parse_percent(s: &str) -> f64 {
    js_parse_float(s.replacen('%', "", 1).trim()).filter(|n| n.is_finite()).unwrap_or(0.0)
}

/// JS `String.prototype.trim`: Unicode whitespace plus U+FEFF.
fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

/// "host – lastPathSegment", or the raw URL when it doesn't parse.
pub fn default_title(raw: &str) -> String {
    let Ok(u) = url::Url::parse(raw) else { return raw.to_string() };
    let mut host = u.host_str().unwrap_or("").to_string();
    if let Some(port) = u.port() {
        host = format!("{host}:{port}");
    }
    let last = u.path().split('/').rfind(|s| !s.is_empty()).unwrap_or("");
    if last.is_empty() { host } else { format!("{host} – {last}") }
}

fn file_path_size(p: Option<&str>) -> Option<u64> {
    fs::metadata(p.filter(|p| !p.is_empty())?).ok().map(|m| m.len())
}

static RECOVER_SKIP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\.(part|ytdl|temp|frag\d*|webp|jpg|jpeg|png|description|info\.json|en\.vtt|live_chat\.json)$")
        .expect("static regex")
});

/// After a non-zero exit: the after-move path if it exists, else the newest
/// non-empty file in the output dir whose name contains `[<id>]`.
fn recover_finished_file(job: &Job) -> Option<String> {
    if let Some(p) = job.file_path.as_deref().filter(|p| Path::new(p).exists()) {
        return Some(p.to_string());
    }
    let dir = job.options.output_directory.as_deref().filter(|d| !d.is_empty())?;
    if job.video_id.is_empty() {
        return None;
    }
    let needle = format!("[{}]", job.video_id);
    let mut best: Option<(PathBuf, std::time::SystemTime)> = None;
    for e in fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.contains(&needle) || RECOVER_SKIP.is_match(&name) {
            continue;
        }
        let full = Path::new(dir).join(&name);
        let Ok(st) = fs::metadata(&full) else { continue };
        if !st.is_file() || st.len() == 0 {
            continue;
        }
        let Ok(mtime) = st.modified() else { continue };
        if best.as_ref().is_none_or(|(_, t)| mtime > *t) {
            best = Some((full, mtime));
        }
    }
    best.map(|(p, _)| p.to_string_lossy().into_owned())
}

static BENIGN_NOISE: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"(?i)failed to decrypt cookie",
        r"(?i)UTF-8 decoding failed",
        r"(?i)Possibly the key is wrong",
        r"(?i)Deleting existing file",
    ]
    .iter()
    .map(|p| Regex::new(p).expect("static regex"))
    .collect()
});

/// Non-fatal yt-dlp warnings that appear on successful downloads.
pub fn is_benign_noise(line: &str) -> bool {
    BENIGN_NOISE.iter().any(|re| re.is_match(line))
}

static REPORT_HINT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*;?\s*please report this issue on\s+https?://github\.com/yt-dlp/yt-dlp/issues\S*[^.]*\.?")
        .expect("static regex")
});
static LATEST_HINT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s*Confirm you are on the latest version using\s+yt-dlp\s+-U\.?").expect("static regex"));
static BRAND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?-u:\b)yt-dlp(?-u:\b)").expect("static regex"));
static MULTI_SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s{2,}").expect("static regex"));

/// Drop yt-dlp's "report this upstream" hints and its name from user-facing
/// lines: Airfetch is the product the user reports issues against.
pub fn sanitize_engine_message(line: &str) -> String {
    let s = REPORT_HINT.replace_all(line, "");
    let s = LATEST_HINT.replace_all(&s, "");
    let s = BRAND.replace_all(&s, "the engine");
    let s = MULTI_SPACE.replace_all(&s, " ");
    js_trim(&s).to_string()
}

fn history_item_from(job: &Job) -> HistoryItem {
    HistoryItem {
        id: job.id.clone(),
        url: job.url.clone(),
        title: job.title.clone(),
        uploader: job.uploader.clone(),
        video_id: job.video_id.clone(),
        thumbnail_url: job.thumbnail_url.clone(),
        file_path: job.file_path.clone(),
        completed_at: job.finished_at.clone().unwrap_or_else(now_iso),
        mode: job.options.mode.clone(),
        status: job.status.as_str().into(),
        error_message: job.error_message.clone(),
        console_log: Some(job.log_lines.iter().cloned().collect::<Vec<_>>().join("\n")),
        file_size_bytes: file_path_size(job.file_path.as_deref()),
        extra: Default::default(),
    }
}

fn append_log_line(job: &mut Job, line: &str) {
    job.log_lines.push_back(line.to_string());
    while job.log_lines.len() > MAX_LOG_LINES {
        job.log_lines.pop_front();
    }
}

/// Split a child stream into lines on `\n` / `\r\n` (not bare `\r`).
fn read_lines(stream: impl Read, mut on_line: impl FnMut(String)) {
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                if buf.last() == Some(&b'\n') {
                    buf.pop();
                    if buf.last() == Some(&b'\r') {
                        buf.pop();
                    }
                }
                if !buf.is_empty() {
                    on_line(String::from_utf8_lossy(&buf).into_owned());
                }
            }
        }
    }
}

/// SIGTERM on Unix (Node's default `kill()`), TerminateProcess on Windows.
fn terminate(child: &SharedChild) -> bool {
    #[cfg(unix)]
    {
        use shared_child::unix::SharedChildExt;
        child.send_signal(libc::SIGTERM).is_ok()
    }
    #[cfg(not(unix))]
    {
        child.kill().is_ok()
    }
}

impl Manager {
    fn new(paths: Paths, core: Weak<Core>) -> Self {
        let root = paths.download_root().to_string_lossy().into_owned();
        let raw = load_json(&paths.prefs()).filter(Value::is_object).unwrap_or_else(|| Value::Object(Default::default()));
        let mut prefs: Prefs = serde_json::from_value(raw.clone()).unwrap_or_default();
        let raw_defaults = raw.get("defaults");
        if raw_defaults.and_then(|d| d.get("outputDirectory")).is_none() {
            prefs.defaults.output_directory = Some(root.clone());
        }
        let mut m = Manager {
            paths,
            prefs,
            jobs: Vec::new(),
            job_seq: 0,
            runs: HashMap::new(),
            ytdlp_path: None,
            ytdlp_version: String::new(),
            ytdlp_impersonate: BTreeSet::new(),
            launch_error: None,
            upgrade_state: UpgradeState::default(),
            engine_check: EngineCheck::Idle,
            app_update: super::app_update::initial_state(),
            app_update_notified_for: String::new(),
            staged_app_update: None,
            revision: 0,
            core,
            ctx: None,
            spawn_jobs: true,
        };
        let current_dir = m.prefs.defaults.output_directory.clone().unwrap_or_default();
        let raw_projects = raw.get("projects");
        let has_projects = matches!(raw_projects, Some(Value::Array(a)) if !a.is_empty());
        if !has_projects {
            // One-time migration from the pre-projects layout: the global
            // history file and defaults.outputDirectory become "Default".
            let legacy = history_from_value(load_json(&m.paths.legacy_history()).as_ref());
            let dir = truthy_str(raw_defaults.and_then(|d| d.get("outputDirectory"))).unwrap_or(current_dir);
            let id = uuid();
            m.prefs.projects = vec![Project { id: id.clone(), name: "Default".into(), output_directory: dir, history: legacy }];
            m.prefs.active_project_id = Some(id);
            let _ = fs::remove_file(m.paths.legacy_history());
            m.save_prefs();
        } else {
            m.prefs.projects = normalize_projects(raw_projects, &current_dir);
            let active_ok = m.prefs.projects.iter().any(|p| Some(&p.id) == m.prefs.active_project_id.as_ref());
            if !active_ok {
                m.prefs.active_project_id = Some(m.prefs.projects[0].id.clone());
            }
            // Persist the normalized shape so a malformed prefs.json heals once.
            let normalized = serde_json::to_value(&m.prefs.projects).unwrap_or(Value::Null);
            let raw_active = raw.get("activeProjectId").and_then(Value::as_str).map(str::to_string);
            if Some(&normalized) != raw_projects || m.prefs.active_project_id != raw_active {
                m.save_prefs();
            }
        }
        // The download folder lives on the project now.
        m.prefs.defaults.output_directory = None;
        m.ensure_output_dir();
        m
    }

    pub fn attach(&mut self, ctx: egui::Context) {
        self.ctx = Some(ctx);
    }

    fn core(&self) -> Option<Shared> {
        self.core.upgrade()
    }

    /// Mark state changed and wake the UI.
    pub fn broadcast(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        if let Some(ctx) = &self.ctx {
            ctx.request_repaint();
        }
    }

    pub fn save_prefs(&self) {
        save_json(&self.paths.prefs(), &self.prefs);
    }

    pub fn ytdlp_managed_installed(&self) -> bool {
        ytdlp::bin_path(&self.paths.user_data).exists()
    }

    fn resolve_ytdlp(core: &Shared) {
        let user_data = core.lock().paths.user_data.clone();
        let found = ytdlp::locate(&user_data);
        {
            // Downloads can start as soon as the executable is found.
            let mut m = core.lock();
            m.ytdlp_path = found.clone();
            m.broadcast();
            if found.is_none() {
                m.ytdlp_version.clear();
                m.ytdlp_impersonate.clear();
                return;
            }
        }
        let Some(bin) = found else { return };
        let b2 = bin.clone();
        let version_t = std::thread::spawn(move || ytdlp::probe_version(&b2));
        let impersonate = ytdlp::probe_impersonate_targets(Some(&bin));
        let version = version_t.join().unwrap_or_default();
        let mut m = core.lock();
        m.ytdlp_version = version;
        let list = impersonate.iter().cloned().collect::<Vec<_>>().join(",");
        m.ytdlp_impersonate = impersonate;
        let shown = if list.is_empty() { "none".to_string() } else { list };
        log("info", &format!("yt-dlp impersonate targets: {shown} (bin={})", bin.display()));
    }

    fn ensure_output_dir(&self) {
        for p in &self.prefs.projects {
            if !p.output_directory.is_empty() {
                let _ = fs::create_dir_all(&p.output_directory);
            }
        }
    }

    /// Export Arc's jar in the background so the first download doesn't pay
    /// for it. No-op unless Arc is the chosen browser.
    pub fn warm_arc_cookies(&self) {
        if self.prefs.cookies_browser != "arc" || !cfg!(target_os = "macos") {
            return;
        }
        let profile = self.prefs.cookies_profile.clone();
        std::thread::spawn(move || match cookies::get_arc_cookies_file(&profile) {
            Ok(_) => log("info", "Arc cookies pre-warmed"),
            Err(e) => log("info", &format!("Arc cookie warm skipped: {e}")),
        });
    }

    /// Apply a prefs change (`updatePrefs`). `defaults.outputDirectory` can't
    /// come back: the folder belongs to the project.
    pub fn update_prefs(&mut self, f: impl FnOnce(&mut Prefs)) {
        let before_max = self.prefs.max_concurrent_downloads.clone();
        let before_cookies = (self.prefs.cookies_browser.clone(), self.prefs.cookies_profile.clone());
        f(&mut self.prefs);
        self.prefs.defaults.output_directory = None;
        self.save_prefs();
        self.ensure_output_dir();
        if self.prefs.max_concurrent_downloads != before_max {
            self.dispatch_queue();
        }
        if (self.prefs.cookies_browser.clone(), self.prefs.cookies_profile.clone()) != before_cookies {
            self.warm_arc_cookies();
        }
        self.broadcast();
    }

    pub fn update_defaults(&mut self, f: impl FnOnce(&mut Options)) {
        self.update_prefs(|p| f(&mut p.defaults));
    }

    // ── projects ─────────────────────────────────────────────────────────

    pub fn active_project(&self) -> Option<&Project> {
        let list = &self.prefs.projects;
        list.iter().find(|p| Some(&p.id) == self.prefs.active_project_id.as_ref()).or(list.first())
    }

    fn active_project_mut(&mut self) -> Option<&mut Project> {
        let idx = self
            .prefs
            .projects
            .iter()
            .position(|p| Some(&p.id) == self.prefs.active_project_id.as_ref())
            .or(if self.prefs.projects.is_empty() { None } else { Some(0) })?;
        self.prefs.projects.get_mut(idx)
    }

    /// The project a job files into: its own, else the active one.
    fn owner_mut(&mut self, project_id: Option<&str>) -> Option<&mut Project> {
        match self.prefs.projects.iter().position(|p| Some(p.id.as_str()) == project_id) {
            Some(i) => self.prefs.projects.get_mut(i),
            None => self.active_project_mut(),
        }
    }

    pub fn switch_project(&mut self, id: &str) -> bool {
        if !self.prefs.projects.iter().any(|p| p.id == id) {
            return false;
        }
        self.prefs.active_project_id = Some(id.to_string());
        self.save_prefs();
        self.broadcast();
        true
    }

    pub fn create_project(&mut self, name: &str) -> String {
        let clean = sanitize_project_name(name);
        let clean = if clean.is_empty() { "Untitled".to_string() } else { clean };
        let id = uuid();
        let dir = self.paths.download_root().join(&clean).to_string_lossy().into_owned();
        self.prefs.projects.push(Project { id: id.clone(), name: clean, output_directory: dir, history: Vec::new() });
        self.prefs.active_project_id = Some(id.clone());
        self.save_prefs();
        self.ensure_output_dir();
        self.broadcast();
        id
    }

    pub fn rename_project(&mut self, id: &str, name: &str) -> bool {
        let clean = sanitize_project_name(name);
        let Some(p) = self.prefs.projects.iter_mut().find(|p| p.id == id) else { return false };
        if clean.is_empty() {
            return false;
        }
        p.name = clean;
        self.save_prefs();
        self.broadcast();
        true
    }

    /// Refused for the last project and for one with live downloads.
    pub fn delete_project(&mut self, id: &str) -> bool {
        if self.prefs.projects.len() <= 1 {
            return false;
        }
        if self.jobs.iter().any(|j| j.project_id.as_deref() == Some(id) && !j.status.is_terminal()) {
            return false;
        }
        self.jobs.retain(|j| j.project_id.as_deref() != Some(id));
        self.prefs.projects.retain(|p| p.id != id);
        if self.prefs.active_project_id.as_deref() == Some(id) {
            self.prefs.active_project_id = Some(self.prefs.projects[0].id.clone());
        }
        self.save_prefs();
        self.broadcast();
        true
    }

    pub fn set_project_folder(&mut self, id: &str, dir: &str) -> bool {
        let Some(p) = self.prefs.projects.iter_mut().find(|p| p.id == id) else { return false };
        if dir.is_empty() {
            return false;
        }
        p.output_directory = dir.to_string();
        self.save_prefs();
        self.ensure_output_dir();
        self.broadcast();
        true
    }

    pub fn set_launch_error(&mut self, err: Option<String>) {
        self.launch_error = err;
        self.broadcast();
    }

    /// Change status and, when it really changes, restamp the ordering seq.
    fn set_status(&mut self, idx: usize, status: Status) {
        if self.jobs[idx].status == status {
            return;
        }
        self.job_seq += 1;
        self.jobs[idx].status = status;
        self.jobs[idx].seq = self.job_seq;
    }

    fn job_idx(&self, id: &str) -> Option<usize> {
        self.jobs.iter().position(|j| j.id == id)
    }

    // ── jobs ─────────────────────────────────────────────────────────────

    /// Jobs with a live child; drives the concurrency cap.
    pub fn running_count(&self) -> usize {
        self.jobs.iter().filter(|j| matches!(j.status, Status::Running | Status::Merging)).count()
    }

    pub fn concurrency_limit(&self) -> f64 {
        match self.prefs.max_concurrent_downloads.as_f64() {
            Some(n) if n.is_finite() && n > 0.0 => n,
            _ => 4.0,
        }
    }

    fn at_capacity(&self) -> bool {
        self.running_count() as f64 >= self.concurrency_limit()
    }

    /// Promote queued jobs, oldest first (new jobs go to the front).
    fn dispatch_queue(&mut self) {
        let mut slots = self.concurrency_limit() - self.running_count() as f64;
        if slots <= 0.0 {
            return;
        }
        let mut i = self.jobs.len();
        while i > 0 && slots > 0.0 {
            i -= 1;
            if self.jobs[i].status != Status::Queued {
                continue;
            }
            self.set_status(i, Status::Running);
            self.jobs[i].last_log.clear();
            let id = self.jobs[i].id.clone();
            self.launch_process(&id);
            slots -= 1.0;
        }
    }

    /// Queue or start a download in the active project. Returns the job id.
    pub fn start(&mut self, url: &str) -> Option<String> {
        let cleaned = js_trim(url).to_string();
        if cleaned.is_empty() {
            return None;
        }
        if self.ytdlp_path.is_none() {
            self.set_launch_error(Some("Downloader Engine is not installed. Install it from the toolbar.".into()));
            return None;
        }
        let (project_id, dir) = match self.active_project() {
            Some(p) => (Some(p.id.clone()), Some(p.output_directory.clone())),
            None => (None, None),
        };
        let mut opts = self.prefs.defaults.clone();
        opts.output_directory = dir;
        opts.cookies_from_browser = self.prefs.cookies_browser.clone();
        opts.cookies_browser_profile = self.prefs.cookies_profile.clone();
        opts.custom_browser = self.prefs.custom_browsers.iter().find(|b| b.id == self.prefs.cookies_browser).cloned();
        let will_queue = self.at_capacity();
        self.job_seq += 1;
        let job = Job {
            id: uuid(),
            project_id,
            url: cleaned.clone(),
            options: opts,
            status: if will_queue { Status::Queued } else { Status::Running },
            seq: self.job_seq,
            percent: 0.0,
            eta: "—".into(),
            speed: "—".into(),
            downloaded: "—".into(),
            total: "—".into(),
            title: default_title(&cleaned),
            video_id: String::new(),
            uploader: String::new(),
            thumbnail_url: None,
            file_path: None,
            finished_at: None,
            last_log: if will_queue { "Queued".into() } else { String::new() },
            log_lines: VecDeque::new(),
            error_message: None,
            is_playlist: false,
            playlist_index: 0,
            playlist_count: 0,
            completed_entries: Vec::new(),
        };
        let id = job.id.clone();
        self.jobs.insert(0, job);
        if !will_queue {
            self.launch_process(&id);
        }
        self.broadcast();
        Some(id)
    }

    pub fn start_multiple(&mut self, urls: &[String]) -> Vec<String> {
        urls.iter().filter_map(|u| self.start(u)).collect()
    }

    fn launch_process(&mut self, job_id: &str) {
        if !self.spawn_jobs {
            return;
        }
        let Some(core) = self.core() else { return };
        let id = job_id.to_string();
        std::thread::spawn(move || launch(&core, &id));
    }

    /// Signal the job's child; escalate to a hard kill after 3 s if the
    /// first signal could not be delivered.
    fn kill_run(&mut self, job_id: &str) {
        let Some(run) = self.runs.get_mut(job_id) else { return };
        if run.killed {
            return;
        }
        if terminate(&run.child) {
            run.killed = true;
        }
        let Some(core) = self.core() else { return };
        let id = job_id.to_string();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            let m = core.lock();
            if let Some(r) = m.runs.get(&id)
                && !r.killed
            {
                let _ = r.child.kill();
            }
        });
    }

    pub fn cancel(&mut self, job_id: &str) {
        let idx = self.job_idx(job_id);
        // A queued job never held a slot: just drop it.
        if let Some(i) = idx
            && self.jobs[i].status == Status::Queued
        {
            let j = &mut self.jobs[i];
            j.status = Status::Cancelled;
            j.finished_at = Some(now_iso());
            j.error_message = Some("Cancelled by user".into());
            self.move_to_history(job_id);
            self.broadcast();
            return;
        }
        self.kill_run(job_id);
        if let Some(i) = idx {
            let j = &mut self.jobs[i];
            cookies::cleanup_cookie_file(j.options.dia_cookies_file.take().as_deref());
            j.status = Status::Cancelled;
            j.finished_at = Some(now_iso());
            j.error_message = Some("Cancelled by user".into());
            self.move_to_history(job_id);
        }
        self.dispatch_queue();
        self.broadcast();
    }

    pub fn pause(&mut self, job_id: &str) {
        let Some(i) = self.job_idx(job_id) else { return };
        let st = self.jobs[i].status;
        if st == Status::Paused || st == Status::Queued || st.is_terminal() {
            return;
        }
        // Flip status before killing so on_exit doesn't mark it failed.
        self.set_status(i, Status::Paused);
        self.jobs[i].eta = "—".into();
        self.jobs[i].speed = "—".into();
        self.kill_run(job_id);
        log("info", &format!("job={} paused at {}%", short(job_id), js_num(self.jobs[i].percent)));
        self.dispatch_queue();
        self.broadcast();
    }

    pub fn resume(&mut self, job_id: &str) {
        let Some(i) = self.job_idx(job_id) else { return };
        if self.jobs[i].status != Status::Paused {
            return;
        }
        if self.ytdlp_path.is_none() {
            self.set_launch_error(Some("Downloader Engine is not installed. Install it from the toolbar.".into()));
            return;
        }
        self.jobs[i].error_message = None;
        self.jobs[i].finished_at = None;
        if self.at_capacity() {
            self.set_status(i, Status::Queued);
            let j = &mut self.jobs[i];
            j.eta = "—".into();
            j.speed = "—".into();
            j.last_log = "Queued".into();
            log("info", &format!("job={} resume queued (cap reached)", short(job_id)));
        } else {
            self.set_status(i, Status::Running);
            log("info", &format!("job={} resuming from {}%", short(job_id), js_num(self.jobs[i].percent)));
            self.launch_process(job_id);
        }
        self.broadcast();
    }

    pub fn retry(&mut self, history_id: &str) {
        let Some(active) = self.active_project_mut() else { return };
        let Some(item) = active.history.iter().find(|h| h.id == history_id).cloned() else { return };
        active.history.retain(|h| h.id != history_id);
        self.save_prefs();
        self.start(&item.url);
    }

    pub fn remove_history(&mut self, id: &str) {
        let Some(active) = self.active_project_mut() else { return };
        active.history.retain(|h| h.id != id);
        self.save_prefs();
        self.broadcast();
    }

    pub fn clear_history(&mut self) {
        let Some(active) = self.active_project_mut() else { return };
        active.history.clear();
        self.save_prefs();
        self.broadcast();
    }

    pub fn clear_finished_jobs(&mut self) {
        let active = self.active_project().map(|p| p.id.clone());
        self.jobs.retain(|j| !j.status.is_terminal() || j.project_id != active);
        self.broadcast();
    }

    fn move_to_history(&mut self, job_id: &str) {
        let Some(idx) = self.job_idx(job_id) else { return };
        if !self.jobs[idx].status.is_terminal() {
            return;
        }
        let job = self.jobs.remove(idx);
        let Some(owner) = self.owner_mut(job.project_id.as_deref()) else { return };
        // For playlists the earlier entries are already filed; this rounds out the set.
        if job.file_path.is_some() || !job.is_playlist || job.completed_entries.is_empty() {
            let item = Arc::new(history_item_from(&job));
            owner.history.retain(|h| h.id != item.id);
            owner.history.insert(0, item);
        }
        self.save_prefs();
    }

    pub(crate) fn on_stdout(&mut self, job_id: &str, raw: &str) {
        let line = js_trim(raw);
        if line.is_empty() {
            return;
        }
        let Some(i) = self.job_idx(job_id) else { return };
        if let Some(rest) = line.strip_prefix("[AFPROG]") {
            let p: Vec<&str> = rest.split('\x1f').collect();
            if p.len() >= 8 {
                let j = &mut self.jobs[i];
                j.percent = parse_percent(p[1]);
                j.eta = if p[2].is_empty() { "—".into() } else { p[2].into() };
                j.speed = if p[3].is_empty() { "—".into() } else { p[3].into() };
                j.downloaded = p[4].into();
                j.total = p[5].into();
                if !p[7].is_empty() && p[7] != "NA" {
                    j.title = p[7].into();
                }
                let next = match p[0] {
                    "finished" => Status::Merging,
                    "error" => Status::Failed,
                    _ => Status::Running,
                };
                self.set_status(i, next);
            }
        } else if let Some(rest) = line.strip_prefix("[AFMETA]") {
            let p: Vec<&str> = rest.split('\x1f').collect();
            if p.len() >= 6 {
                let id = if !p[0].is_empty() && p[0] != "NA" { p[0] } else { "" };
                // A new id means yt-dlp moved to the next playlist entry: file
                // the finished one first so each video gets its own row.
                let j = &self.jobs[i];
                if !id.is_empty() && !j.video_id.is_empty() && id != j.video_id && j.file_path.is_some() {
                    self.archive_playlist_entry(i);
                }
                let j = &mut self.jobs[i];
                if !p[1].is_empty() && p[1] != "NA" {
                    j.title = p[1].into();
                }
                if !p[3].is_empty() && p[3] != "NA" {
                    j.uploader = p[3].into();
                }
                if !id.is_empty() {
                    j.video_id = id.into();
                }
                if !p[4].is_empty() && p[4] != "NA" {
                    j.thumbnail_url = Some(p[4].into());
                }
                let idx = p.get(6).and_then(|s| js_parse_int(s));
                let total = p.get(7).and_then(|s| js_parse_int(s));
                if let Some(idx) = idx.filter(|n| *n >= 1) {
                    j.is_playlist = true;
                    j.playlist_index = idx;
                    if let Some(t) = total.filter(|t| *t > 0) {
                        j.playlist_count = t;
                    }
                }
                // Reset per-entry progress for the next entry.
                j.percent = 0.0;
                j.file_path = None;
            }
        } else if let Some(rest) = line.strip_prefix("[AFFILE]") {
            let fp = match rest.find('\x1f') {
                Some(sep) => js_trim(&rest[sep + 1..]),
                None => js_trim(rest),
            };
            if !fp.is_empty() {
                self.jobs[i].file_path = Some(fp.to_string());
            }
        } else {
            let j = &mut self.jobs[i];
            j.last_log = line.to_string();
            append_log_line(j, line);
        }
        self.broadcast();
    }

    /// File a finished playlist entry before the next entry's metadata
    /// overwrites the job fields.
    fn archive_playlist_entry(&mut self, i: usize) {
        let j = &self.jobs[i];
        let entry = Arc::new(HistoryItem {
            id: uuid(),
            url: j.url.clone(),
            title: j.title.clone(),
            uploader: j.uploader.clone(),
            video_id: j.video_id.clone(),
            thumbnail_url: j.thumbnail_url.clone(),
            file_path: j.file_path.clone(),
            completed_at: now_iso(),
            mode: j.options.mode.clone(),
            status: "finished".into(),
            error_message: None,
            console_log: None,
            file_size_bytes: file_path_size(j.file_path.as_deref()),
            extra: Default::default(),
        });
        let project_id = j.project_id.clone();
        self.jobs[i].completed_entries.push(entry.clone());
        if let Some(owner) = self.owner_mut(project_id.as_deref()) {
            owner.history.retain(|h| h.id != entry.id);
            owner.history.insert(0, entry.clone());
        }
        self.save_prefs();
        self.notify_job_finished(NotifyInfo {
            status: "finished".into(),
            title: entry.title.clone(),
            url: entry.url.clone(),
            file_path: entry.file_path.clone(),
        });
    }

    pub(crate) fn on_stderr(&mut self, job_id: &str, raw: &str) {
        let line = js_trim(raw);
        if line.is_empty() {
            return;
        }
        if let Some(run) = self.runs.get_mut(job_id) {
            if run.last_stderr == line {
                return;
            }
            run.last_stderr = line.to_string();
        }
        let Some(i) = self.job_idx(job_id) else { return };
        log("info", &format!("job={} stderr {line}", short(job_id)));
        append_log_line(&mut self.jobs[i], line);
        // Non-fatal warnings stay out of the row and the error banner.
        if is_benign_noise(line) {
            self.broadcast();
            return;
        }
        let clean = sanitize_engine_message(line);
        if clean.is_empty() {
            self.broadcast();
            return;
        }
        let j = &mut self.jobs[i];
        if clean.to_lowercase().contains("error") && j.error_message.is_none() {
            j.error_message = Some(clean.clone());
        }
        j.last_log = clean;
        self.broadcast();
    }

    pub(crate) fn on_exit(&mut self, job_id: &str, code: i32) {
        let idx = self.job_idx(job_id);
        self.runs.remove(job_id);
        let Some(i) = idx else { return };
        // A pause kills the child but the job stays resumable.
        if self.jobs[i].status == Status::Paused {
            log("info", &format!("job={} exit={code} (paused)", short(job_id)));
            self.broadcast();
            return;
        }
        let j = &mut self.jobs[i];
        cookies::cleanup_cookie_file(j.options.dia_cookies_file.take().as_deref());
        j.finished_at = Some(now_iso());
        if code == 0 {
            j.status = Status::Finished;
            j.percent = 100.0;
        } else if j.status != Status::Cancelled {
            // A failed postprocessor often leaves a working file on disk.
            if let Some(recovered) = recover_finished_file(j) {
                j.file_path = Some(recovered);
                j.status = Status::Finished;
                j.percent = 100.0;
                if j.last_log.is_empty() {
                    j.last_log = "Finished with postprocessing warning".into();
                }
                j.error_message = None;
            } else {
                j.status = Status::Failed;
                if j.error_message.is_none() {
                    j.error_message = Some(format!("Downloader Engine exited with code {code}"));
                }
            }
        }
        log("info", &format!("job={} exit={code} status={}", short(job_id), j.status.as_str()));
        // Playlists already notified per entry for success.
        let already = j.is_playlist && !j.completed_entries.is_empty() && j.status == Status::Finished;
        if !already {
            let info = NotifyInfo {
                status: j.status.as_str().into(),
                title: j.title.clone(),
                url: j.url.clone(),
                file_path: j.file_path.clone(),
            };
            self.notify_job_finished(info);
        }
        self.move_to_history(job_id);
        self.dispatch_queue();
        self.broadcast();
    }

    fn notify_job_finished(&self, job: NotifyInfo) {
        if !self.prefs.notify_on_complete {
            return;
        }
        let failure = job.status == "failed" || job.status == "cancelled";
        let title = match (failure, job.status.as_str()) {
            (true, "cancelled") => "Download cancelled",
            (true, _) => "Download failed",
            _ => "Download complete",
        };
        let body = if !job.title.is_empty() { job.title } else { job.url };
        // Click reveals a finished file; otherwise it focuses the window.
        let action = match job.file_path {
            Some(p) if !failure => ClickAction::Reveal(p),
            _ => ClickAction::Focus,
        };
        let ctx = self.ctx.clone();
        let core = self.core.clone();
        platform::notify(title, &body, action, move |a| handle_click(a, ctx.as_ref(), &core));
    }

    pub(crate) fn notify_simple(&self, title: &str, body: &str, action: ClickAction) {
        let ctx = self.ctx.clone();
        let core = self.core.clone();
        platform::notify(title, body, action, move |a| handle_click(a, ctx.as_ref(), &core));
    }

    // ── yt-dlp install ───────────────────────────────────────────────────

    pub fn install_or_upgrade(&mut self) -> bool {
        if self.upgrade_state.status == UpgradeStatus::Running {
            return false;
        }
        self.upgrade_state =
            UpgradeState { status: UpgradeStatus::Running, progress: 0.0, output: "Fetching latest release…".into() };
        self.broadcast();
        let Some(core) = self.core() else { return false };
        let user_data = self.paths.user_data.clone();
        std::thread::spawn(move || {
            let progress_core = core.clone();
            let res = ytdlp::install(&user_data, &mut |frac| {
                let mut m = progress_core.lock();
                m.upgrade_state.progress = frac;
                m.upgrade_state.output = format!("Downloading {}%", (frac * 100.0).round());
                m.broadcast();
            });
            match res {
                Ok((p, tag)) => {
                    core.lock().ytdlp_path = Some(p.clone());
                    let version = ytdlp::probe_version(&p);
                    // Same path as the old binary: drop its cached probe.
                    ytdlp::forget_impersonate_targets(&p);
                    let imp = ytdlp::probe_impersonate_targets(Some(&p));
                    let mut m = core.lock();
                    m.ytdlp_version = version;
                    m.ytdlp_impersonate = imp;
                    m.upgrade_state =
                        UpgradeState { status: UpgradeStatus::Success, progress: 1.0, output: format!("Installed {tag}") };
                    log("info", &format!("yt-dlp install OK tag={tag} path={}", p.display()));
                    m.broadcast();
                }
                Err(e) => {
                    let mut m = core.lock();
                    m.upgrade_state = UpgradeState { status: UpgradeStatus::Failed, progress: 0.0, output: e.clone() };
                    log("error", &format!("yt-dlp install failed: {e}"));
                    m.broadcast();
                }
            }
        });
        true
    }

    /// "Check for updates" on the download engine: install the newest
    /// release right away when it's newer than the one in use.
    pub fn check_engine_update(&mut self) {
        if self.upgrade_state.status == UpgradeStatus::Running || self.engine_check == EngineCheck::Checking {
            return;
        }
        let Some(core) = self.core() else { return };
        self.engine_check = EngineCheck::Checking;
        self.broadcast();
        std::thread::spawn(move || {
            let latest = ytdlp::latest_tag();
            let mut m = core.lock();
            match latest {
                Err(e) => m.engine_check = EngineCheck::Error(e),
                Ok(tag) => {
                    let current = m.ytdlp_version.clone();
                    let managed = m.ytdlp_managed_installed();
                    if managed && !current.is_empty() && ytdlp::compare_versions(&tag, &current).is_le() {
                        m.engine_check = EngineCheck::UpToDate(current);
                    } else {
                        m.engine_check = EngineCheck::Updating(tag);
                        m.install_or_upgrade();
                    }
                }
            }
            m.broadcast();
        });
    }

    pub fn reset_upgrade_state(&mut self) {
        self.upgrade_state = UpgradeState::default();
        self.broadcast();
    }

    /// Stage the newest yt-dlp for the next launch. Skipped during a manual
    /// install and before the first managed install exists.
    fn background_update_check(core: &Shared) {
        let (user_data, version) = {
            let m = core.lock();
            if m.upgrade_state.status == UpgradeStatus::Running {
                log("info", "yt-dlp updater: skipping background check (manual install in progress)");
                return;
            }
            if m.ytdlp_path.is_none() || !m.ytdlp_managed_installed() {
                log("info", "yt-dlp updater: skipping background check (no managed binary — first run)");
                return;
            }
            (m.paths.user_data.clone(), m.ytdlp_version.clone())
        };
        match ytdlp::stage_background_upgrade(&user_data, &version) {
            Ok(Some(tag)) => log("info", &format!("yt-dlp updater: {tag} staged for next launch")),
            Ok(None) => {}
            Err(e) => log("error", &format!("yt-dlp updater: background check failed: {e}")),
        }
    }

    /// Stop every running yt-dlp on quit.
    pub fn shutdown(&mut self) {
        for run in self.runs.values() {
            terminate(&run.child);
        }
    }
}

fn handle_click(action: ClickAction, ctx: Option<&egui::Context>, core: &Weak<Core>) {
    match action {
        ClickAction::Reveal(p) => platform::reveal(&p),
        ClickAction::Focus => {
            if let Some(ctx) = ctx {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        ClickAction::InstallUpdate => {
            if let Some(core) = core.upgrade() {
                super::app_update::install(&core);
            }
        }
    }
}

fn short(id: &str) -> &str {
    &id[..id.len().min(8)]
}

/// Number as JS would print it in a template string (`5`, not `5.0`).
fn js_num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") }
}

/// Background part of `launchProcess`: cookies, impersonation probe, spawn.
/// Bails whenever the job was paused/cancelled while it worked.
fn launch(core: &Shared, job_id: &str) {
    let still_running = |m: &Manager| m.job_idx(job_id).filter(|&i| m.jobs[i].status == Status::Running);
    let (browser, profile, ytdlp_path) = {
        let m = core.lock();
        let Some(i) = still_running(&m) else { return };
        let o = &m.jobs[i].options;
        (o.cookies_from_browser.clone(), o.cookies_browser_profile.clone(), m.ytdlp_path.clone())
    };
    if browser == "safari" {
        let access = cookies::safari_cookie_access(&profile);
        let mut m = core.lock();
        let Some(i) = still_running(&m) else { return };
        let skip = access.status != AccessStatus::Ready;
        let o = &mut m.jobs[i].options;
        o.skip_browser_cookies = skip;
        if let Some(p) = access.path {
            o.cookies_browser_profile = p;
        }
        if skip {
            m.set_launch_error(Some(format!("{} Public videos can still download.", access.message)));
        }
    }
    if browser == "arc" && cfg!(target_os = "macos") {
        let res = cookies::get_arc_cookies_file(&profile);
        let mut m = core.lock();
        if let Some(i) = m.job_idx(job_id) {
            match res {
                Ok(p) => m.jobs[i].options.arc_cookies_file = Some(p),
                Err(e) => {
                    m.jobs[i].options.arc_cookies_file = None;
                    log("error", &format!("Arc cookies export failed: {e}"));
                    m.jobs[i].last_log = format!("Arc cookies unavailable: {e}");
                    m.broadcast();
                }
            }
        }
    }
    let custom_chromium = {
        let m = core.lock();
        m.job_idx(job_id).and_then(|i| m.jobs[i].options.custom_browser.clone()).filter(|cb| {
            browser.starts_with("custom:")
                && cb.engine == crate::core::model::BrowserEngine::Chromium
                && cb.keychain_service.is_some()
        })
    };
    if (browser == "dia" || custom_chromium.is_some()) && cfg!(target_os = "macos") {
        let old = {
            let mut m = core.lock();
            let Some(i) = m.job_idx(job_id) else { return };
            m.jobs[i].options.dia_cookies_file.take()
        };
        cookies::cleanup_cookie_file(old.as_deref());
        let res = match &custom_chromium {
            Some(cb) => cookies::export_custom_cookies(cb, &profile),
            None => cookies::export_dia_cookies(&profile),
        };
        let label = custom_chromium.as_ref().map(|c| c.name.clone()).unwrap_or_else(|| "Dia".into());
        let mut m = core.lock();
        if let Some(i) = m.job_idx(job_id) {
            match res {
                Ok(p) => m.jobs[i].options.dia_cookies_file = Some(p),
                Err(e) => {
                    log("error", &format!("{label} cookies export failed: {e}"));
                    m.jobs[i].last_log = format!("{label} cookies unavailable: {e}");
                    m.broadcast();
                }
            }
        }
    }
    if still_running(&core.lock()).is_none() {
        return;
    }
    // Cached after start-up, so this normally returns without spawning.
    let support = ytdlp::probe_impersonate_targets(ytdlp_path.as_deref());

    let mut m = core.lock();
    let Some(i) = still_running(&m) else { return };
    let Some(bin) = m.ytdlp_path.clone() else { return };
    let imp = args::choose_impersonate(&m.jobs[i].options, &support);
    m.jobs[i].options.impersonate = imp.clone();
    let url = m.jobs[i].url.clone();
    let mut argv = vec!["--color".to_string(), "never".to_string()];
    argv.extend(args::build_arguments(&m.jobs[i].options, &[url]));
    let support_list = support.iter().cloned().collect::<Vec<_>>().join(",");
    log(
        "info",
        &format!(
            "spawn job={} args={} impersonate={} support=[{support_list}]",
            short(job_id),
            argv.len(),
            imp.as_deref().unwrap_or("off")
        ),
    );
    let mut cmd = command(&bin);
    cmd.args(&argv).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if !cfg!(windows) {
        let path = std::env::var("PATH").unwrap_or_default();
        let mut parts = vec!["/opt/homebrew/bin".to_string(), "/usr/local/bin".to_string()];
        parts.extend(path.split(':').filter(|s| !s.is_empty()).map(str::to_string));
        cmd.env("PATH", parts.join(":"));
    }
    // yt-dlp is Python: unbuffered so early status lines stream immediately.
    cmd.env("PYTHONUNBUFFERED", "1");
    let child = match SharedChild::spawn(&mut cmd) {
        Ok(c) => Arc::new(c),
        Err(e) => {
            m.on_stderr(job_id, &format!("spawn error: {e}"));
            m.on_exit(job_id, -1);
            return;
        }
    };
    let (stdout, stderr) = (child.take_stdout(), child.take_stderr());
    m.runs.insert(job_id.to_string(), Run { child: child.clone(), last_stderr: String::new(), killed: false });
    drop(m);

    let core = core.clone();
    let id = job_id.to_string();
    std::thread::spawn(move || {
        let (c1, i1) = (core.clone(), id.clone());
        let out_t = std::thread::spawn(move || {
            if let Some(s) = stdout {
                read_lines(s, |l| c1.lock().on_stdout(&i1, &l));
            }
        });
        let (c2, i2) = (core.clone(), id.clone());
        let err_t = std::thread::spawn(move || {
            if let Some(s) = stderr {
                read_lines(s, |l| c2.lock().on_stderr(&i2, &l));
            }
        });
        let code = match child.wait() {
            Ok(st) => st.code().unwrap_or(-1),
            Err(e) => {
                core.lock().on_stderr(&id, &format!("spawn error: {e}"));
                -1
            }
        };
        // Node delivers every line before 'close'; so do we.
        let _ = out_t.join();
        let _ = err_t.join();
        core.lock().on_exit(&id, code);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_paths() -> Paths {
        let base = std::env::temp_dir().join(format!("airfetch-test-{}", uuid()));
        Paths { user_data: base.join("data"), downloads: base.join("Downloads") }
    }

    fn core_with(paths: Paths) -> Shared {
        let core = Core::new(paths);
        {
            let mut m = core.lock();
            m.spawn_jobs = false;
            m.ytdlp_path = Some(PathBuf::from("/bin/yt-dlp"));
        }
        core
    }

    #[test]
    fn fresh_launch_migrates_legacy_history_into_default_project() {
        let paths = temp_paths();
        fs::create_dir_all(&paths.user_data).unwrap();
        fs::write(paths.user_data.join("history.json"), r#"[{"id":"h1","url":"u","status":"finished"}]"#).unwrap();
        fs::write(paths.prefs(), r#"{"defaults":{"outputDirectory":"/custom/out","mode":"audio"}}"#).unwrap();
        let core = core_with(paths.clone());
        let m = core.lock();
        assert_eq!(m.prefs.projects.len(), 1);
        let p = &m.prefs.projects[0];
        assert_eq!(p.name, "Default");
        assert_eq!(p.output_directory, "/custom/out");
        assert_eq!(p.history[0].id, "h1");
        assert_eq!(m.prefs.active_project_id.as_deref(), Some(p.id.as_str()));
        assert!(!paths.user_data.join("history.json").exists());
        assert_eq!(m.prefs.defaults.output_directory, None);
        assert_eq!(m.prefs.defaults.mode, "audio");
        let saved: Value = serde_json::from_str(&fs::read_to_string(paths.prefs()).unwrap()).unwrap();
        assert_eq!(saved["projects"][0]["name"], "Default");
    }

    #[test]
    fn no_prefs_uses_download_root() {
        let paths = temp_paths();
        let core = core_with(paths.clone());
        let m = core.lock();
        assert_eq!(m.prefs.projects[0].output_directory, paths.download_root().to_string_lossy());
        assert!(paths.download_root().exists());
        assert_eq!(m.prefs.cookies_browser, "safari");
    }

    #[test]
    fn malformed_projects_are_normalized_and_healed() {
        let paths = temp_paths();
        fs::create_dir_all(&paths.user_data).unwrap();
        fs::write(
            paths.prefs(),
            r#"{"projects":[null,{"name":"  a/b\\c  "},{"id":"x","name":"","history":"bad"}],"activeProjectId":"gone"}"#,
        )
        .unwrap();
        let core = core_with(paths.clone());
        let m = core.lock();
        assert_eq!(m.prefs.projects.len(), 2);
        assert_eq!(m.prefs.projects[0].name, "abc");
        assert!(!m.prefs.projects[0].id.is_empty());
        assert_eq!(m.prefs.projects[1].name, "Untitled");
        assert_eq!(m.prefs.active_project_id.as_deref(), Some(m.prefs.projects[0].id.as_str()));
    }

    #[test]
    fn jobs_and_history_stay_scoped_to_their_project() {
        let core = core_with(temp_paths());
        let mut m = core.lock();
        let first = m.prefs.projects[0].id.clone();
        let a = m.start("https://example.com/watch/a").unwrap();
        let second = m.create_project("Second");
        assert_eq!(m.prefs.active_project_id.as_deref(), Some(second.as_str()));
        let b = m.start("https://example.com/b").unwrap();
        assert_eq!(m.jobs.iter().find(|j| j.id == a).unwrap().project_id.as_deref(), Some(first.as_str()));
        // The first job finishes while the second project is active.
        m.on_stdout(&a, "[AFFILE]id\x1f/tmp/a.mp4");
        m.on_exit(&a, 0);
        let p1 = m.prefs.projects.iter().find(|p| p.id == first).unwrap();
        assert_eq!(p1.history[0].id, a);
        assert_eq!(p1.history[0].file_path.as_deref(), Some("/tmp/a.mp4"));
        assert!(m.active_project().unwrap().history.is_empty());
        assert!(m.jobs.iter().any(|j| j.id == b));
        assert_eq!(m.prefs.projects[1].output_directory, m.paths.download_root().join("Second").to_string_lossy());
    }

    #[test]
    fn project_rename_sanitizes_and_delete_guards_live_downloads() {
        let core = core_with(temp_paths());
        let mut m = core.lock();
        let only = m.prefs.projects[0].id.clone();
        assert!(!m.delete_project(&only), "the last project can't go");
        let p2 = m.create_project("Two");
        assert!(m.rename_project(&p2, "  new/name\\  "));
        assert_eq!(m.prefs.projects[1].name, "newname");
        assert!(!m.rename_project(&p2, " / "));
        let job = m.start("https://x.test/v").unwrap();
        assert!(!m.delete_project(&p2), "live downloads block delete");
        m.cancel(&job);
        assert!(m.delete_project(&p2));
        assert_eq!(m.prefs.active_project_id.as_deref(), Some(only.as_str()));
    }

    #[test]
    fn queue_respects_cap_and_promotes_oldest_first() {
        let core = core_with(temp_paths());
        let mut m = core.lock();
        m.prefs.max_concurrent_downloads = Value::from(1);
        let a = m.start("https://x.test/a").unwrap();
        let b = m.start("https://x.test/b").unwrap();
        let c = m.start("https://x.test/c").unwrap();
        let status = |m: &Manager, id: &str| m.jobs.iter().find(|j| j.id == id).unwrap().status;
        assert_eq!(status(&m, &a), Status::Running);
        assert_eq!(status(&m, &b), Status::Queued);
        assert_eq!(m.jobs.iter().find(|j| j.id == b).unwrap().last_log, "Queued");
        m.pause(&a);
        assert_eq!(status(&m, &b), Status::Running, "pause frees a slot");
        assert_eq!(status(&m, &c), Status::Queued);
        m.resume(&a);
        assert_eq!(status(&m, &a), Status::Queued, "resume re-queues at the cap");
        m.on_exit(&b, 1);
        // FIFO by original position: `a` was queued before `c`.
        assert_eq!(status(&m, &a), Status::Running, "oldest queued job goes next");
        assert_eq!(status(&m, &c), Status::Queued);
        let failed = &m.active_project().unwrap().history[0];
        assert_eq!(failed.status, "failed");
        assert_eq!(failed.error_message.as_deref(), Some("Downloader Engine exited with code 1"));
    }

    #[test]
    fn progress_meta_and_playlist_parsing() {
        let core = core_with(temp_paths());
        let mut m = core.lock();
        let id = m.start("https://www.youtube.com/playlist?list=1").unwrap();
        assert_eq!(m.jobs[0].title, "www.youtube.com – playlist");
        m.on_stdout(&id, "[AFMETA]vid1\x1fFirst\x1f60\x1fUp\x1fhttps://t/1.jpg\x1fhttps://w\x1f1\x1f3");
        m.on_stdout(&id, "  [AFPROG]downloading\x1f 42.5%\x1f00:10\x1f1MiB/s\x1f1MiB\x1f2MiB\x1fvid1\x1fFirst  ");
        let j = &m.jobs[0];
        assert_eq!((j.percent, j.eta.as_str(), j.is_playlist, j.playlist_index, j.playlist_count), (42.5, "00:10", true, 1, 3));
        assert_eq!(j.thumbnail_url.as_deref(), Some("https://t/1.jpg"));
        m.on_stdout(&id, "[AFPROG]finished\x1f100%\x1f\x1f\x1f2MiB\x1f2MiB\x1fvid1\x1fNA");
        assert_eq!(m.jobs[0].status, Status::Merging);
        assert_eq!(m.jobs[0].speed, "—");
        m.on_stdout(&id, "[AFFILE]vid1\x1f/out/First [vid1].mp4");
        m.on_stdout(&id, "[AFMETA]vid2\x1fSecond\x1fNA\x1fNA\x1fNA\x1fNA\x1f2\x1f3");
        let hist = &m.active_project().unwrap().history;
        assert_eq!(hist[0].title, "First");
        assert_eq!(hist[0].file_path.as_deref(), Some("/out/First [vid1].mp4"));
        assert_eq!(m.jobs[0].completed_entries.len(), 1);
        assert_eq!((m.jobs[0].title.as_str(), m.jobs[0].percent), ("Second", 0.0));
        assert_eq!(m.jobs[0].file_path, None);
        m.on_stdout(&id, "[download] Destination: x");
        assert_eq!(m.jobs[0].last_log, "[download] Destination: x");
    }

    #[test]
    fn stderr_noise_branding_and_dedupe() {
        let core = core_with(temp_paths());
        let mut m = core.lock();
        let id = m.start("https://x.test/v").unwrap();
        m.on_stderr(&id, "WARNING: failed to decrypt cookie (AES-CBC)");
        assert_eq!(m.jobs[0].last_log, "");
        assert_eq!(m.jobs[0].log_lines.len(), 1);
        m.on_stderr(
            &id,
            "ERROR: Unsupported URL: x; please report this issue on  https://github.com/yt-dlp/yt-dlp/issues?q= , filling out the template. Confirm you are on the latest version using  yt-dlp -U",
        );
        assert_eq!(m.jobs[0].error_message.as_deref(), Some("ERROR: Unsupported URL: x"));
        m.on_stderr(&id, "yt-dlp-ish yt-dlp says hi");
        assert_eq!(m.jobs[0].last_log, "the engine-ish the engine says hi");
    }

    /// Real yt-dlp, real network: `cargo test real_download -- --ignored`.
    /// Uses `AIRFETCH_E2E_YTDLP` or whichever yt-dlp `locate` finds.
    #[test]
    #[ignore = "network + yt-dlp"]
    fn real_download_end_to_end() {
        let paths = temp_paths();
        let core = Core::new(paths.clone());
        let bin = std::env::var_os("AIRFETCH_E2E_YTDLP")
            .map(PathBuf::from)
            .or_else(|| ytdlp::locate(&super::super::default_user_data()))
            .expect("a yt-dlp binary");
        let id = {
            let mut m = core.lock();
            m.ytdlp_path = Some(bin);
            m.prefs.cookies_browser = "none".into();
            m.prefs.notify_on_complete = false;
            m.start("https://www.w3schools.com/html/mov_bbb.mp4").unwrap()
        };
        let mut saw_progress = false;
        for _ in 0..600 {
            std::thread::sleep(Duration::from_millis(100));
            let m = core.lock();
            if let Some(j) = m.jobs.iter().find(|j| j.id == id) {
                saw_progress |= j.percent > 0.0;
                continue;
            }
            let h = m.active_project().unwrap().history[0].clone();
            assert_eq!(h.status, "finished", "log: {:?}", h.console_log);
            let file = h.file_path.clone().expect("after_move path");
            assert!(Path::new(&file).exists(), "{file}");
            assert!(h.file_size_bytes.unwrap_or(0) > 100_000);
            assert!(saw_progress || h.file_size_bytes.is_some());
            let saved = fs::read_to_string(paths.prefs()).unwrap();
            assert!(saved.contains(&file.replace('\\', "\\\\")));
            return;
        }
        panic!("download did not finish in 60 s");
    }

    #[test]
    fn helpers_match_js() {
        assert_eq!(parse_percent(" 12.5%"), 12.5);
        assert_eq!(parse_percent("N/A"), 0.0);
        assert_eq!(parse_percent("1e2%"), 100.0);
        assert_eq!(js_parse_int(" 3.9"), Some(3));
        assert_eq!(js_parse_int("NA"), None);
        assert_eq!(default_title("not a url"), "not a url");
        assert_eq!(default_title("https://example.com:8080/"), "example.com:8080");
        assert_eq!(sanitize_project_name(&"x".repeat(80)).len(), 60);
        assert_eq!(js_num(42.0), "42");
        assert_eq!(js_num(42.5), "42.5");
    }

    #[test]
    fn non_zero_exit_recovers_file_on_disk() {
        let paths = temp_paths();
        let core = core_with(paths.clone());
        let mut m = core.lock();
        let dir = m.prefs.projects[0].output_directory.clone();
        fs::write(Path::new(&dir).join("Title [abc].mp4"), b"data").unwrap();
        fs::write(Path::new(&dir).join("Title [abc].webp"), b"img").unwrap();
        let id = m.start("https://x.test/v").unwrap();
        m.on_stdout(&id, "[AFMETA]abc\x1fTitle\x1fNA\x1fNA\x1fNA\x1fNA\x1fNA\x1fNA");
        m.on_exit(&id, 1);
        let h = &m.active_project().unwrap().history[0];
        assert_eq!(h.status, "finished");
        assert!(h.file_path.as_deref().unwrap().ends_with("Title [abc].mp4"));
        assert_eq!(h.file_size_bytes, Some(4));
    }
}

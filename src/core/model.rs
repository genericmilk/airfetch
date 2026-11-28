//! Data shapes persisted in `prefs.json` and held by the manager.
//!
//! Field names and key order match the Electron build's JSON exactly so an
//! existing install's prefs/history load unchanged (see DECISIONS ADR-003).
//! Unknown keys are kept in `extra` maps and written back untouched.

use std::collections::VecDeque;
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// Deserialize a field, falling back to `T::default()` when the stored value
/// has the wrong type. The Electron build spread raw JSON into its state, so a
/// hand-edited prefs.json never failed to load as a whole.
pub(crate) fn lenient<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let v = Value::deserialize(d)?;
    Ok(serde_json::from_value(v).unwrap_or_default())
}

/// Strings also accept numbers/bools (e.g. `"ageLimit": 18` written by hand).
fn lenient_string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => s,
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    })
}

fn lenient_opt_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => Some(s),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

/// Per-download options (`prefs.defaults` and each job's `options`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Options {
    #[serde(deserialize_with = "lenient_string")]
    pub mode: String,
    #[serde(rename = "videoContainer", deserialize_with = "lenient_string")]
    pub video_container: String,
    #[serde(rename = "videoQuality", deserialize_with = "lenient_string")]
    pub video_quality: String,
    #[serde(rename = "audioFormat", deserialize_with = "lenient_string")]
    pub audio_format: String,
    #[serde(rename = "audioQuality", deserialize_with = "lenient")]
    pub audio_quality: i64,
    /// Legacy global folder. Read once for the projects migration, then the
    /// folder lives on the project. Jobs carry their project's folder here.
    #[serde(rename = "outputDirectory", deserialize_with = "lenient_opt_string", skip_serializing_if = "Option::is_none")]
    pub output_directory: Option<String>,
    #[serde(rename = "outputTemplate", deserialize_with = "lenient_string")]
    pub output_template: String,
    #[serde(rename = "restrictFilenames", deserialize_with = "lenient")]
    pub restrict_filenames: bool,
    #[serde(rename = "writeSubtitles", deserialize_with = "lenient")]
    pub write_subtitles: bool,
    #[serde(rename = "autoSubtitles", deserialize_with = "lenient")]
    pub auto_subtitles: bool,
    #[serde(rename = "embedSubtitles", deserialize_with = "lenient")]
    pub embed_subtitles: bool,
    #[serde(rename = "subtitleLanguages", deserialize_with = "lenient_string")]
    pub subtitle_languages: String,
    #[serde(rename = "embedThumbnail", deserialize_with = "lenient")]
    pub embed_thumbnail: bool,
    #[serde(rename = "embedMetadata", deserialize_with = "lenient")]
    pub embed_metadata: bool,
    #[serde(rename = "embedChapters", deserialize_with = "lenient")]
    pub embed_chapters: bool,
    #[serde(rename = "sponsorBlockRemove", deserialize_with = "lenient")]
    pub sponsor_block_remove: bool,
    #[serde(rename = "recodeFormat", deserialize_with = "lenient_string")]
    pub recode_format: String,
    #[serde(rename = "splitByChapters", deserialize_with = "lenient")]
    pub split_by_chapters: bool,
    #[serde(rename = "writeThumbnail", deserialize_with = "lenient")]
    pub write_thumbnail: bool,
    #[serde(rename = "writeDescription", deserialize_with = "lenient")]
    pub write_description: bool,
    #[serde(rename = "writeInfoJSON", deserialize_with = "lenient")]
    pub write_info_json: bool,
    #[serde(rename = "cookiesFromBrowser", deserialize_with = "lenient_string")]
    pub cookies_from_browser: String,
    #[serde(rename = "cookiesBrowserProfile", deserialize_with = "lenient_string")]
    pub cookies_browser_profile: String,
    #[serde(rename = "cookiesFile", deserialize_with = "lenient_opt_string")]
    pub cookies_file: Option<String>,
    #[serde(rename = "downloadPlaylist", deserialize_with = "lenient")]
    pub download_playlist: bool,
    #[serde(rename = "playlistItems", deserialize_with = "lenient_string")]
    pub playlist_items: String,
    #[serde(rename = "concurrentFragments", deserialize_with = "lenient")]
    pub concurrent_fragments: i64,
    #[serde(rename = "rateLimit", deserialize_with = "lenient_string")]
    pub rate_limit: String,
    #[serde(deserialize_with = "lenient")]
    pub retries: i64,
    #[serde(deserialize_with = "lenient_string")]
    pub proxy: String,
    #[serde(rename = "limitStart", deserialize_with = "lenient_string")]
    pub limit_start: String,
    #[serde(rename = "limitEnd", deserialize_with = "lenient_string")]
    pub limit_end: String,
    #[serde(rename = "minFilesize", deserialize_with = "lenient_string")]
    pub min_filesize: String,
    #[serde(rename = "maxFilesize", deserialize_with = "lenient_string")]
    pub max_filesize: String,
    #[serde(rename = "dateBefore", deserialize_with = "lenient_string")]
    pub date_before: String,
    #[serde(rename = "dateAfter", deserialize_with = "lenient_string")]
    pub date_after: String,
    #[serde(rename = "ageLimit", deserialize_with = "lenient_string")]
    pub age_limit: String,
    #[serde(rename = "customFormat", deserialize_with = "lenient_string")]
    pub custom_format: String,
    #[serde(rename = "customArgs", deserialize_with = "lenient_string")]
    pub custom_args: String,

    #[serde(flatten)]
    pub extra: Map<String, Value>,

    // Launch-time fields (the `_`-prefixed keys in the Electron build). Never
    // persisted; they live on a job's options for the life of the job.
    #[serde(skip)]
    pub impersonate: Option<String>,
    #[serde(skip)]
    pub arc_cookies_file: Option<String>,
    #[serde(skip)]
    pub dia_cookies_file: Option<String>,
    #[serde(skip)]
    pub skip_browser_cookies: bool,
    /// The user-added browser behind a `custom:…` cookies choice.
    #[serde(skip)]
    pub custom_browser: Option<CustomBrowser>,
}

impl Options {
    /// `DEFAULT_OPTIONS()` from the Electron build.
    pub fn defaults(download_root: &str) -> Self {
        Self {
            mode: "video".into(),
            video_container: "mp4".into(),
            video_quality: "best".into(),
            audio_format: "mp3".into(),
            audio_quality: 0,
            output_directory: Some(download_root.to_string()),
            output_template: "%(title)s [%(id)s].%(ext)s".into(),
            restrict_filenames: false,
            write_subtitles: false,
            auto_subtitles: false,
            embed_subtitles: false,
            subtitle_languages: "en".into(),
            embed_thumbnail: true,
            embed_metadata: true,
            embed_chapters: false,
            sponsor_block_remove: false,
            recode_format: "none".into(),
            split_by_chapters: false,
            write_thumbnail: false,
            write_description: false,
            write_info_json: false,
            cookies_from_browser: "none".into(),
            cookies_browser_profile: String::new(),
            cookies_file: None,
            download_playlist: false,
            playlist_items: String::new(),
            concurrent_fragments: 4,
            rate_limit: String::new(),
            retries: 10,
            proxy: String::new(),
            limit_start: String::new(),
            limit_end: String::new(),
            min_filesize: String::new(),
            max_filesize: String::new(),
            date_before: String::new(),
            date_after: String::new(),
            age_limit: String::new(),
            custom_format: String::new(),
            custom_args: String::new(),
            extra: Map::new(),
            impersonate: None,
            arc_cookies_file: None,
            dia_cookies_file: None,
            custom_browser: None,
            skip_browser_cookies: false,
        }
    }
}

impl Default for Options {
    /// Missing keys in stored JSON take the stock defaults (the Electron build
    /// merged stored defaults over `DEFAULT_OPTIONS()`). The output directory
    /// is filled in by the manager, which knows the download root.
    fn default() -> Self {
        let mut o = Self::defaults("");
        o.output_directory = None;
        o
    }
}

/// One finished/failed/cancelled download in a project's history.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct HistoryItem {
    #[serde(deserialize_with = "lenient_string")]
    pub id: String,
    #[serde(deserialize_with = "lenient_string")]
    pub url: String,
    #[serde(deserialize_with = "lenient_string")]
    pub title: String,
    #[serde(deserialize_with = "lenient_string")]
    pub uploader: String,
    #[serde(rename = "videoID", deserialize_with = "lenient_string")]
    pub video_id: String,
    #[serde(rename = "thumbnailURL", deserialize_with = "lenient_opt_string")]
    pub thumbnail_url: Option<String>,
    #[serde(rename = "filePath", deserialize_with = "lenient_opt_string")]
    pub file_path: Option<String>,
    #[serde(rename = "completedAt", deserialize_with = "lenient_string")]
    pub completed_at: String,
    #[serde(deserialize_with = "lenient_string")]
    pub mode: String,
    #[serde(deserialize_with = "lenient_string")]
    pub status: String,
    #[serde(rename = "errorMessage", deserialize_with = "lenient_opt_string")]
    pub error_message: Option<String>,
    #[serde(rename = "consoleLog", deserialize_with = "lenient_opt_string", skip_serializing_if = "Option::is_none")]
    pub console_log: Option<String>,
    #[serde(rename = "fileSizeBytes", deserialize_with = "lenient")]
    pub file_size_bytes: Option<u64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Project {
    pub id: String,
    pub name: String,
    #[serde(rename = "outputDirectory")]
    pub output_directory: String,
    pub history: Vec<Arc<HistoryItem>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Prefs {
    /// Show technical settings (formats, network, custom arguments).
    #[serde(rename = "advancedOptions", deserialize_with = "lenient")]
    pub advanced_options: bool,
    #[serde(rename = "cookiesBrowser", deserialize_with = "lenient_string")]
    pub cookies_browser: String,
    #[serde(rename = "cookiesProfile", deserialize_with = "lenient_string")]
    pub cookies_profile: String,
    #[serde(rename = "onboardingCompleted", deserialize_with = "lenient")]
    pub onboarding_completed: bool,
    #[serde(rename = "notifyOnComplete", deserialize_with = "lenient")]
    pub notify_on_complete: bool,
    /// Kept as raw JSON: the Electron build accepted any finite positive
    /// number here and wrote back whatever was stored.
    #[serde(rename = "maxConcurrentDownloads")]
    pub max_concurrent_downloads: Value,
    pub defaults: Options,
    #[serde(deserialize_with = "lenient")]
    pub projects: Vec<Project>,
    #[serde(rename = "activeProjectId", deserialize_with = "lenient_opt_string")]
    pub active_project_id: Option<String>,
    /// Browsers the user linked themselves (e.g. a Chromium fork Airfetch
    /// doesn't know by name). Selected via `cookiesBrowser = "custom:<id>"`.
    #[serde(rename = "customBrowsers", deserialize_with = "lenient")]
    pub custom_browsers: Vec<CustomBrowser>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Prefs {
    /// `DEFAULT_PREFS()` minus the download root (filled by the manager).
    fn default() -> Self {
        Self {
            advanced_options: false,
            cookies_browser: "safari".into(),
            cookies_profile: String::new(),
            onboarding_completed: false,
            notify_on_complete: true,
            max_concurrent_downloads: Value::from(4),
            defaults: Options::default(),
            projects: Vec::new(),
            active_project_id: None,
            custom_browsers: Vec::new(),
            extra: Map::new(),
        }
    }
}

/// Engine family of a user-added browser: decides how cookies are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BrowserEngine {
    #[default]
    Chromium,
    Firefox,
}

/// A browser the user pointed Airfetch at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CustomBrowser {
    /// `custom:<slug>`, the value stored in `cookiesBrowser`.
    pub id: String,
    pub name: String,
    #[serde(rename = "appPath")]
    pub app_path: String,
    pub engine: BrowserEngine,
    /// Chromium "User Data" folder or Firefox profiles root.
    #[serde(rename = "dataDir")]
    pub data_dir: String,
    /// macOS Keychain entry holding the cookie key (Chromium on macOS).
    #[serde(rename = "keychainService")]
    pub keychain_service: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    Queued,
    Running,
    Merging,
    Paused,
    Finished,
    Failed,
    Cancelled,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Queued => "queued",
            Status::Running => "running",
            Status::Merging => "merging",
            Status::Paused => "paused",
            Status::Finished => "finished",
            Status::Failed => "failed",
            Status::Cancelled => "cancelled",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Status::Finished | Status::Failed | Status::Cancelled)
    }
}

/// `isTerminal` for history rows, whose status is stored as a string.
pub fn is_terminal_str(s: &str) -> bool {
    matches!(s, "finished" | "failed" | "cancelled")
}

/// A live (or just-finished, not yet filed) download.
#[derive(Debug, Clone)]
pub struct Job {
    pub id: String,
    pub project_id: Option<String>,
    pub url: String,
    pub options: Options,
    pub status: Status,
    /// Ordering stamp: bumped on creation and on every real status change so
    /// the most recently changed job floats to the top.
    pub seq: u64,
    pub percent: f64,
    pub eta: String,
    pub speed: String,
    pub downloaded: String,
    pub total: String,
    pub title: String,
    pub video_id: String,
    pub uploader: String,
    pub thumbnail_url: Option<String>,
    pub file_path: Option<String>,
    pub finished_at: Option<String>,
    pub last_log: String,
    pub log_lines: VecDeque<String>,
    pub error_message: Option<String>,
    pub is_playlist: bool,
    pub playlist_index: i64,
    pub playlist_count: i64,
    pub completed_entries: Vec<Arc<HistoryItem>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpgradeStatus {
    Idle,
    Running,
    Success,
    Failed,
}

#[derive(Debug, Clone)]
pub struct UpgradeState {
    pub status: UpgradeStatus,
    pub progress: f64,
    pub output: String,
}

impl Default for UpgradeState {
    fn default() -> Self {
        Self { status: UpgradeStatus::Idle, progress: 0.0, output: String::new() }
    }
}

/// Result of "Check for updates" on the download engine.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum EngineCheck {
    #[default]
    Idle,
    Checking,
    UpToDate(String),
    /// A newer version was found and is being installed (see `UpgradeState`).
    Updating(String),
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppUpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Downloading,
    Downloaded,
    Error,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateProgress {
    pub percent: f64,
}

#[derive(Debug, Clone)]
pub struct AppUpdate {
    pub status: AppUpdateStatus,
    pub current_version: String,
    pub latest_version: String,
    pub release_notes: String,
    pub published_at: String,
    pub error: String,
    pub checked_at: String,
    pub dismissed: bool,
    pub progress: UpdateProgress,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_round_trip_keeps_unknown_keys_and_names() {
        let raw = r#"{"cookiesBrowser":"arc","futureKey":{"a":1},
            "defaults":{"mode":"audio","writeInfoJSON":true,"ageLimit":18,"bogus":"x"},
            "projects":[{"id":"p","name":"P","outputDirectory":"/d","history":[
              {"id":"h","videoID":"v","thumbnailURL":null,"fileSizeBytes":12,"extraField":true}]}],
            "activeProjectId":"p","maxConcurrentDownloads":2}"#;
        let p: Prefs = serde_json::from_str(raw).unwrap();
        assert_eq!(p.cookies_browser, "arc");
        assert!(p.notify_on_complete, "missing keys take DEFAULT_PREFS values");
        assert_eq!(p.defaults.mode, "audio");
        assert!(p.defaults.write_info_json);
        assert_eq!(p.defaults.age_limit, "18");
        assert_eq!(p.defaults.video_container, "mp4");
        assert_eq!(p.projects[0].history[0].video_id, "v");
        let out = serde_json::to_value(&p).unwrap();
        assert_eq!(out["futureKey"]["a"], 1);
        assert_eq!(out["defaults"]["bogus"], "x");
        assert_eq!(out["defaults"]["writeInfoJSON"], true);
        assert_eq!(out["maxConcurrentDownloads"], 2);
        assert_eq!(out["projects"][0]["history"][0]["extraField"], true);
        assert!(out["projects"][0]["history"][0].get("consoleLog").is_none());
    }

    #[test]
    fn wrong_types_fall_back_instead_of_failing() {
        let p: Prefs = serde_json::from_str(r#"{"onboardingCompleted":"yes","projects":"nope"}"#).unwrap();
        assert!(!p.onboarding_completed);
        assert!(p.projects.is_empty());
    }
}

//! A snapshot of manager state for one frame of UI (the Electron build's
//! `Manager.snapshot()`), rebuilt only when the manager's revision moves.

use std::sync::Arc;

use crate::core::manager::Manager;
use crate::core::model::{AppUpdate, EngineCheck, HistoryItem, Prefs, Status, UpgradeState};

#[derive(Clone)]
pub struct JobView {
    pub id: String,
    pub status: Status,
    pub seq: u64,
    pub percent: f64,
    pub eta: String,
    pub speed: String,
    pub title: String,
    pub url: String,
    pub thumbnail_url: Option<String>,
    pub last_log: String,
    pub error_message: Option<String>,
    pub is_playlist: bool,
    pub playlist_index: i64,
    pub playlist_count: i64,
    pub mode: String,
}

#[derive(Clone)]
pub struct ProjectView {
    pub id: String,
    pub name: String,
    pub output_directory: String,
    pub job_count: usize,
    pub history_count: usize,
}

#[derive(Clone)]
pub struct View {
    pub revision: u64,
    pub jobs: Vec<JobView>,
    pub history: Vec<Arc<HistoryItem>>,
    pub projects: Vec<ProjectView>,
    pub active_project_id: Option<String>,
    /// Prefs without `projects` (their history rides in `history`).
    pub prefs: Prefs,
    pub ytdlp_path: Option<String>,
    pub ytdlp_version: String,
    pub ytdlp_managed_installed: bool,
    pub launch_error: Option<String>,
    pub upgrade: UpgradeState,
    pub engine_check: EngineCheck,
    pub app_update: AppUpdate,
}

impl View {
    pub fn build(m: &Manager) -> Self {
        let active = m.active_project();
        let active_id = active.map(|p| p.id.clone());
        let jobs = m
            .jobs
            .iter()
            .filter(|j| j.project_id == active_id)
            .map(|j| JobView {
                id: j.id.clone(),
                status: j.status,
                seq: j.seq,
                percent: j.percent,
                eta: j.eta.clone(),
                speed: j.speed.clone(),
                title: j.title.clone(),
                url: j.url.clone(),
                thumbnail_url: j.thumbnail_url.clone(),
                last_log: j.last_log.clone(),
                error_message: j.error_message.clone(),
                is_playlist: j.is_playlist,
                playlist_index: j.playlist_index,
                playlist_count: j.playlist_count,
                mode: j.options.mode.clone(),
            })
            .collect();
        let projects = m
            .prefs
            .projects
            .iter()
            .map(|p| ProjectView {
                id: p.id.clone(),
                name: p.name.clone(),
                output_directory: p.output_directory.clone(),
                job_count: m.jobs.iter().filter(|j| j.project_id.as_ref() == Some(&p.id) && !j.status.is_terminal()).count(),
                history_count: p.history.len(),
            })
            .collect();
        let mut prefs = m.prefs.clone();
        prefs.projects.clear();
        View {
            revision: m.revision,
            jobs,
            history: active.map(|p| p.history.clone()).unwrap_or_default(),
            projects,
            active_project_id: active_id,
            prefs,
            ytdlp_path: m.ytdlp_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            ytdlp_version: m.ytdlp_version.clone(),
            ytdlp_managed_installed: m.ytdlp_managed_installed(),
            launch_error: m.launch_error.clone(),
            upgrade: m.upgrade_state.clone(),
            engine_check: m.engine_check.clone(),
            app_update: m.app_update.clone(),
        }
    }

    pub fn mode(&self) -> &str {
        &self.prefs.defaults.mode
    }

    /// Live jobs in the current A/V mode, most recently changed first.
    pub fn active_jobs(&self) -> Vec<&JobView> {
        let mode = self.mode();
        let mut v: Vec<&JobView> =
            self.jobs.iter().filter(|j| !j.status.is_terminal() && (mode.is_empty() || j.mode == mode)).collect();
        v.sort_by_key(|j| std::cmp::Reverse(j.seq));
        v
    }

    /// History in the current mode, filtered by the search box.
    pub fn filtered_history(&self, search: &str) -> Vec<Arc<HistoryItem>> {
        let mode = self.mode();
        let q = search.trim().to_lowercase();
        self.history
            .iter()
            .filter(|i| mode.is_empty() || i.mode == mode)
            .filter(|i| {
                q.is_empty()
                    || i.title.to_lowercase().contains(&q)
                    || i.uploader.to_lowercase().contains(&q)
                    || i.url.to_lowercase().contains(&q)
            })
            .cloned()
            .collect()
    }

    pub fn active_project(&self) -> Option<&ProjectView> {
        self.projects.iter().find(|p| Some(&p.id) == self.active_project_id.as_ref()).or(self.projects.first())
    }
}

//! Admin API of the built-in update. Nothing here runs by itself: GitHub is asked only when
//! the operator clicks "检查更新" or confirms "更新并重启".
//!
//! - `GET /admin/api/update/check`: the running version, the latest one, release link and notes
//! - `POST /admin/api/update/apply`: download, check the SHA-256, swap the program file, then
//!   restart. The reply is sent first; the restart follows a moment later. Every failure is a
//!   Chinese message and leaves the original program in place.

use std::time::Duration;

use axum::extract::State;
use axum::Json;
use serde::Serialize;

use crate::admin::handlers::{AppState, Authed};
use crate::admin::AdminError;
use crate::update::{self, Pending, UpdateError, Updater};

/// How much of the release notes is sent to the page
const NOTES_LIMIT_CHARS: usize = 800;
/// The pause between the reply and the restart, so the browser gets the answer first
const RESTART_DELAY: Duration = Duration::from_millis(1500);

fn update_error(err: UpdateError) -> AdminError {
    let message = err.to_string();
    match err {
        UpdateError::Disabled => AdminError::Forbidden(message),
        UpdateError::NoRelease
        | UpdateError::Network(_)
        | UpdateError::BadRelease(_)
        | UpdateError::ChecksumMissing(_)
        | UpdateError::ChecksumMismatch(_)
        | UpdateError::Archive(_) => AdminError::Upstream(message),
        UpdateError::UnsupportedPlatform
        | UpdateError::WindowsManualOnly
        | UpdateError::AssetMissing(_)
        | UpdateError::Busy
        | UpdateError::AlreadyLatest(_) => AdminError::Conflict(message),
        UpdateError::Install(_) => AdminError::Internal(message),
    }
}

/// The first part of the release notes, cut at a character boundary
fn summarize(notes: &str) -> String {
    let notes = notes.trim();
    if notes.chars().count() <= NOTES_LIMIT_CHARS {
        return notes.to_string();
    }
    let cut: String = notes.chars().take(NOTES_LIMIT_CHARS).collect();
    format!("{}…", cut.trim_end())
}

#[derive(Debug, Serialize)]
pub struct CheckResponse {
    pub current: String,
    /// `None` when the repository has no release yet
    pub latest: Option<String>,
    pub has_update: bool,
    /// A package for this platform exists, so "更新并重启" can work
    pub can_apply: bool,
    pub release_url: String,
    pub published_at: String,
    pub notes: String,
    /// Chinese one-liner for the page
    pub message: String,
}

fn check_response(updater: &Updater) -> Result<CheckResponse, UpdateError> {
    match updater.check() {
        Ok(report) => {
            let message = if !report.has_update {
                format!("已是最新版本 v{}", report.current)
            } else if !report.can_apply {
                // why this platform cannot update itself, e.g. "当前是 Windows，…"
                match &updater.asset {
                    Err(reason) => reason.to_string(),
                    Ok(name) => UpdateError::AssetMissing((*name).to_string()).to_string(),
                }
            } else {
                format!("发现新版本 v{}", report.release.version_text)
            };
            Ok(CheckResponse {
                current: report.current,
                latest: Some(report.release.version_text.clone()),
                has_update: report.has_update,
                can_apply: report.can_apply,
                release_url: report.release.html_url.clone(),
                published_at: report.release.published_at.clone(),
                notes: summarize(&report.release.notes),
                message,
            })
        }
        // not an error: the repository simply has nothing published yet
        Err(UpdateError::NoRelease) => Ok(CheckResponse {
            current: updater.current.clone(),
            latest: None,
            has_update: false,
            can_apply: false,
            release_url: String::new(),
            published_at: String::new(),
            notes: String::new(),
            message: "暂时没有可用版本".to_string(),
        }),
        Err(e) => Err(e),
    }
}

pub async fn check_update(
    _auth: Authed,
    State(state): State<AppState>,
) -> Result<Json<CheckResponse>, AdminError> {
    let updater = state.update.clone();
    // blocking HTTP: keep it off the async workers
    let result = tokio::task::spawn_blocking(move || check_response(&updater))
        .await
        .map_err(|_| AdminError::Internal("检查更新异常中断，请重试".to_string()))?;
    match result {
        Ok(response) => Ok(Json(response)),
        Err(e) => {
            tracing::warn!("检查更新失败：{}", e);
            Err(update_error(e))
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ApplyResponse {
    pub ok: bool,
    /// The version now installed
    pub version: String,
    /// The program restarts by itself a moment after this reply
    pub restarting: bool,
    pub message: String,
}

pub async fn apply_update(
    _auth: Authed,
    State(state): State<AppState>,
) -> Result<Json<ApplyResponse>, AdminError> {
    let updater = state.update.clone();
    let worker = updater.clone();
    let result = tokio::task::spawn_blocking(move || worker.update(false))
        .await
        .map_err(|_| AdminError::Internal("更新异常中断，请查看服务日志".to_string()))?;
    let pending = result.map_err(|e| {
        tracing::warn!("更新失败：{}", e);
        update_error(e)
    })?;

    let version = pending.version.clone();
    tracing::info!("已更新到 v{}，即将重启", version);
    let restarting = updater.restart;
    if restarting {
        schedule_restart(pending);
    }
    Ok(Json(ApplyResponse {
        ok: true,
        version,
        restarting,
        message: if restarting {
            "更新完成，正在重启，几秒后自动刷新".to_string()
        } else {
            "更新完成，请重启服务让新版本生效".to_string()
        },
    }))
}

/// Start the new program a moment later. If it cannot be started the old program is put back
/// and keeps running, so the service is never left without a working program.
fn schedule_restart(pending: Pending) {
    std::thread::spawn(move || {
        std::thread::sleep(RESTART_DELAY);
        match update::relaunch(&pending.exe) {
            // Windows: the new process is running and waits for the port; this one leaves.
            // (On Linux `relaunch` replaces the process and does not return on success.)
            Ok(()) => std::process::exit(0),
            Err(e) => {
                tracing::error!("{}；改回旧版本继续运行", e);
                if let Err(back) = pending.installed.rollback() {
                    tracing::error!("{}", back);
                }
            }
        }
    });
}

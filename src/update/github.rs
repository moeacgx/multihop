//! The real release source: the GitHub REST API over blocking `reqwest` with rustls, the same
//! stack the Cloudflare plugin uses (no new HTTP dependency). The only thing sent is a fixed
//! User-Agent, which GitHub requires; nothing about the operator or the installation.

use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;

use reqwest::blocking::Client;

use super::{Release, ReleaseSource, UpdateError, CURRENT_VERSION, LATEST_URL};

/// A release package is a few megabytes; anything near this size is not one
const MAX_DOWNLOAD_BYTES: u64 = 200 * 1024 * 1024;

pub struct GithubSource {
    http: OnceLock<Client>,
}

impl GithubSource {
    pub fn new() -> Self {
        Self {
            http: OnceLock::new(),
        }
    }

    fn client(&self) -> Result<&Client, UpdateError> {
        if let Some(client) = self.http.get() {
            return Ok(client);
        }
        let client = Client::builder()
            .timeout(Duration::from_secs(300))
            .connect_timeout(Duration::from_secs(15))
            .user_agent(format!("tiaotiaomao-updater/{}", CURRENT_VERSION))
            .build()
            .map_err(|_| UpdateError::Network("无法初始化网络组件".to_string()))?;
        Ok(self.http.get_or_init(|| client))
    }
}

impl Default for GithubSource {
    fn default() -> Self {
        Self::new()
    }
}

/// A request failure without the URL (it is harmless here, but a message stays short)
fn network_error(what: &str, err: &reqwest::Error) -> UpdateError {
    let reason = if err.is_timeout() {
        "连接超时"
    } else if err.is_connect() {
        "无法连接"
    } else {
        "请求失败"
    };
    UpdateError::Network(format!("{}：{}，请检查网络或稍后再试", what, reason))
}

fn status_error(status: u16, what: &str) -> UpdateError {
    if status == 403 || status == 429 {
        UpdateError::Network(format!(
            "{}失败：GitHub 拒绝了请求（HTTP {}），可能是访问太频繁，请稍后再试",
            what, status
        ))
    } else {
        UpdateError::Network(format!("{}失败：GitHub 返回 HTTP {}", what, status))
    }
}

impl ReleaseSource for GithubSource {
    fn latest(&self) -> Result<Release, UpdateError> {
        let response = self
            .client()?
            .get(LATEST_URL)
            .header("Accept", "application/vnd.github+json")
            .send()
            .map_err(|e| network_error("检查更新", &e))?;
        let status = response.status().as_u16();
        // a repository without a published release answers 404
        if status == 404 {
            return Err(UpdateError::NoRelease);
        }
        if !(200..300).contains(&status) {
            return Err(status_error(status, "检查更新"));
        }
        let text = response
            .text()
            .map_err(|e| network_error("读取版本信息", &e))?;
        Release::parse(&text)
    }

    fn download(&self, url: &str) -> Result<Vec<u8>, UpdateError> {
        if !url.starts_with("https://") {
            return Err(UpdateError::BadRelease(
                "安装包的下载地址不是 https，已拒绝".to_string(),
            ));
        }
        let response = self
            .client()?
            .get(url)
            .send()
            .map_err(|e| network_error("下载", &e))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(status_error(status, "下载"));
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_DOWNLOAD_BYTES)
        {
            return Err(UpdateError::BadRelease(
                "安装包大得不正常，已拒绝".to_string(),
            ));
        }
        let mut data = Vec::new();
        response
            .take(MAX_DOWNLOAD_BYTES + 1)
            .read_to_end(&mut data)
            .map_err(|_| UpdateError::Network("下载中断，请重试".to_string()))?;
        if data.len() as u64 > MAX_DOWNLOAD_BYTES {
            return Err(UpdateError::BadRelease(
                "安装包大得不正常，已拒绝".to_string(),
            ));
        }
        Ok(data)
    }
}

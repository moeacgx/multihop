//! Built-in update from GitHub Releases: ask for the latest release, pick the asset of this
//! platform, check its SHA-256 against `SHA256SUMS`, then swap the running program for it.
//!
//! The network is behind `ReleaseSource`, so tests feed local fake releases and local files and
//! never go online. Nothing here runs at start-up: the check happens only when the operator
//! runs `multihop update` or clicks "检查更新" in the admin. Messages are shown to the
//! operator, so they are Chinese.
//!
//! The download is checked and unpacked in memory first. The program file is touched only
//! after the whole download passed the check, so a bad download never changes anything on disk.

mod cli;
mod github;
mod install;
mod version;

#[cfg(test)]
pub mod testing;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Deserialize;
use sha2::{Digest, Sha256};

pub use cli::{ask_on_terminal, parse_args, run_update_command, version_line, Command, HELP_TEXT};
pub use github::GithubSource;
pub use install::{relaunch, Installed, Strategy};
pub use version::Version;

/// The repository releases are read from. The repository was renamed from `multihop` to
/// `tiaotiaomao`; GitHub redirects the old address, but the new one is written down here.
pub const LATEST_URL: &str = "https://api.github.com/repos/moeacgx/tiaotiaomao/releases/latest";
/// The version of this build, taken from `Cargo.toml`
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Name of the checksum file published with every release
pub const SUMS_NAME: &str = "SHA256SUMS";
/// Set to `1` to turn the built-in update off (no command, no admin entry). The old name
/// `MULTIHOP_UPDATE_DISABLE` is still read.
pub const ENV_DISABLE: &str = "TIAOTIAOMAO_UPDATE_DISABLE";

/// The only package that is published and the only platform that updates itself
pub const ASSET_LINUX: &str = "tiaotiaomao-linux-x86_64.tar.gz";
/// The same package under the pre-rename name. v1.0.0 and older look for exactly this name,
/// so every release keeps publishing it: an installed copy must still be able to update.
pub const ASSET_LINUX_LEGACY: &str = "multihop-linux-x86_64.tar.gz";

/// Every package name a release may carry, the current one first
pub fn asset_names() -> [&'static str; 2] {
    [ASSET_LINUX, ASSET_LINUX_LEGACY]
}

/// What can go wrong. The text is what the operator reads.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum UpdateError {
    #[error("内置更新已被禁用（环境变量 TIAOTIAOMAO_UPDATE_DISABLE=1）")]
    Disabled,
    #[error("暂时没有可用版本")]
    NoRelease,
    #[error("{0}")]
    Network(String),
    #[error("{0}")]
    BadRelease(String),
    #[error("暂不支持在当前平台自动更新，请手动下载")]
    UnsupportedPlatform,
    #[error("当前是 Windows，自动更新只支持 Linux，请手动下载替换")]
    WindowsManualOnly,
    #[error("这个版本没有提供适合当前平台的安装包（{0}），请手动下载")]
    AssetMissing(String),
    #[error(
        "这个版本缺少校验文件 SHA256SUMS 里对应的条目（{0}），为安全起见已中止，没有改动任何文件"
    )]
    ChecksumMissing(String),
    #[error("下载文件的 SHA-256 校验没有通过（{0}），已中止，没有改动任何文件")]
    ChecksumMismatch(String),
    #[error("{0}")]
    Archive(String),
    #[error("{0}")]
    Install(String),
    #[error("正在更新中，请稍候")]
    Busy,
    #[error("当前已是最新版本 v{0}，不需要更新")]
    AlreadyLatest(String),
}

/// Whether the built-in update is turned off. `1` and `true` turn it off.
pub fn disabled_by(value: Option<&str>) -> bool {
    matches!(
        value.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
        Some("1") | Some("true")
    )
}

pub fn disabled_from_env() -> bool {
    disabled_by(crate::env_compat::var(ENV_DISABLE).as_deref())
}

/// The asset of a platform. Only Linux (glibc) on x86_64 is published, so only it updates
/// itself. Looking for a new version works everywhere; Windows is told to replace the file by
/// hand.
pub fn asset_name_for(os: &str, arch: &str, env: &str) -> Result<&'static str, UpdateError> {
    match (os, arch, env) {
        ("linux", "x86_64", "gnu") => Ok(ASSET_LINUX),
        ("windows", _, _) => Err(UpdateError::WindowsManualOnly),
        _ => Err(UpdateError::UnsupportedPlatform),
    }
}

/// The asset of the platform this program was built for
pub fn current_asset_name() -> Result<&'static str, UpdateError> {
    let env = if cfg!(target_env = "gnu") {
        "gnu"
    } else if cfg!(target_env = "musl") {
        "musl"
    } else {
        "msvc"
    };
    asset_name_for(std::env::consts::OS, std::env::consts::ARCH, env)
}

#[derive(Debug, Clone)]
pub struct Asset {
    pub name: String,
    pub url: String,
}

/// The parts of a release this program needs
#[derive(Debug, Clone)]
pub struct Release {
    /// The tag without the `v`, e.g. `1.0.1`
    pub version_text: String,
    pub version: Version,
    pub notes: String,
    pub published_at: String,
    pub html_url: String,
    pub assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct RawAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<RawAsset>,
}

impl Release {
    /// Read the JSON of `GET /repos/{owner}/{repo}/releases/latest`
    pub fn parse(json: &str) -> Result<Release, UpdateError> {
        let raw: RawRelease = serde_json::from_str(json)
            .map_err(|_| UpdateError::BadRelease("GitHub 返回的版本信息无法解析".to_string()))?;
        let version = Version::parse(&raw.tag_name).ok_or_else(|| {
            UpdateError::BadRelease(format!("最新版本的标签「{}」不是版本号", raw.tag_name))
        })?;
        Ok(Release {
            version_text: raw
                .tag_name
                .trim()
                .trim_start_matches(['v', 'V'])
                .to_string(),
            version,
            notes: raw.body.unwrap_or_default(),
            published_at: raw.published_at.unwrap_or_default(),
            html_url: raw.html_url.unwrap_or_default(),
            assets: raw
                .assets
                .into_iter()
                .map(|a| Asset {
                    name: a.name,
                    url: a.browser_download_url,
                })
                .collect(),
        })
    }

    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
}

/// Where releases and files come from. The real one is GitHub; tests use a local fake.
pub trait ReleaseSource: Send + Sync {
    fn latest(&self) -> Result<Release, UpdateError>;
    fn download(&self, url: &str) -> Result<Vec<u8>, UpdateError>;
}

/// The expected checksum of `name` in the text of a `SHA256SUMS` file (`<hash>  <name>`)
pub fn expected_sha256(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        (file == name).then(|| hash.to_ascii_lowercase())
    })
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect()
}

/// Check the downloaded bytes against the checksum file
pub fn verify_sha256(data: &[u8], sums: &str, name: &str) -> Result<(), UpdateError> {
    let expected = expected_sha256(sums, name)
        .ok_or_else(|| UpdateError::ChecksumMissing(name.to_string()))?;
    if sha256_hex(data) == expected {
        Ok(())
    } else {
        Err(UpdateError::ChecksumMismatch(name.to_string()))
    }
}

/// The answer of "is there a newer version"
#[derive(Debug, Clone)]
pub struct CheckReport {
    pub current: String,
    pub release: Release,
    /// The latest version is higher than the running one
    pub has_update: bool,
    /// This platform has an asset in the release; false means a manual download is needed
    pub can_apply: bool,
}

/// What `install` left behind, and what to do with the running process afterwards
pub struct Pending {
    pub version: String,
    pub installed: Installed,
    /// The program file as it was before the swap (a running Windows exe is renamed, so the
    /// path has to be remembered here)
    pub exe: PathBuf,
}

/// The update logic with its surroundings: where releases come from, which file is replaced,
/// which asset fits this platform. The program builds one at start-up; tests build their own.
pub struct Updater {
    pub enabled: bool,
    pub current: String,
    pub source: Arc<dyn ReleaseSource>,
    /// `None` when `current_exe` could not be read
    pub exe: Option<PathBuf>,
    pub asset: Result<&'static str, UpdateError>,
    pub strategy: Strategy,
    /// Restart the process after a successful swap. Tests turn this off.
    pub restart: bool,
    busy: AtomicBool,
}

impl Updater {
    pub fn from_env() -> Updater {
        Updater {
            enabled: !disabled_from_env(),
            current: CURRENT_VERSION.to_string(),
            source: Arc::new(GithubSource::new()),
            exe: std::env::current_exe().ok(),
            asset: current_asset_name(),
            strategy: Strategy::for_this_platform(),
            restart: true,
            busy: AtomicBool::new(false),
        }
    }

    #[cfg(test)]
    pub fn for_test(
        source: Arc<dyn ReleaseSource>,
        exe: &std::path::Path,
        asset: &'static str,
    ) -> Updater {
        Updater {
            enabled: true,
            current: CURRENT_VERSION.to_string(),
            source,
            exe: Some(exe.to_path_buf()),
            asset: Ok(asset),
            strategy: Strategy::for_this_platform(),
            restart: false,
            busy: AtomicBool::new(false),
        }
    }

    fn ensure_enabled(&self) -> Result<(), UpdateError> {
        if self.enabled {
            Ok(())
        } else {
            Err(UpdateError::Disabled)
        }
    }

    /// Ask for the latest release and compare it with the running version. The package is
    /// looked up by the current name first, then by the pre-rename name.
    pub fn check(&self) -> Result<CheckReport, UpdateError> {
        self.ensure_enabled()?;
        let release = self.source.latest()?;
        let current = Version::parse(&self.current)
            .ok_or_else(|| UpdateError::BadRelease("当前程序的版本号无法识别".to_string()))?;
        // a platform that cannot update itself says so first; otherwise the new package name
        // is looked for, then the pre-rename one
        let can_apply = self.asset.is_ok()
            && asset_names()
                .into_iter()
                .any(|name| release.asset(name).is_some());
        Ok(CheckReport {
            current: self.current.clone(),
            has_update: release.version > current,
            can_apply,
            release,
        })
    }

    /// Why this release cannot be installed here: the platform has no package, or the release
    /// lacks it. `None` when the update can go ahead.
    pub fn asset_problem(&self, report: &CheckReport) -> Option<UpdateError> {
        if report.can_apply {
            return None;
        }
        Some(match &self.asset {
            Err(e) => e.clone(),
            Ok(name) => UpdateError::AssetMissing((*name).to_string()),
        })
    }

    /// Download, check and unpack the asset of this platform. Nothing is written to disk.
    /// The platform decides first (Windows and unknown platforms never install here), then the
    /// package is taken by the current name, or by the pre-rename name when only that exists.
    pub fn fetch_binary(&self, release: &Release) -> Result<Vec<u8>, UpdateError> {
        let preferred = self.asset.clone()?;
        let name = release
            .asset(preferred)
            .map(|_| preferred.to_string())
            .or_else(|| {
                asset_names()
                    .into_iter()
                    .find(|name| release.asset(name).is_some())
                    .map(str::to_string)
            })
            .ok_or_else(|| UpdateError::AssetMissing(preferred.to_string()))?;
        let asset = release
            .asset(&name)
            .expect("the name came from this release");
        let sums = release
            .asset(SUMS_NAME)
            .ok_or_else(|| UpdateError::ChecksumMissing(name.to_string()))?;
        let archive = self.source.download(&asset.url)?;
        let sums_text = self.source.download(&sums.url)?;
        verify_sha256(&archive, &String::from_utf8_lossy(&sums_text), &name)?;
        install::extract_binary(&name, &archive)
    }

    /// Download, check and swap the program file. On any failure the original program is
    /// still in place and still works.
    pub fn apply_release(&self, release: &Release) -> Result<Pending, UpdateError> {
        self.ensure_enabled()?;
        let exe = self.exe.clone().ok_or_else(|| {
            UpdateError::Install("读不到当前程序的路径，无法自动更新，请手动下载".to_string())
        })?;
        let binary = self.fetch_binary(release)?;
        let installed = install::install(&exe, &binary, self.strategy)?;
        Ok(Pending {
            version: release.version_text.clone(),
            installed,
            exe,
        })
    }

    /// Update to the latest release if it is newer (or `force`). One update at a time.
    pub fn update(&self, force: bool) -> Result<Pending, UpdateError> {
        self.ensure_enabled()?;
        if self.busy.swap(true, Ordering::SeqCst) {
            return Err(UpdateError::Busy);
        }
        let result = (|| {
            let report = self.check()?;
            if !report.has_update && !force {
                return Err(UpdateError::AlreadyLatest(report.current));
            }
            self.apply_release(&report.release)
        })();
        self.busy.store(false, Ordering::SeqCst);
        result
    }
}

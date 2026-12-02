//! Test helpers: a release source that serves local data, and builders for the archives and
//! the checksum file. Nothing here touches the network.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::{
    sha256_hex, Release, ReleaseSource, UpdateError, ASSET_LINUX, ASSET_LINUX_LEGACY, SUMS_NAME,
};

/// What the fake "program" inside a package looks like (starts with the right magic bytes)
pub const FAKE_ELF: &[u8] = b"\x7fELF fake multihop v-new";

pub fn make_tar_gz(entry: &str, data: &[u8]) -> Vec<u8> {
    let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let mut tar = tar::Builder::new(gz);
    let mut header = tar::Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(0o755);
    header.set_cksum();
    tar.append_data(&mut header, entry, data).unwrap();
    tar.into_inner().unwrap().finish().unwrap()
}

/// `<hash>  <name>` lines, like `sha256sum` prints
pub fn sums_for(files: &[(&str, &[u8])]) -> String {
    files
        .iter()
        .map(|(name, data)| format!("{}  {}\n", sha256_hex(data), name))
        .collect()
}

/// Serves one release and its files from memory. URLs are `https://fake.test/<name>`.
pub struct FakeSource {
    pub tag: String,
    pub files: HashMap<String, Vec<u8>>,
    pub downloads: Mutex<Vec<String>>,
    pub fail_latest: Option<UpdateError>,
    pub fail_download: Option<UpdateError>,
}

impl FakeSource {
    /// A release `tag` with the Linux package carrying the fake program and a matching
    /// `SHA256SUMS`. Like a real release after the rename, it carries both package names with
    /// the same bytes; the current name holds `tiaotiaomao`, the compatibility package
    /// `multihop`, so every lookup path can be exercised.
    pub fn new(tag: &str) -> FakeSource {
        let mut source = FakeSource::with_files(tag, &[]);
        source.publish_package(ASSET_LINUX, "tiaotiaomao");
        source.publish_package(ASSET_LINUX_LEGACY, "multihop");
        source
    }

    /// A release with exactly the files given (`name`, bytes), no package added by itself
    pub fn with_files(tag: &str, files: &[(&'static str, &[u8])]) -> FakeSource {
        let mut source = FakeSource {
            tag: tag.to_string(),
            files: HashMap::new(),
            downloads: Mutex::new(Vec::new()),
            fail_latest: None,
            fail_download: None,
        };
        for (name, data) in files {
            source.files.insert(name.to_string(), data.to_vec());
        }
        let sums = sums_for(files);
        source
            .files
            .insert(SUMS_NAME.to_string(), sums.into_bytes());
        source
    }

    /// Add one package `name` whose archive holds the program under `bin`
    pub fn publish_package(&mut self, name: &'static str, bin: &str) {
        let tgz = make_tar_gz(bin, FAKE_ELF);
        self.files.insert(name.to_string(), tgz);
        self.refresh_sums();
    }

    /// Rebuild `SHA256SUMS` from every package currently in the release
    fn refresh_sums(&mut self) {
        let packages: Vec<(&str, &[u8])> = self
            .files
            .iter()
            .filter(|(name, _)| name.as_str() != SUMS_NAME)
            .map(|(name, data)| (name.as_str(), data.as_slice()))
            .collect();
        let mut packages = packages;
        packages.sort_by(|a, b| a.0.cmp(b.0));
        self.files
            .insert(SUMS_NAME.to_string(), sums_for(&packages).into_bytes());
    }

    pub fn arc(tag: &str) -> Arc<FakeSource> {
        Arc::new(FakeSource::new(tag))
    }

    pub fn release_json(&self) -> String {
        let mut names: Vec<&String> = self.files.keys().collect();
        names.sort();
        let assets: Vec<serde_json::Value> = names
            .iter()
            .map(|n| {
                serde_json::json!({
                    "name": n,
                    "browser_download_url": format!("https://fake.test/{}", n),
                })
            })
            .collect();
        serde_json::json!({
            "tag_name": self.tag,
            "name": self.tag,
            "body": "## 这个版本\n- 新功能一\n- 修复二",
            "html_url": format!("https://github.com/moeacgx/tiaotiaomao/releases/tag/{}", self.tag),
            "published_at": "2026-12-01T08:00:00Z",
            "assets": assets,
        })
        .to_string()
    }
}

impl ReleaseSource for FakeSource {
    fn latest(&self) -> Result<Release, UpdateError> {
        if let Some(e) = &self.fail_latest {
            return Err(e.clone());
        }
        Release::parse(&self.release_json())
    }

    fn download(&self, url: &str) -> Result<Vec<u8>, UpdateError> {
        if let Some(e) = &self.fail_download {
            return Err(e.clone());
        }
        let name = url.trim_start_matches("https://fake.test/");
        self.downloads.lock().unwrap().push(name.to_string());
        self.files
            .get(name)
            .cloned()
            .ok_or_else(|| UpdateError::Network(format!("没有这个文件：{}", name)))
    }
}

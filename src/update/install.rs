//! Unpacking the downloaded archive and swapping the program file.
//!
//! The new program is first written next to the old one (`<name>.new`). Only when that file is
//! complete are the two renames done, so the program path never holds a half-written file.
//!
//! - `RenameOld` (Windows): a running exe cannot be overwritten but can be renamed. The
//!   current file becomes `<name>.old`, the new one takes its place. If the second rename
//!   fails the first one is undone.
//! - `AtomicRename` (Linux): the old file is copied to `<name>.old`, then the new one is
//!   renamed over the program. The rename is atomic, so the path is always a whole program.
//!
//! `<name>.old` stays after the update (a way back); the next update removes it first.

use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use super::{UpdateError, ASSET_LINUX, ASSET_LINUX_LEGACY};

/// The program inside the archive, both names: a package built after the rename carries
/// `tiaotiaomao`, the compatibility package carries `multihop` (what v1.0.0 looks for).
const BIN_LINUX: &str = "tiaotiaomao";
const BIN_LINUX_LEGACY: &str = "multihop";
const MAX_BINARY_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    RenameOld,
    AtomicRename,
}

impl Strategy {
    pub fn for_this_platform() -> Strategy {
        if cfg!(windows) {
            Strategy::RenameOld
        } else {
            Strategy::AtomicRename
        }
    }
}

fn err(msg: impl Into<String>) -> UpdateError {
    UpdateError::Install(msg.into())
}

/// `tiaotiaomao.exe` -> `tiaotiaomao.exe.old`
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Take the program out of the archive. Entries are matched by file name only and nothing is
/// extracted to a path, so an archive cannot write anywhere else. Both package names and both
/// program names are accepted, so an old package and a new one both install.
pub fn extract_binary(asset: &str, archive: &[u8]) -> Result<Vec<u8>, UpdateError> {
    if asset != ASSET_LINUX && asset != ASSET_LINUX_LEGACY {
        return Err(UpdateError::UnsupportedPlatform);
    }
    let bytes = extract_tar_gz(archive, &[BIN_LINUX, BIN_LINUX_LEGACY])?;
    // a quick look at the first bytes: a wrong or empty file must never replace the program
    if !bytes.starts_with(b"ELF") {
        return Err(UpdateError::Archive(
            "安装包里的文件不是有效的 Linux 程序，已中止，没有改动任何文件".to_string(),
        ));
    }
    Ok(bytes)
}

fn missing(name: &str) -> UpdateError {
    UpdateError::Archive(format!(
        "安装包里没有找到 {}，已中止，没有改动任何文件",
        name
    ))
}

fn unreadable() -> UpdateError {
    UpdateError::Archive("安装包无法解压（文件可能已损坏），已中止，没有改动任何文件".to_string())
}

fn extract_tar_gz(archive: &[u8], want: &[&str]) -> Result<Vec<u8>, UpdateError> {
    let decoder = flate2::read::GzDecoder::new(Cursor::new(archive));
    let mut tar = tar::Archive::new(decoder);
    for entry in tar.entries().map_err(|_| unreadable())? {
        let entry = entry.map_err(|_| unreadable())?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let is_wanted = entry
            .path()
            .map_err(|_| unreadable())?
            .file_name()
            .is_some_and(|n| want.iter().any(|w| n == *w));
        if is_wanted {
            let mut out = Vec::new();
            entry
                .take(MAX_BINARY_BYTES)
                .read_to_end(&mut out)
                .map_err(|_| unreadable())?;
            return Ok(out);
        }
    }
    Err(missing(&want.join(" 或 ")))
}

/// The state after a successful swap. `rollback` puts the old program back, for when the new
/// one cannot be started.
#[derive(Debug)]
pub struct Installed {
    pub exe: PathBuf,
    /// The old program, kept next to the new one. `None` when it could not be kept.
    pub old: Option<PathBuf>,
}

impl Installed {
    /// Put the old program back in place of the new one. The new one is never the file that
    /// is running (the running one is the old one, or was replaced by rename), so it can be
    /// removed.
    pub fn rollback(&self) -> Result<(), UpdateError> {
        let Some(old) = &self.old else {
            return Err(err("没有保留旧版本，无法还原"));
        };
        let _ = fs::remove_file(&self.exe);
        fs::rename(old, &self.exe).map_err(|e| err(format!("还原旧版本失败：{}", e)))
    }
}

/// Replace the program at `exe` with `binary`. On failure the original is still in place.
pub fn install(exe: &Path, binary: &[u8], strategy: Strategy) -> Result<Installed, UpdateError> {
    let new = with_suffix(exe, ".new");
    let old = with_suffix(exe, ".old");
    // the leftover of the previous update; best effort, a locked file is dealt with below
    let _ = fs::remove_file(&old);
    let _ = fs::remove_file(&new);

    fs::write(&new, binary).map_err(|e| err(format!("无法写入新版本文件：{}", e)))?;
    if let Err(e) = prepare_new_file(exe, &new) {
        let _ = fs::remove_file(&new);
        return Err(e);
    }

    let result = match strategy {
        Strategy::RenameOld => swap_by_renaming_old(exe, &new, &old),
        Strategy::AtomicRename => swap_by_atomic_rename(exe, &new, &old),
    };
    if result.is_err() {
        let _ = fs::remove_file(&new);
    }
    result
}

/// The new file gets the permissions of the program it replaces (executable on Linux)
#[cfg(unix)]
fn prepare_new_file(exe: &Path, new: &Path) -> Result<(), UpdateError> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(exe)
        .map(|m| m.permissions().mode() & 0o777)
        .unwrap_or(0o755)
        | 0o111;
    fs::set_permissions(new, fs::Permissions::from_mode(mode))
        .map_err(|e| err(format!("无法给新版本设置可执行权限：{}", e)))
}

#[cfg(not(unix))]
fn prepare_new_file(_exe: &Path, _new: &Path) -> Result<(), UpdateError> {
    Ok(())
}

pub(super) fn swap_by_renaming_old(
    exe: &Path,
    new: &Path,
    old: &Path,
) -> Result<Installed, UpdateError> {
    fs::rename(exe, old).map_err(|e| {
        err(format!(
            "无法把当前程序改名为 {}：{}。程序没有被改动",
            old.display(),
            e
        ))
    })?;
    if let Err(e) = fs::rename(new, exe) {
        // put the old program back, so the original still works
        return Err(match fs::rename(old, exe) {
            Ok(()) => err(format!(
                "无法写入新版本：{}。已还原旧版本，程序没有被改动",
                e
            )),
            Err(back) => err(format!(
                "无法写入新版本：{}；还原旧版本也失败了：{}。请手动把 {} 改回 {}",
                e,
                back,
                old.display(),
                exe.display()
            )),
        });
    }
    Ok(Installed {
        exe: exe.to_path_buf(),
        old: Some(old.to_path_buf()),
    })
}

fn swap_by_atomic_rename(exe: &Path, new: &Path, old: &Path) -> Result<Installed, UpdateError> {
    // keep a copy of the current program as the way back
    let kept = match fs::copy(exe, old) {
        Ok(_) => Some(old.to_path_buf()),
        Err(e) => {
            tracing::warn!("没能保留旧版本 {}：{}", old.display(), e);
            None
        }
    };
    fs::rename(new, exe).map_err(|e| err(format!("无法替换程序文件：{}。程序没有被改动", e)))?;
    Ok(Installed {
        exe: exe.to_path_buf(),
        old: kept,
    })
}

/// Start the new program with the same arguments, working directory and environment as this
/// process.
///
/// - Unix: replace this process image (`exec`). It does not return on success.
/// - Windows: start a child; the caller then exits. The child waits for the port to be free
///   (see the bind retry in `main`).
pub fn relaunch(exe: &Path) -> Result<(), UpdateError> {
    let mut command = std::process::Command::new(exe);
    command.args(std::env::args_os().skip(1));
    if let Ok(dir) = std::env::current_dir() {
        command.current_dir(dir);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let e = command.exec();
        Err(err(format!("无法启动新版本：{}", e)))
    }
    #[cfg(not(unix))]
    {
        command
            .spawn()
            .map(|_| ())
            .map_err(|e| err(format!("无法启动新版本：{}", e)))
    }
}

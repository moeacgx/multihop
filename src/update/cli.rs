//! The command line: `multihop` (start the server), `--version`, `--help` and
//! `multihop update [--check] [--yes] [--force]`.

use std::io::{BufRead, Write};

use super::{UpdateError, Updater, CURRENT_VERSION};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UpdateOptions {
    /// Only look, do not download
    pub check: bool,
    /// Do not ask
    pub yes: bool,
    /// Update even when the version is the same
    pub force: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Serve,
    Version,
    Help,
    Update(UpdateOptions),
    /// A message for the operator, then the exit code 2
    Invalid(String),
}

pub const HELP_TEXT: &str = "多跳跳转（multihop）

用法：
  multihop                    启动服务（默认）
  multihop update [选项]      从 GitHub Releases 检查并更新到最新版本
  multihop --version          打印版本号（也可用 -V 或 version）
  multihop --help             显示这份帮助（也可用 -h 或 help）

update 的选项：
  --check    只检查有没有新版本，不下载
  --yes      不询问，直接更新
  --force    版本相同时也强制更新

环境变量 MULTIHOP_UPDATE_DISABLE=1 可关闭内置更新。
服务启动时不会联网检查更新。只有运行 update、后台每天自动检查一次、或在后台点「检查更新」时才访问 GitHub。
";

/// The version line: `multihop 1.0.0`
pub fn version_line() -> String {
    format!("multihop {}", CURRENT_VERSION)
}

/// Read the arguments after the program name
pub fn parse_args(args: &[String]) -> Command {
    let Some(first) = args.first() else {
        return Command::Serve;
    };
    match first.as_str() {
        "--version" | "-V" | "version" => Command::Version,
        "--help" | "-h" | "help" => Command::Help,
        "update" => {
            let mut options = UpdateOptions::default();
            for arg in &args[1..] {
                match arg.as_str() {
                    "--check" => options.check = true,
                    "--yes" | "-y" => options.yes = true,
                    "--force" => options.force = true,
                    "--help" | "-h" => return Command::Help,
                    other => {
                        return Command::Invalid(format!(
                            "update 不认识的参数「{}」，可用：--check、--yes、--force",
                            other
                        ))
                    }
                }
            }
            Command::Update(options)
        }
        other => Command::Invalid(format!(
            "不认识的参数「{}」，运行 multihop --help 查看用法",
            other
        )),
    }
}

/// Run `multihop update` and return the exit code: 0 done (or nothing to do), 1 failed.
/// `ask` answers the question "update now?" (true to go on); `out` receives every message.
pub fn run_update_command(
    updater: &Updater,
    options: UpdateOptions,
    ask: &mut dyn FnMut() -> bool,
    out: &mut dyn Write,
) -> i32 {
    match run(updater, options, ask, out) {
        Ok(()) => 0,
        // no release yet is not a failure of the program
        Err(UpdateError::NoRelease) => {
            let _ = writeln!(out, "暂时没有可用版本：仓库还没有发布 Release。");
            0
        }
        Err(e) => {
            let _ = writeln!(out, "更新失败：{}", e);
            1
        }
    }
}

fn run(
    updater: &Updater,
    options: UpdateOptions,
    ask: &mut dyn FnMut() -> bool,
    out: &mut dyn Write,
) -> Result<(), UpdateError> {
    let report = updater.check()?;
    let latest = &report.release;
    let _ = writeln!(out, "当前版本：v{}", report.current);
    let _ = writeln!(out, "最新版本：v{}", latest.version_text);

    if !report.has_update && !options.force {
        let _ = writeln!(out, "已是最新版本 v{}，不需要更新。", report.current);
        return Ok(());
    }
    if report.has_update {
        let _ = writeln!(out, "发现新版本 v{}。", latest.version_text);
        if !latest.html_url.is_empty() {
            let _ = writeln!(out, "更新说明：{}", latest.html_url);
        }
    } else {
        let _ = writeln!(out, "版本相同，按 --force 重新安装一次。");
    }
    if options.check {
        if report.has_update {
            match updater.asset_problem(&report) {
                None => {
                    let _ = writeln!(out, "运行 multihop update 即可更新。");
                }
                // e.g. Windows: the check works, the update does not
                Some(reason) => {
                    let _ = writeln!(out, "{}。", reason);
                }
            }
        }
        return Ok(());
    }
    // say early that this platform cannot update itself, before asking anything
    if let Some(reason) = updater.asset_problem(&report) {
        return Err(reason);
    }
    if !options.yes && !ask() {
        let _ = writeln!(out, "已取消，没有改动任何文件。");
        return Ok(());
    }

    let _ = writeln!(out, "正在下载并校验 v{} …", latest.version_text);
    let pending = updater.apply_release(latest)?;
    let _ = writeln!(out, "已更新到 v{}。", pending.version);
    if let Some(old) = &pending.installed.old {
        let _ = writeln!(
            out,
            "旧版本保留为 {}（下次更新时会先删除它）。",
            old.display()
        );
    }
    // this command is not the server: a running server keeps the old version until restarted
    let _ = writeln!(out, "请重启服务，新版本才会生效。");
    Ok(())
}

/// Ask on the terminal. Anything but `y` or `yes` (and a closed input) means no.
pub fn ask_on_terminal() -> bool {
    print!("是否现在更新？[y/N] ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).is_err() {
        return false;
    }
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

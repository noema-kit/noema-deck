//! This machine: what it is doing, and the typefaces it has.

pub mod fonts;
pub mod monitor;
mod processes;

use std::{path::PathBuf, process::Command};

/// The files `process` holds open, by their paths.
pub(crate) fn open_files(process: u32) -> Vec<PathBuf> {
    if cfg!(target_os = "linux") {
        let links = std::fs::read_dir(format!("/proc/{process}/fd")).into_iter().flatten();
        return links.filter_map(|link| std::fs::read_link(link.ok()?.path()).ok()).collect();
    }
    let pid = process.to_string();
    let Ok(found) = Command::new("/usr/sbin/lsof").args(["-p", &pid, "-Fn"]).output() else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&found.stdout);
    text.lines()
        .filter_map(|line| line.strip_prefix("n/"))
        .map(|path| PathBuf::from(format!("/{path}")))
        .collect()
}

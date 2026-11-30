//! Links in a pane's text, which ⌘-click opens with the system's own handler:
//! web addresses, and files and folders named by a path.

use std::{
    env,
    ffi::OsStr,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail};

/// The program that opens a link as a click in Finder would, unless
/// `NOEMA_DECK_OPEN` names another, as the self-test's stand-in.
fn opener() -> String {
    let own = if cfg!(target_os = "macos") { "/usr/bin/open" } else { "xdg-open" };
    env::var("NOEMA_DECK_OPEN").ok().filter(|program| !program.is_empty()).unwrap_or(own.into())
}

/// The schemes of the web addresses a link may open. Any other scheme could
/// start an app at the word of whatever a pane prints.
const WEB: [&str; 3] = ["http://", "https://", "mailto:"];

/// The file or folder `text` names, if one is there: a path, absolute, from
/// the home folder or from `base`, or a `file://` address.
pub(crate) fn locate(text: &str, base: &Path) -> Option<PathBuf> {
    locate_at(text, base).map(|(path, ..)| path)
}

/// The path in a `file://` address. After the scheme comes a host, often this
/// machine's name, then the path, which ends at a query or a fragment such as
/// `#L12-L20`.
pub(crate) fn file_path(address: &str) -> Option<String> {
    let rest = address.strip_prefix("file://")?;
    Some(decode(rest[rest.find('/')?..].split(['?', '#']).next()?))
}

/// As [`locate`], with the line and column a path may end in, as
/// `src/main.rs:12:5`.
pub(crate) fn locate_at(text: &str, base: &Path) -> Option<(PathBuf, Option<u32>, Option<u32>)> {
    let path = if let Some(path) = file_path(text) {
        PathBuf::from(path)
    } else if text == "~" || text.starts_with("~/") {
        PathBuf::from(env::var_os("HOME")?).join(text.trim_start_matches(['~', '/']))
    } else {
        base.join(text)
    };
    if path.exists() {
        return Some((path, None, None));
    }
    let mut name = path.to_str()?;
    let mut numbers = Vec::new();
    for _ in 0..2 {
        let (head, tail) = name.rsplit_once(':')?;
        if tail.is_empty() || !tail.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        numbers.insert(0, tail.parse().ok()?);
        name = head;
        if Path::new(name).exists() {
            return Some((PathBuf::from(name), numbers.first().copied(), numbers.get(1).copied()));
        }
    }
    None
}

/// Opens `link`: a web address in the browser, or a file or folder as
/// [`locate`] finds it in its own app. An app or a program would run, so it
/// is shown in its folder instead.
pub(crate) fn open(link: &str, base: &Path) -> Result<()> {
    let lower = link.to_ascii_lowercase();
    if WEB.iter().any(|scheme| lower.starts_with(scheme)) {
        return run(&[link.as_ref()]);
    }
    let path = locate(link, base).with_context(|| format!("Nothing is at {link}"))?;
    if !runs(&path) {
        return run(&[path.as_os_str()]);
    }
    if cfg!(target_os = "macos") {
        run(&["-R".as_ref(), path.as_os_str()])
    } else {
        run(&[path.parent().unwrap_or(&path).as_os_str()])
    }
}

/// Whether opening `path` would run it: an app, a script Terminal runs, or an
/// executable file.
fn runs(path: &Path) -> bool {
    let kind = path.extension().and_then(|kind| kind.to_str()).map(str::to_ascii_lowercase);
    matches!(kind.as_deref(), Some("app" | "command" | "terminal" | "tool"))
        || fs::metadata(path)
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

pub(crate) fn run(args: &[&OsStr]) -> Result<()> {
    let opener = opener();
    let output =
        Command::new(&opener).args(args).output().with_context(|| format!("Run {opener}"))?;
    if !output.status.success() {
        bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(())
}

/// `text` with each `%XX` turned back into the byte it stands for.
pub(crate) fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes.get(at + 1..at + 3).and_then(|hex| std::str::from_utf8(hex).ok());
        match (bytes[at], hex.and_then(|hex| u8::from_str_radix(hex, 16).ok())) {
            (b'%', Some(byte)) => {
                decoded.push(byte);
                at += 3;
            }
            (byte, _) => {
                decoded.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn a_link_names_a_file_however_it_is_written() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let base = folder.path();
        fs::create_dir(base.join("src"))?;
        fs::write(base.join("src/main.rs"), "")?;
        fs::write(base.join("a b.txt"), "")?;
        let main = base.join("src/main.rs");

        assert_eq!(locate("src/main.rs", base), Some(main.clone()));
        assert_eq!(locate("src/main.rs:12:5", base), Some(main.clone()));
        assert_eq!(locate(main.to_str().context("path")?, Path::new("/")), Some(main.clone()));
        let address = format!("file://machine{}", base.join("a%20b.txt").display());
        assert_eq!(locate(&address, Path::new("/")), Some(base.join("a b.txt")));
        let lines = format!("file://{}#L1649-L1673", main.display());
        assert_eq!(locate(&lines, Path::new("/")), Some(main.clone()));
        assert_eq!(
            locate(&format!("file://{}?plain=1", main.display()), Path::new("/")),
            Some(main.clone())
        );
        assert_eq!(locate("src", base), Some(base.join("src")));
        assert_eq!(locate("src/other.rs", base), None);
        assert_eq!(locate("src/main.rs:twelve", base), None);
        assert_eq!(locate("~", base), env::var_os("HOME").map(PathBuf::from));
        Ok(())
    }

    #[test]
    fn a_program_or_an_app_is_shown_rather_than_run() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let [script, note, app] =
            ["build", "notes.md", "Tool.app"].map(|name| folder.path().join(name));
        fs::write(&script, "#!/bin/sh\n")?;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
        fs::write(&note, "")?;
        fs::create_dir(&app)?;
        assert!(runs(&script) && runs(&app) && !runs(&note) && !runs(folder.path()));
        Ok(())
    }

    #[test]
    fn only_web_addresses_and_paths_are_opened() {
        let error = open("ssh://somewhere", Path::new("/")).err().map(|error| error.to_string());
        assert_eq!(error.as_deref(), Some("Nothing is at ssh://somewhere"));
    }
}

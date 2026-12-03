//! The hosts the person's `ssh` config names, read as `ssh` reads it:
//! `Host` blocks, their settings, and the files it includes.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use super::Host;
use crate::model::folder;

/// How deep one `ssh` config file may include another.
const INCLUDES: usize = 4;

/// The hosts the person's `ssh` config names: every `Host` pattern that is
/// one machine's name, with the `HostName`, `User` and `Port` of its block.
/// Files the config includes are read too.
pub(super) fn configured() -> Vec<Host> {
    folder::from_env("NOEMA_DECK_SSH_CONFIG", ".ssh/config")
        .map_or_else(|_| Vec::new(), |file| configured_in(&file))
}

fn configured_in(file: &Path) -> Vec<Host> {
    let mut entries = Vec::new();
    read_config(file, 0, &mut entries);
    let host = |entry: Entry| {
        let user = entry.user.map(|user| format!("{user}@")).unwrap_or_default();
        let port = entry.port.map(|port| format!(":{port}")).unwrap_or_default();
        let detail = format!("{user}{}{port}", entry.machine.as_deref().unwrap_or(&entry.name));
        Host {
            address: entry.name.clone(),
            name: entry.name,
            config: true,
            detail,
            ..Host::default()
        }
    };
    entries.into_iter().map(host).collect()
}

/// A host as an `ssh` config describes it.
#[derive(Default)]
struct Entry {
    name: String,
    machine: Option<String>,
    user: Option<String>,
    port: Option<String>,
}

fn read_config(file: &Path, depth: usize, entries: &mut Vec<Entry>) {
    let Ok(text) = fs::read_to_string(file) else { return };
    // The hosts of the block being read, by their place in `entries`.
    let mut open: Vec<usize> = Vec::new();
    for line in text.lines() {
        let Some((key, value)) = setting(line) else { continue };
        let first = || words(value).into_iter().next();
        match key.to_ascii_lowercase().as_str() {
            "host" => {
                open.clear();
                // A pattern stands for many machines, or for none.
                for name in words(value).into_iter().filter(|name| !name.contains(['*', '?', '!']))
                {
                    if !entries.iter().any(|entry| entry.name == name) {
                        entries.push(Entry { name, ..Entry::default() });
                        open.push(entries.len() - 1);
                    }
                }
            }
            "match" => open.clear(),
            "include" if depth < INCLUDES => {
                for pattern in words(value) {
                    for included in included(file, &pattern) {
                        read_config(&included, depth + 1, entries);
                    }
                }
            }
            // As `ssh` reads them, the first value given for a host is the one it keeps.
            "hostname" => open
                .iter()
                .for_each(|&at| entries[at].machine = entries[at].machine.take().or_else(first)),
            "user" => open
                .iter()
                .for_each(|&at| entries[at].user = entries[at].user.take().or_else(first)),
            "port" => open
                .iter()
                .for_each(|&at| entries[at].port = entries[at].port.take().or_else(first)),
            _ => {}
        }
    }
}

/// A line of an `ssh` config as its keyword and the rest: `Key value` or `Key=value`.
fn setting(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let end = line.find(|c: char| c.is_whitespace() || c == '=')?;
    let value = line[end..].trim_start().strip_prefix('=').unwrap_or(&line[end..]).trim();
    Some((&line[..end], value))
}

/// The words of a value, where double quotes keep spaces in one.
fn words(value: &str) -> Vec<String> {
    let (mut found, mut word, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    for c in value.chars() {
        match c {
            '"' => (quoted, any) = (!quoted, true),
            c if c.is_whitespace() && !quoted => {
                if any {
                    found.push(std::mem::take(&mut word));
                }
                any = false;
            }
            c => {
                word.push(c);
                any = true;
            }
        }
    }
    if any {
        found.push(word);
    }
    found
}

/// The files an `Include` in `file` names: from the home folder after `~`,
/// from the folder `file` is in otherwise, with `*` and `?` in the last part.
fn included(file: &Path, pattern: &str) -> Vec<PathBuf> {
    let path = match (pattern.strip_prefix("~/"), env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => file.parent().unwrap_or(Path::new("")).join(pattern),
    };
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    if !name.contains(['*', '?']) {
        return vec![path];
    }
    let Some(Ok(listed)) = path.parent().map(fs::read_dir) else { return Vec::new() };
    let mut files: Vec<_> = listed
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|found| {
            found
                .file_name()
                .and_then(|found| found.to_str())
                .is_some_and(|found| matches(name, found))
        })
        .collect();
    files.sort();
    files
}

/// Whether `name` fits `pattern`, where `*` is any run of characters and `?` any one.
fn matches(pattern: &str, name: &str) -> bool {
    match (pattern.chars().next(), name.chars().next()) {
        (None, None) => true,
        (Some('*'), _) => {
            matches(&pattern[1..], name)
                || name.chars().next().is_some_and(|c| matches(pattern, &name[c.len_utf8()..]))
        }
        (Some('?'), Some(c)) => matches(&pattern[1..], &name[c.len_utf8()..]),
        (Some(p), Some(c)) if p == c => matches(&pattern[p.len_utf8()..], &name[c.len_utf8()..]),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use tempfile::TempDir;

    use super::*;
    use crate::host::{merged, named};

    #[test]
    fn a_config_names_its_hosts_and_patterns_are_left_out() -> Result<()> {
        let dir = TempDir::new()?;
        fs::create_dir(dir.path().join("more"))?;
        fs::write(
            dir.path().join("more/lab.conf"),
            "Host lab\n  HostName 10.0.0.7\n  Port=2222\n",
        )?;
        fs::write(dir.path().join("more/skipped.txt"), "Host never\n")?;
        let config = dir.path().join("config");
        fs::write(
            &config,
            "# Mine\nInclude more/*.conf\nHost *\n  User everyone\nHost devbox \"build box\" *.corp !bad\n  \
             HostName dev.example.com\n  User me\n  User other\nMatch host x\n  User none\nhost Mini\n",
        )?;
        let hosts = configured_in(&config);

        let shown: Vec<_> =
            hosts.iter().map(|host| (host.name.as_str(), host.detail.as_str())).collect();
        let expected = [
            ("lab", "10.0.0.7:2222"),
            ("devbox", "me@dev.example.com"),
            ("build box", "me@dev.example.com"),
            ("Mini", "Mini"),
        ];
        assert_eq!(shown, expected);
        assert!(hosts.iter().all(|host| host.config && host.address == host.name));
        assert!(hosts.iter().all(|host| host.port.is_none()));
        Ok(())
    }

    #[test]
    fn hosts_added_in_deck_join_the_config_s_and_any_address_can_be_reached() -> Result<()> {
        let dir = TempDir::new()?;
        let config = dir.path().join("config");
        fs::write(&config, "Host devbox\n  User me\n")?;
        let folder = Some("~/work".into());
        let kept = [
            Host { name: "devbox".into(), address: "devbox".into(), folder, ..Host::default() },
            Host {
                name: "Lab".into(),
                address: "me@10.0.0.7".into(),
                port: Some(2222),
                ..Host::default()
            },
        ];
        let hosts = merged(configured_in(&config), &kept);

        assert_eq!(hosts.len(), 2);
        assert!(hosts[0].config && hosts[0].folder.as_deref() == Some("~/work"));
        assert_eq!(hosts[0].detail, "me@devbox");
        assert!(!hosts[1].config && hosts[1].detail == "me@10.0.0.7:2222");
        assert_eq!(named(hosts, "root@new.example.com")?.address, "root@new.example.com");
        Ok(())
    }
}

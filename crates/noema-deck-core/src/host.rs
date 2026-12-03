//! Machines reached over SSH. Deck runs the person's own `ssh` for all of it,
//! so keys, agents, jump hosts and every option in `~/.ssh/config` work as
//! they do in a terminal. Deck keeps no key, and a password only when the
//! person gives it one, in the Keychain. Nothing is installed on a host: a
//! shell or an agent runs there in a pane, and what Deck asks in the
//! background is a script given to the host's own `sh`.

mod config;
pub mod monitor;
mod record;
pub mod secret;
mod ssh;

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

use self::{
    config::configured,
    ssh::{ENTER, LOGIN, home, options, program, quoted, remote},
};
pub use self::{
    record::{Record, claude_title},
    secret::{Secret, answer_if_asked},
    ssh::{any_open, ask, connected, disconnect, probe, sign_in},
};
use crate::agent::Launch;

/// A machine reached over SSH.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Host {
    /// What Deck calls it: an alias from the person's `ssh` config, or the
    /// name given to it in Deck.
    pub name: String,
    /// What `ssh` is given: the alias, or `user@machine`.
    pub address: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// The folder shells and new sessions start in there, its home when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Whether the person's own `ssh` config names it. Deck keeps only a
    /// folder for such a host.
    #[serde(default)]
    pub config: bool,
    /// Its user, machine and port as far as they are known, for display.
    #[serde(default)]
    pub detail: String,
    /// Whether Deck keeps a password for it, in the Keychain.
    #[serde(default)]
    pub password: bool,
    /// Whether the person took it out of Deck's lists. A host the `ssh`
    /// config names cannot be deleted from Deck, so it is hidden.
    #[serde(default)]
    pub hidden: bool,
}

/// What the interface can ask about hosts.
#[derive(Debug, Deserialize)]
#[serde(tag = "command", content = "args", rename_all = "snake_case")]
pub enum Request {
    /// Which hosts have a connection open. Answered as `connected`.
    Status,
    /// Reach a host and say how long it took. Answered as `probe`.
    Probe { host: String },
    /// Close a host's shared connection, and with it every pane on the host.
    Disconnect { host: String },
}

/// The answer to a [`Request`], holding only what that request asks for.
#[derive(Debug, Default, Serialize)]
pub struct Reply {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connected: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probe: Option<Probe>,
}

/// Whether a host answered, and how.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Probe {
    pub reached: bool,
    /// Milliseconds the answer took, over a connection already open or not.
    pub millis: u64,
    /// The host's system and processor, as `uname -sm` says: `Linux x86_64`.
    pub system: Option<String>,
    /// Why it could not be reached.
    pub error: Option<String>,
}

/// Every host: those the person's `ssh` config names, each with what Deck
/// keeps for it, and those added in Deck, by name.
#[must_use]
pub fn all(kept: &[Host]) -> Vec<Host> {
    merged(configured(), kept)
}

fn merged(mut hosts: Vec<Host>, kept: &[Host]) -> Vec<Host> {
    for host in &mut hosts {
        if let Some(kept) = kept.iter().find(|kept| kept.name == host.name) {
            host.folder.clone_from(&kept.folder);
            (host.password, host.hidden) = (kept.password, kept.hidden);
        }
    }
    for kept in kept {
        if !hosts.iter().any(|host| host.name == kept.name) {
            let port = kept.port.map(|port| format!(":{port}")).unwrap_or_default();
            let detail = format!("{}{port}", kept.address);
            hosts.push(Host { config: false, detail, ..kept.clone() });
        }
    }
    hosts.sort_by_key(|host| host.name.to_lowercase());
    hosts
}

/// The host called `name`, or else `name` taken as an address, so a host can
/// be reached before it is kept.
pub fn find(kept: &[Host], name: &str) -> Result<Host> {
    named(all(kept), name)
}

fn named(hosts: Vec<Host>, name: &str) -> Result<Host> {
    let known = hosts.into_iter().find(|host| host.name == name);
    known.map_or_else(|| checked(Host { name: name.into(), ..Host::default() }), Ok)
}

/// A host as Deck can keep and reach it. A name or an address that `ssh`
/// would read as an option is refused.
pub fn checked(mut host: Host) -> Result<Host> {
    host.name = host.name.trim().to_owned();
    host.address = host.address.trim().to_owned();
    if host.address.is_empty() {
        host.address.clone_from(&host.name);
    }
    if host.name.is_empty() {
        host.name.clone_from(&host.address);
    }
    ensure!(!host.name.is_empty(), "A host needs a name or an address");
    ensure!(host.name.chars().count() <= 64, "That name is too long");
    ensure!(!host.name.chars().any(char::is_control), "A host's name is one line");
    let plain = |text: &str| {
        !text.starts_with('-') && !text.chars().any(|c| c.is_whitespace() || c.is_control())
    };
    ensure!(plain(&host.address), "`{}` is not an address ssh can reach", host.address);
    ensure!(host.port != Some(0), "A port is a number from 1 to 65535");
    host.folder =
        host.folder.map(|folder| folder.trim().to_owned()).filter(|folder| !folder.is_empty());
    Ok(host)
}

impl Host {
    /// The folder something starts in there: the one `typed`, else the one
    /// kept for the host. None is its home.
    #[must_use]
    pub fn folder_for<'a>(&'a self, typed: &'a str) -> Option<&'a str> {
        Some(typed.trim()).filter(|folder| !folder.is_empty()).or(self.folder.as_deref())
    }
}

/// The command that opens the host's own login shell in a pane, in `folder`
/// there, its home when none.
pub fn shell(host: &Host, folder: Option<&str>) -> Result<Launch> {
    let enter = format!("{ENTER} 2>/dev/null; {LOGIN} -l");
    over(host, "-t", folder.map(|folder| remote(&enter, &[folder])))
}

/// The command that runs `command` on the host in a pane, in `folder` there:
/// an agent, found as the host's interactive login shell finds it.
pub fn running(host: &Host, folder: &str, command: &[String]) -> Result<Launch> {
    over(host, "-t", Some(agent_in(folder, command)))
}

/// The command that runs `command` on the host in `folder` there, on pipes
/// with no terminal: an agent as a chat.
pub fn chatting(host: &Host, folder: &str, command: &[String]) -> Result<Launch> {
    over(host, "-T", Some(agent_in(folder, command)))
}

/// What the host runs for an agent: `command` in `folder`, found as its
/// interactive login shell finds it.
fn agent_in(folder: &str, command: &[String]) -> String {
    let line = command.iter().map(|word| quoted(word)).collect::<Vec<_>>().join(" ");
    remote(&format!("{ENTER} || exit; {LOGIN} -lic \"$2\""), &[folder, &line])
}

/// `ssh` to run `command` on the host, with a terminal there (`-t`) or none (`-T`).
fn over(host: &Host, terminal: &str, command: Option<String>) -> Result<Launch> {
    let mut args = options(host)?;
    args.extend([terminal.into(), "--".into(), host.address.clone()]);
    args.extend(command);
    Ok(Launch { folder: home()?, program: program(), args, env: Vec::new() })
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt, path::Path};

    use anyhow::Context;

    use super::*;

    /// The stand-in for `ssh`, in `dir`: it runs what it is given on this
    /// machine.
    pub(super) fn stand_in(dir: &Path) -> Result<String> {
        let program = dir.join("ssh");
        fs::write(&program, include_str!("../../../scripts/stand-ins/ssh"))?;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;
        Ok(program.display().to_string())
    }

    pub(super) fn lab() -> Host {
        Host { name: "lab".into(), address: "me@lab".into(), port: Some(2222), ..Host::default() }
    }

    #[test]
    fn a_configs_host_takes_what_deck_keeps_for_it() {
        let config = Host { name: "lab".into(), config: true, ..Host::default() };
        let kept = [
            Host { folder: Some("~/work".into()), password: true, hidden: true, ..lab() },
            Host { name: "Bench".into(), address: "me@bench".into(), ..Host::default() },
        ];
        let hosts = merged(vec![config, Host { name: "plain".into(), ..Host::default() }], &kept);
        let seen: Vec<_> = hosts
            .iter()
            .map(|host| (host.name.as_str(), host.config, host.password, host.hidden))
            .collect();
        let expected = [
            ("Bench", false, false, false),
            ("lab", true, true, true),
            ("plain", false, false, false),
        ];
        assert_eq!(seen, expected);
        assert_eq!(hosts[1].folder.as_deref(), Some("~/work"));
    }

    #[test]
    fn a_host_is_checked_before_it_is_kept_or_reached() -> Result<()> {
        let folder = Some("  ".into());
        let kept = checked(Host {
            name: " Lab ".into(),
            address: "me@10.0.0.7".into(),
            folder,
            ..Host::default()
        })?;
        assert_eq!(
            (kept.name.as_str(), kept.address.as_str(), kept.folder),
            ("Lab", "me@10.0.0.7", None)
        );
        assert_eq!(checked(Host { address: "me@box".into(), ..Host::default() })?.name, "me@box");
        for wrong in ["-oProxyCommand=x", "a b"] {
            let addressed = Host { name: "x".into(), address: wrong.into(), ..Host::default() };
            assert!(checked(addressed).is_err(), "{wrong:?} passed as an address");
        }
        assert!(checked(Host::default()).is_err());
        assert!(checked(Host { name: "x".into(), port: Some(0), ..Host::default() }).is_err());
        Ok(())
    }

    #[test]
    fn a_host_starts_in_the_folder_typed_else_the_one_kept_for_it() -> Result<()> {
        let kept = Host { folder: Some("~/work".into()), ..lab() };
        assert_eq!(kept.folder_for(" ~/else "), Some("~/else"));
        assert_eq!(kept.folder_for(""), Some("~/work"));
        assert_eq!(lab().folder_for("  "), None);
        // With none typed, the shell enters the folder kept for the host.
        let launch = shell(&kept, kept.folder_for(""))?;
        assert!(launch.args.last().is_some_and(|command| command.ends_with(" deck '~/work'")));
        Ok(())
    }

    #[test]
    fn a_shell_starts_in_its_folder_whatever_shell_reads_the_command() -> Result<()> {
        let plain = shell(&lab(), None)?;
        assert_eq!(plain.args.last().map(String::as_str), Some("me@lab"));
        assert!(plain.args.windows(2).any(|pair| pair == ["-p", "2222"]));
        assert!(plain.args.iter().any(|arg| arg == "ControlPath=~/.ssh/deck-%C"));

        let launch = shell(&lab(), Some("~/it's here"))?;
        let command = launch.args.last().context("no command")?;
        assert!(command.starts_with("exec sh -c '"), "{command}");
        assert!(command.ends_with(r" deck '~/it'\''s here'"), "{command}");

        let agent =
            running(&lab(), "/srv/app", &["claude".into(), "--name".into(), "Fix it".into()])?;
        let command = agent.args.last().context("no command")?;
        assert!(command.ends_with(r" deck /srv/app 'claude --name '\''Fix it'\'''"), "{command}");
        Ok(())
    }
}

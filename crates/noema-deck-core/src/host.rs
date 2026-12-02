//! Machines reached over SSH. Deck runs the person's own `ssh` for all of it,
//! so keys, agents, jump hosts and every option in `~/.ssh/config` work as
//! they do in a terminal. Deck keeps no key, and a password only when the
//! person gives it one, in the Keychain. Nothing is installed on a host: a
//! shell or an agent runs there in a pane, and what Deck asks in the
//! background is a script given to the host's own `sh`.

pub mod monitor;
pub mod secret;

use std::{
    env, fs,
    io::{Read, Write},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

pub use self::secret::{Secret, answer_if_asked};
use crate::{
    agent::{self, Launch, claude},
    chat, pane,
};

/// Seconds a host's shared connection stays open after its last use.
const PERSIST: u32 = 600;
/// Seconds a connection may take to open for a question asked in the background.
const CONNECT: u64 = 8;
/// How long a short question may take in all.
const ANSWER: Duration = Duration::from_secs(CONNECT + 4);
/// How long a stretch of a record may take to come.
const READ: Duration = Duration::from_secs(30);
/// How deep one `ssh` config file may include another.
const INCLUDES: usize = 4;
/// Names a program to run in place of `ssh`.
const SSH: &str = "NOEMA_DECK_SSH";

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
    in_pane(host, folder.map(|folder| remote(&enter, &[folder])))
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

/// `ssh` for a pane on the host, to run `command` there, or the host's login
/// shell when none.
fn in_pane(host: &Host, command: Option<String>) -> Result<Launch> {
    over(host, "-t", command)
}

/// `ssh` to run `command` on the host, with a terminal there (`-t`) or none (`-T`).
fn over(host: &Host, terminal: &str, command: Option<String>) -> Result<Launch> {
    let mut args = options(host)?;
    args.extend([terminal.into(), "--".into(), host.address.clone()]);
    args.extend(command);
    Ok(Launch { folder: home()?, program: program(), args, env: Vec::new() })
}

/// Runs `script` with the host's `sh` over its shared connection and answers
/// with what it printed. It never asks the person for anything: a host that
/// wants a new key accepted, or a password Deck does not keep, answers with
/// an error that says so.
pub fn ask(host: &Host, script: &str, wait: Duration) -> Result<String> {
    ask_through(&program(), host, script, wait)
}

fn ask_through(ssh: &str, host: &Host, script: &str, wait: Duration) -> Result<String> {
    Ok(String::from_utf8_lossy(&ask_bytes(ssh, host, script, wait)?).into_owned())
}

/// What `script` printed on the host, byte for byte.
fn ask_bytes(ssh: &str, host: &Host, script: &str, wait: Duration) -> Result<Vec<u8>> {
    let mut args = options(host)?;
    let timeout = format!("ConnectTimeout={CONNECT}");
    // The password Deck keeps for a host is given once, to whoever opens its
    // connection. A host without one is asked for nothing.
    let offered = secret::offered(host);
    let manner = if offered { "NumberOfPasswordPrompts=1" } else { "BatchMode=yes" };
    args.extend(["-T", "-o", manner, "-o", &timeout, "--", &host.address, "sh"].map(String::from));
    let asking = if offered { secret::asking(&host.name)? } else { Vec::new() };
    let (status, printed, said) = capture(ssh, &args, &asking, Some(script), wait)?;
    if status.success() {
        return Ok(printed);
    }
    let said = String::from_utf8_lossy(&said);
    let why =
        said.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("ssh failed").trim();
    if offered && why.contains("Permission denied") {
        secret::refuse(&host.name);
        bail!("{}", refusal(host));
    }
    let waits = [
        "Permission denied",
        "Host key verification failed",
        "passphrase",
        "Too many authentication",
    ];
    if waits.iter().any(|sign| why.contains(sign)) {
        bail!("{} needs you first: open a terminal on it and sign in", host.name);
    }
    bail!("Could not reach {}: {why}", host.name)
}

/// The title Claude Code keeps on the host for the session `id`: the last
/// name the person gave it there, else the last Claude Code gave. None while
/// it has neither.
pub fn claude_title(host: &Host, id: &str) -> Result<Option<String>> {
    // An ID is all that goes into the script, and it is letters, digits and hyphens.
    ensure!(
        id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
        "`{id}` is not a session's ID"
    );
    let script = format!(
        r#"for f in "${{CLAUDE_CONFIG_DIR:-$HOME/.claude}}"/projects/*/{id}.jsonl; do
  [ -f "$f" ] && grep -a -E '"type":"(custom-title|ai-title)"' "$f" | tail -n 20
done; true"#
    );
    Ok(claude::title_in(&ask(host, &script, Duration::from_secs(10))?))
}

/// Claude Code's record of a session on a host, read a stretch at a time
/// over the host's shared connection, as `tail` and `head` print it there.
pub struct Record {
    ssh: String,
    host: Host,
    path: String,
    len: u64,
}

impl Record {
    /// The record of the session `id` on `host`, as long as it is now, or
    /// none while Claude Code keeps none there.
    pub fn open(host: &Host, id: &str) -> Result<Option<Self>> {
        ensure!(
            id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "`{id}` is not a session's ID"
        );
        let script = format!(
            r#"for f in "${{CLAUDE_CONFIG_DIR:-$HOME/.claude}}"/projects/*/{id}.jsonl; do
  [ -f "$f" ] && {{ wc -c < "$f"; printf '%s\n' "$f"; break; }}
done; true"#
        );
        let ssh = program();
        let found = String::from_utf8_lossy(&ask_bytes(&ssh, host, &script, ANSWER)?).into_owned();
        let mut lines = found.lines();
        let (Some(len), Some(path)) = (lines.next(), lines.next()) else { return Ok(None) };
        let len = len.trim().parse().context("The host did not say how long the record is")?;
        Ok(Some(Self { ssh, host: host.clone(), path: path.to_owned(), len }))
    }
}

impl chat::Stretches for Record {
    fn end(&self) -> u64 {
        self.len
    }

    fn bytes(&mut self, from: u64, to: u64) -> Result<Vec<u8>> {
        let count = to.saturating_sub(from);
        if count == 0 {
            return Ok(Vec::new());
        }
        let script = format!("tail -c +{} {} | head -c {count}", from + 1, quoted(&self.path));
        ask_bytes(&self.ssh, &self.host, &script, READ)
    }
}

/// Opens the host's shared connection with the password Deck keeps for it,
/// so the pane that follows is asked for none. Answers with what to tell the
/// person when the host refused the password; whatever else went wrong, the
/// pane's own `ssh` says.
#[must_use]
pub fn sign_in(host: &Host) -> Option<String> {
    if !secret::offered(host) || connected(host) {
        return None;
    }
    let failed = ask(host, ":", ANSWER).is_err();
    (failed && !secret::offered(host)).then(|| refusal(host))
}

fn refusal(host: &Host) -> String {
    format!("{} refused the password Deck keeps for it", host.name)
}

/// Whether the host's shared connection is open.
#[must_use]
pub fn connected(host: &Host) -> bool {
    control(host, "check")
}

/// Closes the host's shared connection, which ends every pane on the host.
pub fn disconnect(host: &Host) {
    control(host, "exit");
}

/// Reaches the host and says how long that took.
#[must_use]
pub fn probe(host: &Host) -> Probe {
    probe_through(&program(), host)
}

fn probe_through(ssh: &str, host: &Host) -> Probe {
    let began = Instant::now();
    let answer = ask_through(ssh, host, "uname -sm", ANSWER);
    let millis = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
    match answer {
        Ok(system) => {
            Probe { reached: true, millis, system: Some(system.trim().to_owned()), error: None }
        }
        Err(error) => {
            Probe { reached: false, millis, system: None, error: Some(format!("{error:#}")) }
        }
    }
}

/// Changes to the folder given as `$1`, where a leading `~` is the home there.
const ENTER: &str = r#"case "$1" in "~") cd;; "~/"*) cd "$HOME/${1#??}";; *) cd "$1";; esac"#;
/// Becomes the person's own shell there.
const LOGIN: &str = r#"exec "${SHELL:-/bin/sh}""#;

/// One word for the host's shell that runs `script` with `sh` and `words` as
/// its arguments. Whatever shell the person uses there, be it `fish`, reads
/// only `exec sh -c` and quoted words; the script itself is always `sh`'s.
fn remote(script: &str, words: &[&str]) -> String {
    let words: Vec<_> = words.iter().map(|word| quoted(word)).collect();
    format!("exec sh -c {} deck {}", quoted(script), words.join(" "))
}

/// `word` as one word of a shell command, whatever it holds.
fn quoted(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./=:@%+,".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// The options every `ssh` that Deck runs for `host` shares: one connection,
/// opened by whichever comes first and kept ten minutes after its last use,
/// so a second shell, a reading or a listing starts at once and asks for no
/// password again.
fn options(host: &Host) -> Result<Vec<String>> {
    ensure!(!host.address.starts_with('-'), "`{}` is not an address ssh can reach", host.address);
    // The sockets lie in `~/.ssh`, which only the person can open, and whose
    // path is short enough for a socket's name.
    let room = home()?.join(".ssh");
    if !room.exists() {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&room)
            .with_context(|| format!("Create {}", room.display()))?;
    }
    let mut args: Vec<String> = [
        "-o",
        "ControlMaster=auto",
        "-o",
        "ControlPath=~/.ssh/deck-%C",
        "-o",
        &format!("ControlPersist={PERSIST}"),
        "-o",
        "ServerAliveInterval=30",
        "-o",
        "ServerAliveCountMax=3",
    ]
    .map(String::from)
    .into();
    if let Some(port) = host.port {
        args.extend(["-p".into(), port.to_string()]);
    }
    Ok(args)
}

/// Asks the host's shared connection to do `what`: `check` whether it is
/// open, or `exit`. True when it did.
fn control(host: &Host, what: &str) -> bool {
    let Ok(mut args) = options(host) else { return false };
    args.extend(["-O", what, "--", &host.address].map(String::from));
    capture(&program(), &args, &[], None, Duration::from_secs(3))
        .is_ok_and(|(status, ..)| status.success())
}

/// The `ssh` Deck runs: `$NOEMA_DECK_SSH` when set, else the one on the `PATH`.
fn program() -> String {
    agent::program(SSH, "ssh")
}

/// Whether any host may have its shared connection open: whether one of
/// Deck's sockets lies in `~/.ssh`. A stand-in for `ssh` keeps none there,
/// so it is always asked.
#[must_use]
pub fn any_open() -> bool {
    let sockets = || Some(fs::read_dir(env::home_dir()?.join(".ssh")).ok()?.flatten());
    env::var_os(SSH).is_some_and(|ssh| !ssh.is_empty())
        || sockets().is_some_and(|mut entries| {
            entries.any(|entry| entry.file_name().to_string_lossy().starts_with("deck-"))
        })
}

fn home() -> Result<PathBuf> {
    env::home_dir().context("No home directory")
}

/// Runs `ssh` with `args` and `more` in its environment, gives it `input`,
/// and answers with how it ended and what it printed and said, within `wait`. The connection it may leave
/// open behind it must not hold the answer up, so the answer is taken when
/// `ssh` exits, not when its pipes close.
fn capture(
    ssh: &str,
    args: &[String],
    more: &[(String, String)],
    input: Option<&str>,
    wait: Duration,
) -> Result<(ExitStatus, Vec<u8>, Vec<u8>)> {
    let mut command = Command::new(ssh);
    command.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // As in a pane: the login shell's `PATH`, and the agent that holds its keys.
    if let Some(environment) = pane::known_environment() {
        command.env_clear().envs(environment.iter().map(|(name, value)| (name, value)));
    }
    command.envs(more.iter().map(|(name, value)| (name, value)));
    let mut child = command.spawn().context("Run ssh")?;
    if let (Some(mut stdin), Some(input)) = (child.stdin.take(), input) {
        // A host that is not reached reads none of it.
        let _ = stdin.write_all(input.as_bytes());
    }
    let read = |mut pipe: Box<dyn Read + Send>| {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let mut chunk = [0; 16384];
            while let Ok(count @ 1..) = pipe.read(&mut chunk) {
                if sender.send(chunk[..count].to_vec()).is_err() {
                    break;
                }
            }
        });
        receiver
    };
    let printed = read(Box::new(child.stdout.take().context("ssh has no output")?));
    let said = read(Box::new(child.stderr.take().context("ssh has no output")?));
    let until = Instant::now() + wait;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            bail!("The host did not answer in {} seconds", wait.as_secs());
        }
        thread::sleep(Duration::from_millis(10));
    };
    // What was printed before it exited is in the pipe already.
    let rest = |receiver: mpsc::Receiver<Vec<u8>>| {
        let mut bytes = Vec::new();
        while let Ok(chunk) = receiver.recv_timeout(Duration::from_millis(150)) {
            bytes.extend(chunk);
        }
        bytes
    };
    Ok((status, rest(printed), rest(said)))
}

/// The hosts the person's `ssh` config names: every `Host` pattern that is
/// one machine's name, with the `HostName`, `User` and `Port` of its block.
/// Files the config includes are read too.
fn configured() -> Vec<Host> {
    let set =
        env::var_os("NOEMA_DECK_SSH_CONFIG").filter(|file| !file.is_empty()).map(PathBuf::from);
    set.or_else(|| Some(env::home_dir()?.join(".ssh/config")))
        .map_or_else(Vec::new, |file| configured_in(&file))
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
    use std::os::unix::fs::PermissionsExt;

    use tempfile::TempDir;

    use super::*;

    /// The stand-in for `ssh`, in `dir`: it runs what it is given on this
    /// machine.
    fn stand_in(dir: &Path) -> Result<String> {
        let program = dir.join("ssh");
        fs::write(&program, include_str!("../../../scripts/stand-ins/ssh"))?;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;
        Ok(program.display().to_string())
    }

    fn lab() -> Host {
        Host { name: "lab".into(), address: "me@lab".into(), port: Some(2222), ..Host::default() }
    }

    #[test]
    fn a_chat_on_a_host_runs_with_no_terminal_and_its_record_reads_as_one_here() -> Result<()> {
        let dir = TempDir::new()?;
        let ssh = stand_in(dir.path())?;
        let command = claude::chat_on_host(claude::resume_args("abc"));
        assert_eq!(command[..2], ["env", "CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING=true"]);
        let launch = chatting(&lab(), "~/work", &command)?;
        assert!(
            launch.args.iter().any(|arg| arg == "-T") && !launch.args.iter().any(|arg| arg == "-t")
        );
        assert!(
            launch
                .args
                .last()
                .is_some_and(|line| line.contains("stream-json") && line.contains("--resume"))
        );

        // Read a stretch at a time over `ssh`, the record tells what it tells read here.
        let path = dir.path().join("session.jsonl");
        fs::write(&path, include_str!("../../../scripts/stand-ins/chat/claude-record.jsonl"))?;
        let len = fs::metadata(&path)?.len();
        let mut record = Record { ssh, host: lab(), path: path.display().to_string(), len };
        let there = chat::read_in(agent::Agent::Claude, &mut record, None, None, 0)?;
        let here =
            chat::read(agent::Agent::Claude, &chat::Source::from(path.as_path()), None, None, 0)?;
        assert!(!there.events.is_empty());
        assert_eq!(there, here);
        let since = chat::read_in(agent::Agent::Claude, &mut record, Some(there.turn), None, len)?;
        assert!(since.events.is_empty() && since.to == len);
        Ok(())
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
    fn a_kept_password_is_offered_once_and_not_again_when_refused() -> Result<()> {
        let dir = TempDir::new()?;
        let ssh = stand_in(dir.path())?;
        let wait = Duration::from_secs(10);
        // Offered: `ssh` is told to ask Deck for the password, and no terminal.
        let keyed = Host { name: "keyed".into(), password: true, ..lab() };
        let told = ask_through(&ssh, &keyed, "echo $NOEMA_DECK_ASKED $SSH_ASKPASS_REQUIRE", wait)?;
        assert_eq!(told.trim(), "keyed force");
        assert_eq!(ask_through(&ssh, &lab(), "echo [$NOEMA_DECK_ASKED]", wait)?.trim(), "[]");

        // Refused: the person is told, and the next question offers nothing.
        let refusing = dir.path().join("refusing");
        fs::write(
            &refusing,
            "#!/bin/sh\necho 'me@lab: Permission denied (password).' >&2\nexit 255\n",
        )?;
        fs::set_permissions(&refusing, fs::Permissions::from_mode(0o755))?;
        let refusing = refusing.display().to_string();
        let shut = Host { name: "shut".into(), password: true, ..lab() };
        let said = |asked: Result<String>| asked.unwrap_or_else(|error| error.to_string());
        let first = said(ask_through(&refusing, &shut, ":", wait));
        assert_eq!(first, "shut refused the password Deck keeps for it");
        assert!(!secret::offered(&shut) && secret::offered(&keyed));
        let second = said(ask_through(&refusing, &shut, ":", wait));
        assert!(second.contains("needs you first"), "{second}");
        Ok(())
    }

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

    #[test]
    fn a_script_runs_on_the_host_and_a_refusal_says_what_to_do() -> Result<()> {
        let dir = TempDir::new()?;
        let ssh = stand_in(dir.path())?;
        let wait = Duration::from_secs(5);
        assert!(ask_through(&ssh, &lab(), "echo \"on $(uname -s)\"", wait)?.starts_with("on "));
        let reached = probe_through(&ssh, &lab());
        assert!(reached.reached && reached.system.is_some_and(|system| system.contains(' ')));

        let refuse = "echo 'me@lab: Permission denied (publickey).' >&2; exit 255";
        let refused = ask_through(&ssh, &lab(), refuse, wait).err().context("it was reached")?;
        assert!(format!("{refused:#}").contains("open a terminal on it and sign in"));
        let slow = ask_through(&ssh, &lab(), "sleep 5", Duration::from_millis(200));
        assert!(format!("{:#}", slow.err().context("it answered")?).contains("did not answer"));
        Ok(())
    }

    #[test]
    fn a_folder_with_a_tilde_is_entered_from_the_home_there() -> Result<()> {
        let dir = TempDir::new()?;
        fs::create_dir(dir.path().join("it's here"))?;
        let script = format!("{ENTER} && pwd");
        let at = |folder: &str| -> Result<String> {
            let output = Command::new("sh")
                .args(["-c", &script, "deck", folder])
                .env("HOME", dir.path())
                .output()?;
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
        };
        assert!(at("~/it's here")?.ends_with("/it's here"));
        assert_eq!(at("~")?, at(&dir.path().display().to_string())?);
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

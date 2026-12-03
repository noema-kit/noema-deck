//! Running the person's own `ssh`: one shared connection to each host, the
//! options every command takes, a password given when asked, and scripts
//! asked of a host's own `sh` in the background.

use std::{
    env, fs,
    io::{Read, Write},
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    process::{Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};

use super::{Host, Probe, secret};
use crate::{agent, pane};

/// Seconds a host's shared connection stays open after its last use.
const PERSIST: u32 = 600;

/// Seconds a connection may take to open for a question asked in the background.
const CONNECT: u64 = 8;

/// How long a short question may take in all.
pub(super) const ANSWER: Duration = Duration::from_secs(CONNECT + 4);

/// Names a program to run in place of `ssh`.
const SSH: &str = "NOEMA_DECK_SSH";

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
pub(super) fn ask_bytes(ssh: &str, host: &Host, script: &str, wait: Duration) -> Result<Vec<u8>> {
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
pub(super) const ENTER: &str =
    r#"case "$1" in "~") cd;; "~/"*) cd "$HOME/${1#??}";; *) cd "$1";; esac"#;
/// Becomes the person's own shell there.
pub(super) const LOGIN: &str = r#"exec "${SHELL:-/bin/sh}""#;

/// One word for the host's shell that runs `script` with `sh` and `words` as
/// its arguments. Whatever shell the person uses there, be it `fish`, reads
/// only `exec sh -c` and quoted words; the script itself is always `sh`'s.
pub(super) fn remote(script: &str, words: &[&str]) -> String {
    let words: Vec<_> = words.iter().map(|word| quoted(word)).collect();
    format!("exec sh -c {} deck {}", quoted(script), words.join(" "))
}

/// `word` as one word of a shell command, whatever it holds.
pub(super) fn quoted(word: &str) -> String {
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
pub(super) fn options(host: &Host) -> Result<Vec<String>> {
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
pub(super) fn control(host: &Host, what: &str) -> bool {
    let Ok(mut args) = options(host) else { return false };
    args.extend(["-O", what, "--", &host.address].map(String::from));
    capture(&program(), &args, &[], None, Duration::from_secs(3))
        .is_ok_and(|(status, ..)| status.success())
}

/// The `ssh` Deck runs: `$NOEMA_DECK_SSH` when set, else the one on the `PATH`.
pub(super) fn program() -> String {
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

pub(super) fn home() -> Result<PathBuf> {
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

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use tempfile::TempDir;

    use super::*;
    use crate::host::tests::{lab, stand_in};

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
}

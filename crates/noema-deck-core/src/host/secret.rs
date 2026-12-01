//! A host's password. It is kept in the macOS Keychain under the host's name
//! and nowhere else: not in the store, not among a command's arguments, and
//! not in anything the interface is sent. When `ssh` wants it, `ssh` asks a
//! program of Deck's choosing, which is Deck itself started again, and that
//! answers from the Keychain, and only a question that asks for a password.

use std::{
    collections::BTreeSet,
    env, fmt,
    io::{self, Write},
    process::{self, Command, Stdio},
};

use anyhow::{Context, Result, ensure};
use parking_lot::Mutex;
use serde::Deserialize;

use super::Host;
use crate::agent;

/// What the Keychain files Deck's passwords under.
const SERVICE: &str = "Noema Deck SSH";
/// Names the host whose password `ssh` asks this program for.
const ASKED: &str = "NOEMA_DECK_ASKED";
/// Names a program to use in place of the Keychain's own tool.
const TOOL: &str = "NOEMA_DECK_SECURITY";

/// The hosts whose kept password was refused. It is offered to none of them
/// again until it is changed: a host may shut out an address after a few
/// wrong passwords, and the monitor alone asks every two seconds.
static REFUSED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// A password on its way from the interface to the Keychain. Printed, it
/// says nothing of itself.
#[derive(Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret")
    }
}

/// Keeps `password` for the host called `name`, in place of any kept before.
pub fn keep(name: &str, password: &str) -> Result<()> {
    keep_through(&program(), name, password)?;
    REFUSED.lock().remove(name);
    Ok(())
}

fn keep_through(security: &str, name: &str, password: &str) -> Result<()> {
    ensure!(!password.contains(['\n', '\r']), "A password is one line");
    // The tool reads the command from its input, which no other program
    // sees, where a command's arguments are open to every program. The
    // password goes as hex, which the tool gives back as written whatever
    // the password holds; one with other letters it would give back changed.
    let line = format!(
        "add-generic-password -U -s {} -a {} -w {}\n",
        word(SERVICE),
        word(name),
        hex(password)
    );
    let mut tool = Command::new(security)
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("Passwords are kept in the macOS Keychain, which could not be reached")?;
    tool.stdin.take().context("The Keychain takes no input")?.write_all(line.as_bytes())?;
    tool.wait()?;
    ensure!(
        kept_through(security, name).as_deref() == Some(password),
        "The Keychain did not keep the password"
    );
    Ok(())
}

/// The password kept for the host called `name`.
#[must_use]
pub fn kept(name: &str) -> Option<String> {
    kept_through(&program(), name)
}

fn kept_through(security: &str, name: &str) -> Option<String> {
    let found = Command::new(security)
        .args(["find-generic-password", "-s", SERVICE, "-a", name, "-w"])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    found.status.success().then(|| unhex(String::from_utf8_lossy(&found.stdout).trim())).flatten()
}

/// Forgets the password kept for the host called `name`, if there is one.
pub fn forget(name: &str) {
    forget_through(&program(), name);
    REFUSED.lock().remove(name);
}

fn forget_through(security: &str, name: &str) {
    let _ = Command::new(security)
        .args(["delete-generic-password", "-s", SERVICE, "-a", name])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Whether `ssh` is to be given the password kept for `host`.
pub(super) fn offered(host: &Host) -> bool {
    host.password && !REFUSED.lock().contains(&host.name)
}

/// Notes that the password kept for the host called `name` was refused.
pub(super) fn refuse(name: &str) {
    REFUSED.lock().insert(name.to_owned());
}

/// What `ssh` is given so that it asks Deck, started again, for the password
/// of the host called `name`, and asks at a terminal for nothing.
pub(super) fn asking(name: &str) -> Result<Vec<(String, String)>> {
    let deck = env::current_exe().context("Deck cannot find its own program")?;
    let mut pairs = vec![
        ("SSH_ASKPASS", deck.display().to_string()),
        ("SSH_ASKPASS_REQUIRE", "force".into()),
        (ASKED, name.to_owned()),
    ];
    // `ssh` runs in the login shell's environment, which knows no stand-in.
    pairs.extend(env::var(TOOL).ok().map(|tool| (TOOL, tool)));
    Ok(pairs.into_iter().map(|(name, value)| (name.to_owned(), value)).collect())
}

/// Answers `ssh` and exits, when `ssh` started this program to ask for a
/// host's password. Any other question is left unanswered, which `ssh` takes
/// as a no: whether to trust a host it has not met, or the passphrase of a
/// key, is the person's to answer, in a pane.
pub fn answer_if_asked() {
    let Some(name) = env::var(ASKED).ok().filter(|name| !name.is_empty()) else { return };
    let question = env::args().nth(1).unwrap_or_default();
    let answer = for_password(&question).then(|| kept(&name)).flatten();
    if let Some(password) = &answer {
        let _ = writeln!(io::stdout(), "{password}");
    }
    process::exit(i32::from(answer.is_none()));
}

/// Whether `ssh` asks for a password: `me@lab's password:`, or `Password:`
/// from a host that asks in its own words.
fn for_password(question: &str) -> bool {
    let question = question.trim_end().to_lowercase();
    question.ends_with("password:") && !question.contains("passphrase")
}

/// The program that reaches the Keychain: `$NOEMA_DECK_SECURITY` when set,
/// else macOS's own.
fn program() -> String {
    agent::program(TOOL, "/usr/bin/security")
}

/// `text` as one word of a line the Keychain's tool reads.
fn word(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', r"\\").replace('"', "\\\""))
}

fn hex(text: &str) -> String {
    text.bytes().fold(String::new(), |hex, byte| hex + &format!("{byte:02x}"))
}

fn unhex(hex: &str) -> Option<String> {
    let digits = hex.as_bytes();
    let byte = |pair: &[u8]| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok();
    let bytes = digits.chunks(2).map(byte).collect::<Option<Vec<_>>>()?;
    digits.len().is_multiple_of(2).then(|| String::from_utf8(bytes).ok()).flatten()
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt, path::Path};

    use tempfile::TempDir;

    use super::*;

    /// The stand-in for the Keychain's tool, in `dir`: it keeps each password
    /// in a file there.
    fn stand_in(dir: &Path) -> Result<String> {
        let program = dir.join("security");
        fs::write(&program, include_str!("../../../../scripts/stand-ins/security"))?;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;
        Ok(program.display().to_string())
    }

    #[test]
    fn a_password_is_kept_under_its_hosts_name_whatever_either_holds() -> Result<()> {
        let dir = TempDir::new()?;
        let security = stand_in(dir.path())?;
        let (name, password) = (r#"my "lab" \ one"#, "p w\"x\\y 密码 $HOME");
        assert_eq!(kept_through(&security, name), None);
        keep_through(&security, name, password)?;
        assert_eq!(kept_through(&security, name).as_deref(), Some(password));
        // The tool is given hex, and no word of the password itself.
        let written = fs::read_to_string(dir.path().join("kept").join(name))?;
        assert_eq!(unhex(&written).as_deref(), Some(password));
        assert!(written.chars().all(|c| c.is_ascii_hexdigit()));

        keep_through(&security, name, "another")?;
        assert_eq!(kept_through(&security, name).as_deref(), Some("another"));
        forget_through(&security, name);
        assert_eq!(kept_through(&security, name), None);
        assert!(keep_through(&security, name, "two\nlines").is_err());
        Ok(())
    }

    #[test]
    fn only_a_question_for_a_password_is_answered() {
        for question in ["me@lab's password: ", "(me@lab) Password: ", "Password:"] {
            assert!(for_password(question), "{question:?} went unanswered");
        }
        for question in [
            "Enter passphrase for key '/Users/me/.ssh/id_ed25519': ",
            "The authenticity of host 'lab' can't be established.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ",
            "Verification code: ",
            "",
        ] {
            assert!(!for_password(question), "{question:?} was answered with a password");
        }
        assert_eq!(format!("{:?}", Secret("hunter2".into())), "Secret");
    }
}

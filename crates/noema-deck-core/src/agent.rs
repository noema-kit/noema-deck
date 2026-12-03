//! The agents whose sessions Deck arranges, and how each one is run.

pub mod acp;
pub mod antigravity;
pub mod claude;
pub mod codex;

use std::{
    fmt,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    str::FromStr,
};

use anyhow::{Context, Error, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::session::{Session, SessionKey};

/// An agent whose sessions Deck can assign to domains.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    #[default]
    Claude,
    Codex,
    Antigravity,
    /// An agent named in Settings, speaking ACP, whose sessions Deck keeps itself.
    Acp,
}

impl Agent {
    /// Every agent whose own records Deck reads, in the order Deck lists them.
    pub const READ: [Self; 3] = [Self::Claude, Self::Codex, Self::Antigravity];

    /// The name the store and the interface know the agent by.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
            Self::Acp => "acp",
        }
    }
}

impl fmt::Display for Agent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

impl FromStr for Agent {
    type Err = Error;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "claude" => Ok(Self::Claude),
            "codex" => Ok(Self::Codex),
            "antigravity" => Ok(Self::Antigravity),
            "acp" => Ok(Self::Acp),
            other => bail!("Unknown agent `{other}`"),
        }
    }
}

/// A command to run in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub folder: PathBuf,
    pub program: String,
    pub args: Vec<String>,
    /// What the program's environment holds besides the person's own.
    pub env: Vec<(String, String)>,
}

/// Where each agent keeps its sessions.
#[derive(Clone, Debug)]
pub struct Homes {
    /// Claude Code's transcripts, one folder per project.
    pub claude: PathBuf,
    /// Codex's own folder.
    pub codex: PathBuf,
    /// The Antigravity CLI's own folder.
    pub antigravity: PathBuf,
}

impl Homes {
    /// The folders the agents use on this machine.
    pub fn find() -> Result<Self> {
        Ok(Self {
            claude: claude::projects_dir()?,
            codex: codex::home()?,
            antigravity: antigravity::home()?,
        })
    }
}

/// Every agent's sessions, as last read.
#[derive(Default)]
pub struct Listing {
    claude: claude::Listing,
    codex: codex::Listing,
    /// Each agent's sessions as last read in full, in the order of `Agent::READ`.
    kept: [Vec<Session>; 3],
}

impl Listing {
    /// Every agent's sessions, most recent first. An agent whose records
    /// cannot be read now, say mid-update, keeps the sessions last read, so
    /// the others stay listed and Deck still starts.
    pub fn sessions(&mut self, homes: &Homes) -> Vec<Session> {
        let read = [
            self.claude.sessions(&homes.claude),
            self.codex.sessions(&homes.codex),
            antigravity::sessions(&homes.antigravity),
        ];
        for ((agent, kept), listed) in Agent::READ.iter().zip(&mut self.kept).zip(read) {
            match listed {
                Ok(listed) => *kept = listed,
                Err(error) => eprintln!("Read {}'s sessions: {error:#}", agent.name()),
            }
        }
        let mut sessions = self.kept.concat();
        sessions.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.key.cmp(&b.key)));
        sessions
    }

    /// The files a listed session is kept in: Claude Code's transcript with its
    /// sub-agents', each Codex rollout of it, archived or not, or Antigravity's
    /// transcript of the conversation.
    pub fn records(&self, homes: &Homes, key: &SessionKey) -> Result<Vec<PathBuf>> {
        let id = key.id.as_str();
        Ok(match key.agent {
            Agent::Claude => {
                let Some(transcript) = self.claude.transcript(id) else { return Ok(Vec::new()) };
                let mut found = vec![transcript.to_owned()];
                // Sub-agents keep theirs in a folder named after the session.
                crate::records::walk(&transcript.with_extension(""), ".jsonl", 2, &mut found)?;
                found
            }
            Agent::Codex => self.codex.rollouts_of(&homes.codex, id)?,
            Agent::Antigravity => {
                antigravity::transcript(&homes.antigravity, id).into_iter().collect()
            }
            Agent::Acp => Vec::new(),
        })
    }

    /// Names a listed session where its agent keeps names, so the agent shows
    /// the same name. Answers with the name as stored.
    pub fn rename(&self, homes: &Homes, key: &SessionKey, title: &str) -> Result<String> {
        match key.agent {
            Agent::Claude => {
                let transcript =
                    self.claude.transcript(&key.id).context("That session is no longer listed")?;
                claude::rename(transcript, &key.id, title)
            }
            Agent::Codex => codex::rename(&homes.codex, &key.id, title),
            Agent::Antigravity => antigravity::rename(&homes.antigravity, &key.id, title),
            Agent::Acp => bail!("Deck keeps the names of these sessions itself"),
        }
    }
}

/// The command that reopens `session` in its agent's own interface.
pub fn open(session: &Session) -> Result<Launch> {
    match session.key.agent {
        Agent::Claude => claude::open(session),
        Agent::Codex => codex::open(session),
        Agent::Antigravity => antigravity::open(session),
        Agent::Acp => bail!("The agent named in Settings runs this session, as a chat"),
    }
}

/// The command that starts a new session with `agent` in `folder`, for an
/// agent that chooses the session's ID itself. Claude Code takes the ID Deck
/// chooses, so it is started with [`claude::start`].
pub fn start(agent: Agent, folder: &Path) -> Result<Launch> {
    match agent {
        Agent::Claude => bail!("Claude Code takes the ID Deck chooses"),
        Agent::Codex => codex::start(folder),
        Agent::Antigravity => antigravity::start(folder),
        Agent::Acp => bail!("The agent named in Settings starts this session"),
    }
}

/// `launch`, which opens or starts a session of `agent`, as a chat: with no
/// terminal, speaking lines of JSON.
#[must_use]
pub fn as_chat(agent: Agent, launch: Launch) -> Launch {
    match agent {
        Agent::Claude => claude::as_chat(launch),
        Agent::Codex => codex::as_chat(launch),
        Agent::Antigravity => antigravity::as_chat(launch),
        Agent::Acp => launch,
    }
}

/// Fits `agent`'s `launch` to a pane whose terminal is light or dark. Codex
/// asks the terminal for its colours itself.
#[must_use]
pub fn for_pane(agent: Agent, launch: Launch, light: bool) -> Launch {
    match agent {
        Agent::Claude => claude::for_pane(launch, light),
        Agent::Codex | Agent::Acp => launch,
        Agent::Antigravity => antigravity::for_pane(launch, light),
    }
}

/// A title on one line with single spaces, or `None` when nothing is left.
#[must_use]
pub fn clean_title(title: &str) -> Option<String> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then_some(title)
}

/// A name as [`clean_title`] gives it, or an error asking for one.
pub(crate) fn title(title: &str) -> Result<String> {
    clean_title(title).context("Enter a name for the session")
}

/// The folder `session` runs in, which must still be there.
fn session_folder(session: &Session) -> Result<PathBuf> {
    let id = &session.key.id;
    let folder = session.folder.clone().with_context(|| format!("Session {id} has no folder"))?;
    ensure!(folder.is_dir(), "Folder {} of session {id} no longer exists", folder.display());
    Ok(folder)
}

/// Fails unless `folder` is a folder, as something is to start in it.
pub(crate) fn require_folder(folder: &Path) -> Result<()> {
    ensure!(folder.is_dir(), "{} is not a folder", folder.display());
    Ok(())
}

/// The executable `variable` names, else `program` wherever the `PATH` finds it.
pub(crate) fn program(variable: &str, program: &str) -> String {
    let named = std::env::var(variable).ok().filter(|program| !program.is_empty());
    named.unwrap_or_else(|| program.into())
}

/// Adds `record` as a line at the end of `file`, creating it if need be. A
/// file cut off mid-line must not swallow the record.
fn append(file: &Path, record: &serde_json::Value) -> Result<()> {
    let unwritten = || format!("Write {}", file.display());
    let mut file =
        File::options().read(true).append(true).create(true).open(file).with_context(unwritten)?;
    let mut last = [b'\n'];
    if file.metadata()?.len() > 0 {
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
    }
    let lead = if last[0] == b'\n' { "" } else { "\n" };
    file.write_all(format!("{lead}{record}\n").as_bytes()).with_context(unwritten)
}

/// The entries of `dir`, or none when it does not exist.
pub(crate) fn entries(dir: &Path) -> Result<Vec<PathBuf>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    fs::read_dir(dir)
        .with_context(|| format!("Read {}", dir.display()))?
        .map(|entry| Ok(entry?.path()))
        .collect()
}

/// Whether `id` is a UUID written out in full.
fn is_uuid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

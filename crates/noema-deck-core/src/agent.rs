//! The agents whose sessions Deck arranges, and what Deck asks of each.
//!
//! Each agent is a type that implements `Behaviour`: how its sessions are
//! listed and run (`Sessions`), shown as chats (`Chat`), counted
//! (`Usage`) and searched (`Search`). Each part lives in the agent's own
//! folder, as `chat.rs`, `usage.rs` and `search.rs` beside its module, and
//! the code that uses a part knows no agent: `Agent::behaviour` is the one
//! place an agent's name becomes its type.
//!
//! | Agent | Type |
//! | --- | --- |
//! | Claude Code | [`claude::Claude`] |
//! | Codex | [`codex::Codex`] |
//! | Antigravity | [`antigravity::Antigravity`] |
//! | Agents named in Settings, over ACP | [`acp::Acp`] |

pub mod acp;
pub mod antigravity;
pub mod claude;
pub mod codex;
pub(crate) mod records;

use std::{
    fmt,
    fs::{self, File},
    io::{ErrorKind, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    str::FromStr,
};

use anyhow::{Context, Error, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    chat::Chat,
    model::{Session, SessionKey},
    search::Search,
    usage::Usage,
};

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

    /// What the agent does, as its own type does it.
    pub(crate) fn behaviour(self) -> &'static dyn Behaviour {
        match self {
            Self::Claude => &claude::Claude,
            Self::Codex => &codex::Codex,
            Self::Antigravity => &antigravity::Antigravity,
            Self::Acp => &acp::Acp,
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

/// The command that reopens `session` in its agent's own interface.
pub fn open(session: &Session) -> Result<Launch> {
    session.key.agent.behaviour().open(session)
}

/// Everything Deck asks of an agent. An agent has it by having each part.
pub(crate) trait Behaviour: Sessions + Chat + Usage + Search + Sync {}

impl<T: Sessions + Chat + Usage + Search + Sync> Behaviour for T {}

/// How an agent's sessions are found and run.
pub(crate) trait Sessions {
    /// What remembers its sessions as last read, for an agent whose records
    /// Deck reads.
    fn listing(&self) -> Option<Box<dyn Lister>> {
        None
    }
    /// Every file under `home` it keeps sessions in, with its sub-agents' own
    /// when it keeps those apart and `sub_agents` asks for them.
    fn records(&self, _home: &Path, _sub_agents: bool) -> Result<Vec<PathBuf>> {
        Ok(Vec::new())
    }
    /// The command that reopens `session` in the agent's own interface.
    fn open(&self, session: &Session) -> Result<Launch>;
    /// The command that starts a new session in `folder`, under `id` and
    /// `name` where the agent takes them; see [`Sessions::takes_id`].
    fn start(&self, id: &str, folder: &Path, name: Option<&str>) -> Result<Launch>;
    /// Whether a session it starts keeps the ID Deck chose. Another tells its
    /// own once the session has begun.
    fn takes_id(&self) -> bool {
        false
    }
    /// `launch`, which opens or starts a session, as a chat: with no
    /// terminal, speaking lines of JSON.
    fn as_chat(&self, launch: Launch) -> Launch {
        launch
    }
    /// Fits `launch` to a pane whose terminal is light or dark.
    fn for_pane(&self, launch: Launch, _light: bool) -> Launch {
        launch
    }
}

/// An agent's sessions as last read, which lists them again by reading only
/// what changed.
pub(crate) trait Lister: Send {
    /// Every session under `home`, in no order.
    fn sessions(&mut self, home: &Path) -> Result<Vec<Session>>;
    /// The files the listed session `id` is kept in.
    fn records_of(&self, home: &Path, id: &str) -> Result<Vec<PathBuf>>;
    /// Names the listed session `id` the way the agent does, so the agent
    /// shows the same name. Answers with the name as stored.
    fn rename(&self, home: &Path, id: &str, title: &str) -> Result<String>;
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
    /// Each agent whose records Deck reads, with where it keeps them.
    #[must_use]
    pub fn each(&self) -> [(Agent, &Path); 3] {
        [
            (Agent::Claude, &self.claude),
            (Agent::Codex, &self.codex),
            (Agent::Antigravity, &self.antigravity),
        ]
    }

    /// Where `agent` keeps its sessions, unless Deck keeps them.
    #[must_use]
    pub fn of(&self, agent: Agent) -> Option<&Path> {
        self.each().into_iter().find(|(each, _)| *each == agent).map(|(_, home)| home)
    }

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
pub struct Listing {
    /// Each agent whose records Deck reads, with what remembers its sessions
    /// and those it last read in full.
    agents: Vec<(Agent, Box<dyn Lister>, Vec<Session>)>,
}

impl Default for Listing {
    fn default() -> Self {
        let agents = Agent::READ
            .into_iter()
            .filter_map(|agent| Some((agent, agent.behaviour().listing()?, Vec::new())));
        Self { agents: agents.collect() }
    }
}

impl Listing {
    /// Every agent's sessions, most recent first. An agent whose records
    /// cannot be read now, say mid-update, keeps the sessions last read, so
    /// the others stay listed and Deck still starts.
    pub fn sessions(&mut self, homes: &Homes) -> Vec<Session> {
        for (agent, lister, kept) in &mut self.agents {
            let Some(home) = homes.of(*agent) else { continue };
            match lister.sessions(home) {
                Ok(listed) => *kept = listed,
                Err(error) => eprintln!("Read {}'s sessions: {error:#}", agent.name()),
            }
        }
        let mut sessions: Vec<_> =
            self.agents.iter().flat_map(|(_, _, kept)| kept).cloned().collect();
        // Which of two new sessions in one folder is which goes by this order.
        sessions.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.key.cmp(&b.key)));
        sessions
    }

    /// The files a listed session is kept in, none for one Deck keeps itself.
    pub fn records(&self, homes: &Homes, key: &SessionKey) -> Result<Vec<PathBuf>> {
        match self.lister(homes, key.agent) {
            Some((lister, home)) => lister.records_of(home, &key.id),
            None => Ok(Vec::new()),
        }
    }

    /// Names a listed session where its agent keeps names, so the agent shows
    /// the same name. Answers with the name as stored.
    pub fn rename(&self, homes: &Homes, key: &SessionKey, title: &str) -> Result<String> {
        match self.lister(homes, key.agent) {
            Some((lister, home)) => lister.rename(home, &key.id, title),
            None => bail!("Deck keeps the names of these sessions itself"),
        }
    }

    /// What lists `agent`'s sessions, and where it keeps them.
    fn lister<'a>(&'a self, homes: &'a Homes, agent: Agent) -> Option<(&'a dyn Lister, &'a Path)> {
        let (_, lister, _) = self.agents.iter().find(|(each, _, _)| *each == agent)?;
        Some((lister.as_ref(), homes.of(agent)?))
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

/// The entries of `dir` in the order of their names, each with what it is, a
/// link taken as what it leads to, or none when `dir` does not exist. The
/// listing itself says what each entry is, so none is looked at alone.
pub(crate) fn listed(dir: &Path) -> Result<Vec<(PathBuf, fs::FileType)>> {
    let entries = match fs::read_dir(dir) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        read => read.with_context(|| format!("Read {}", dir.display()))?,
    };
    let mut listed = entries
        .map(|entry| {
            let entry = entry?;
            let mut kind = entry.file_type()?;
            if kind.is_symlink()
                && let Ok(target) = fs::metadata(entry.path())
            {
                kind = target.file_type();
            }
            Ok((entry.path(), kind))
        })
        .collect::<Result<Vec<_>>>()?;
    listed.sort_unstable_by(|(a, _), (b, _)| a.file_name().cmp(&b.file_name()));
    Ok(listed)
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

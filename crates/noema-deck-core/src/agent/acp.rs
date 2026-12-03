//! Agents a person names in Settings, each run by a command that speaks the
//! Agent Client Protocol, such as `opencode acp` or `gemini --acp`. Deck
//! cannot read their records, so it keeps their sessions itself, and they
//! run only as chats. `chat` speaks the protocol, for them and for
//! Antigravity.

mod chat;

pub(crate) use self::chat::Live;

use std::path::Path;

use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};

use super::{Agent, Launch, Sessions};
use crate::{
    chat::{Chat, Driver},
    search::Search,
    session::Session,
    usage::Usage,
};

/// An agent named in Settings. Which one a session runs is the session's to
/// say, and the store's to know.
pub struct Acp;

impl Sessions for Acp {
    fn open(&self, _: &Session) -> Result<Launch> {
        bail!("The agent named in Settings runs this session, as a chat")
    }

    fn start(&self, _: &str, _: &Path, _: Option<&str>) -> Result<Launch> {
        bail!("The agent named in Settings starts this session")
    }
}

impl Chat for Acp {
    fn driver(&self, id: Option<&str>, folder: &Path) -> Box<dyn Driver> {
        Box::new(Live::new(Agent::Acp, id, folder))
    }
}

/// It keeps no record Deck reads.
impl Usage for Acp {}

impl Search for Acp {}

/// An agent as named in Settings: what Deck calls it, and the command that
/// runs it, as a shell reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    pub name: String,
    pub command: String,
}

impl Named {
    /// The command that runs the agent in `folder`, by a shell, so that it is
    /// written as the person would type it, as `FOO=1 opencode acp`. The
    /// shell becomes a simple command's program itself.
    pub fn launch(&self, folder: &Path) -> Result<Launch> {
        super::require_folder(folder)?;
        Ok(Launch {
            folder: folder.to_owned(),
            program: "/bin/sh".into(),
            args: vec!["-c".into(), self.command.clone()],
            env: Vec::new(),
        })
    }
}

/// The agents named in `named`, each with a name and a command, and no two
/// of one name.
pub fn clean(named: Vec<Named>) -> Result<Vec<Named>> {
    let mut kept: Vec<Named> = Vec::new();
    for Named { name, command } in named {
        let (name, command) = (name.trim().to_owned(), command.trim().to_owned());
        if name.is_empty() && command.is_empty() {
            continue;
        }
        ensure!(!name.is_empty(), "Name the agent that `{command}` runs");
        ensure!(!command.is_empty(), "Give {name} the command that runs it");
        ensure!(!kept.iter().any(|other| other.name == name), "Two agents are called {name}");
        kept.push(Named { name, command });
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_named_agent_runs_by_the_shell_and_names_are_kept_whole_and_once() -> Result<()> {
        let named =
            |name: &str, command: &str| Named { name: name.into(), command: command.into() };
        let launch = named("OpenCode", "opencode acp").launch(Path::new("/"))?;
        assert_eq!(
            (launch.program.as_str(), launch.args),
            ("/bin/sh", vec!["-c".into(), "opencode acp".into()])
        );
        let kept = clean(vec![named(" Gemini ", " gemini --acp "), named("", "")])?;
        assert_eq!(kept, [named("Gemini", "gemini --acp")]);
        assert!(clean(vec![named("A", "a"), named("A", "b")]).is_err());
        assert!(clean(vec![named("A", "")]).is_err());
        Ok(())
    }
}

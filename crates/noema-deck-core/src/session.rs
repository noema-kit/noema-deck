//! Sessions as Deck sees them.

use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::agent::Agent;

/// The agent's name and the session's own ID. Deck stores nothing else about
/// a session.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SessionKey {
    pub agent: Agent,
    pub id: String,
}

/// A session as read from its agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub key: SessionKey,
    pub title: String,
    /// Folder the session started in. Opening the session runs the agent there.
    pub folder: Option<PathBuf>,
    /// Last activity in Unix seconds.
    pub updated: i64,
    /// The host it runs on, reached over SSH. This machine when none. Deck
    /// itself keeps what it knows of such a session, as it cannot read the
    /// host's records as it reads this machine's.
    pub host: Option<String>,
    /// The agent named in Settings that runs it, for an agent that speaks
    /// ACP. Deck keeps what it knows of such a session too.
    pub acp: Option<String>,
}

impl Session {
    /// Whether Deck keeps what it knows of the session itself.
    #[must_use]
    pub fn kept(&self) -> bool {
        self.host.is_some() || self.acp.is_some()
    }
}

/// `time` in Unix seconds, or 0 for a time before 1970.
pub(crate) fn unix_seconds(time: SystemTime) -> i64 {
    let since = time.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    i64::try_from(since).unwrap_or(0)
}

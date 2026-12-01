//! What the interface can ask of the panes.

use serde::{Deserialize, Serialize};

use super::PaneId;
use crate::{agent::Agent, domain::DomainId, session::SessionKey};

/// A request about a pane.
#[derive(Debug, Deserialize)]
#[serde(tag = "command", content = "args", rename_all = "snake_case")]
pub enum Request {
    /// Open a session in a new pane. Answered with the pane's ID and its
    /// keeper's name.
    Open {
        session: SessionKey,
        rows: u16,
        cols: u16,
        /// Whether the pane's terminal is light, so the agent can match it.
        #[serde(default)]
        light: bool,
        /// The keeper of a pane open when Deck last stopped, found again if it
        /// still runs the session. Answered then with what it kept as `data`.
        #[serde(default)]
        keeper: Option<String>,
    },
    /// Start a new session on a domain, in a new pane. Answered with the pane's
    /// ID, its keeper's name and the session's key.
    Start {
        domain: DomainId,
        /// The agent to run. Claude Code unless given.
        #[serde(default)]
        agent: Agent,
        folder: String,
        /// A name for the session. Optional.
        name: Option<String>,
        /// The host to start it on, over SSH, where `folder` then is.
        #[serde(default)]
        host: Option<String>,
        rows: u16,
        cols: u16,
        #[serde(default)]
        light: bool,
    },
    /// Run the user's own shell in a folder, in a new pane, or where the pane
    /// `beside` works now, as a terminal's new tab starts where the last one
    /// is. Answered with the pane's ID, its keeper's name and the folder.
    Shell {
        folder: String,
        #[serde(default)]
        beside: Option<PaneId>,
        /// The host to open the shell on, over SSH: one Deck knows by name,
        /// or an address. `folder` is then a folder there, or empty for the
        /// one kept for the host.
        #[serde(default)]
        host: Option<String>,
        rows: u16,
        cols: u16,
        /// As for [`Request::Open`].
        #[serde(default)]
        keeper: Option<String>,
    },
    /// Wait for output. Answered with it, and whether the process has ended.
    Read {
        pane: PaneId,
    },
    Write {
        pane: PaneId,
        data: String,
    },
    Resize {
        pane: PaneId,
        rows: u16,
        cols: u16,
    },
    /// Stop the pane's process. The session stays with its agent.
    Close {
        pane: PaneId,
    },
    /// Find which of `paths`, as the pane's text writes them, name a file or a
    /// folder, from where its process works. Answered with each one's full
    /// path, or null.
    Locate {
        pane: PaneId,
        paths: Vec<String>,
    },
    /// Open a link from the pane's text with the system's own handler: a web
    /// address, or a file or folder as `locate` finds it.
    Follow {
        pane: PaneId,
        link: String,
    },
    /// The folder the pane's process works in now, in full. Answered as `folder`.
    Folder {
        pane: PaneId,
    },
}

/// The answer to a [`Request`], holding only what that request asks for.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Reply {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane: Option<PaneId>,
    /// The name of a new or found pane's keeper.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keeper: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exited: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paths: Option<Vec<Option<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Something to tell the person about the pane that opened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

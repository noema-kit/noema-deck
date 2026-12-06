//! What the interface can ask of the panes.

use serde::{Deserialize, Serialize};

use super::PaneId;
use crate::{
    agent::Agent,
    chat::{Answer, Event, Picture},
    model::{DomainId, SessionKey},
};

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
        /// Whether to run the agent as a chat, without a terminal. What it
        /// tells then comes as `events`.
        #[serde(default)]
        chat: bool,
    },
    /// Start a new session on a domain, in a new pane. Answered with the pane's
    /// ID, its keeper's name and the session's key.
    Start(Start),
    /// Run the user's own shell in a folder, in a new pane, or where the pane
    /// `beside` works now, as a terminal's new tab starts where the last one
    /// is. Answered with the pane's ID, its keeper's name and the folder.
    Shell(Shell),
    /// Wait for output. Answered with it, and whether the process has ended.
    Read {
        pane: PaneId,
    },
    /// Tell the agent a chat pane runs what the person typed, with the
    /// pictures that go with it.
    Send {
        pane: PaneId,
        text: String,
        #[serde(default)]
        pictures: Vec<Picture>,
    },
    /// Ask a chat pane's agent to change one of the settings it told of. It
    /// tells the setting again once it has.
    Set {
        pane: PaneId,
        setting: String,
        value: String,
    },
    /// Answer what a chat pane's agent asked.
    Answer {
        pane: PaneId,
        ask: String,
        #[serde(flatten)]
        answer: Answer,
    },
    /// Stop the turn a chat pane's agent is taking. The agent stays.
    Interrupt {
        pane: PaneId,
    },
    /// Stop the work `job` a chat pane's agent runs in the background.
    Halt {
        pane: PaneId,
        job: String,
    },
    /// Put the files a chat pane's agent changed back as they were before the
    /// row `row` the person said. How that went comes as a note.
    Restore {
        pane: PaneId,
        row: String,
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
    /// Run the pane's process on while Deck is away, until it ends or the
    /// pane is closed, or no longer.
    Background {
        pane: PaneId,
        on: bool,
    },
    /// The shells whose keepers still run though no pane holds them and
    /// `known`, the keepers of the panes kept open, does not name. Answered
    /// with `strays`.
    Strays {
        #[serde(default)]
        known: Vec<String>,
    },
    /// Find which of `paths`, as the pane's text writes them, name a file or a
    /// folder, from where its process works. Answered with each one's full
    /// path, or null.
    Locate {
        pane: PaneId,
        paths: Vec<String>,
    },
    /// The ports that the pane's process, and what it started, listen on.
    Served {
        pane: PaneId,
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
    /// Whether the pane's shell waits at its prompt in `folder`, with nothing
    /// it started in front of it. Answered as `prompt`.
    Waits {
        pane: PaneId,
        folder: String,
    },
    /// The agent the pane's shell runs in front of itself in the agent's own
    /// interface, as typed there. Answered as `agent`, with `session` when
    /// the agent notes which it has open or the command names one, and
    /// `light` when its settings say how it draws.
    Typed {
        pane: PaneId,
    },
    /// Stop what the pane's shell runs in front of itself. The shell stays.
    StopTyped {
        pane: PaneId,
    },
    /// Type at the prompt of the pane's shell the command that opens
    /// `session` in its agent's own interface, from the session's folder.
    Retype {
        pane: PaneId,
        session: SessionKey,
    },
}

/// What [`Request::Shell`] opens.
#[derive(Debug, Deserialize)]
pub struct Shell {
    pub folder: String,
    #[serde(default)]
    pub beside: Option<PaneId>,
    /// The host to open the shell on, over SSH: one Deck knows by name, or an
    /// address. `folder` is then a folder there, or empty for the one kept for
    /// the host.
    #[serde(default)]
    pub host: Option<String>,
    pub rows: u16,
    pub cols: u16,
    /// As for [`Request::Open`].
    #[serde(default)]
    pub keeper: Option<String>,
    /// Only find `keeper` again: a shell that has ended opens no new one, and
    /// is answered with no pane.
    #[serde(default)]
    pub kept_only: bool,
}

/// What [`Request::Start`] starts.
#[derive(Debug, Deserialize)]
pub struct Start {
    pub domain: DomainId,
    /// The agent to run. Claude Code unless given.
    #[serde(default)]
    pub agent: Agent,
    pub folder: String,
    /// A name for the session. Optional.
    pub name: Option<String>,
    /// The host to start it on, over SSH, where `folder` then is.
    #[serde(default)]
    pub host: Option<String>,
    /// For an agent named in Settings, its name. Such a session runs as a chat.
    #[serde(default)]
    pub acp: Option<String>,
    pub rows: u16,
    pub cols: u16,
    #[serde(default)]
    pub light: bool,
    /// As for [`Request::Open`].
    #[serde(default)]
    pub chat: bool,
    /// The session the new one forks, as a chat: it holds what came
    /// before the row the person said there.
    #[serde(default)]
    pub fork: Option<Fork>,
}

/// Where a new session forks another: from the row the person said there.
#[derive(Debug, Deserialize)]
pub struct Fork {
    pub session: SessionKey,
    pub row: String,
}

/// The answer to a [`Request`], holding only what that request asks for.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Reply {
    /// What a chat pane's agent told, where a terminal's gives `data`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub events: Option<Vec<Event>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane: Option<PaneId>,
    /// The name of a new or found pane's keeper.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keeper: Option<String>,
    /// Shells no pane holds: each keeper's name and its folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strays: Option<Vec<Stray>>,
    /// Another Deck holds the pane's keeper, so this one opened none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elsewhere: Option<bool>,
    /// The agent a shell runs, as typed there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<Agent>,
    /// Whether that agent draws for a light terminal, by its own settings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exited: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paths: Option<Vec<Option<String>>>,
    /// The ports a pane serves, lowest first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ports: Option<Vec<u16>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Whether a shell waits at its prompt in the folder asked about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<bool>,
    /// Something to tell the person about the pane that opened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A shell whose keeper runs on with no pane to hold it.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Stray {
    pub keeper: String,
    pub folder: String,
}

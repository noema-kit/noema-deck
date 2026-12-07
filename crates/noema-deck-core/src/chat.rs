//! A session as a chat: the same few events whichever agent speaks.
//!
//! Each agent tells its work its own way, and each turns that into
//! [`Event`]s through its `Chat`, in its own `chat.rs`, so whatever draws a
//! chat knows no agent. Deck keeps none of it: the events are read from the
//! agent's own record, and from what its process says next.
//!
//! | Agent | Read from |
//! | --- | --- |
//! | Claude Code | The lines of its record and the frames of its structured mode |
//! | Codex | The events of its rollout and the messages of its app server |
//! | Antigravity | The steps of its transcript, and what it says over ACP |
//!
//! An agent a chat runs is spoken to through its [`Driver`]. The events are
//! in `event`, the reading of a record in `record`, and what the agents'
//! decoders share in `decode`.

mod decode;
mod event;
mod record;

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

#[cfg(test)]
pub(crate) use self::decode::{kept, rows};
pub(crate) use self::{
    decode::{
        Said, answers, asked, clipped, diff, effort_label, line, lines, millis, now, question,
        request_id, whole_lines, word,
    },
    record::compressed,
};
pub use self::{
    event::{
        About, Answer, Ask, Asked, By, Choice, Command, Does, Event, Facts, Fill, Hunk, Item, Job,
        Noted, Offer, Question, Row, Setting, State, Step, Task, Turn,
    },
    record::{Stretches, fork_point, picture, read, read_in},
};
use crate::{agent::Launch, model::SessionKey};

/// A request about a session as a chat.
#[derive(Debug, Deserialize)]
#[serde(tag = "command", content = "args", rename_all = "snake_case")]
pub enum Request {
    /// What a session's record tells. With neither bound, its last turns;
    /// with `before`, the turns that end there; with `from`, everything from
    /// there on, or nothing while the record is no longer than `seen`.
    Read {
        session: SessionKey,
        #[serde(default)]
        from: Option<u64>,
        #[serde(default)]
        before: Option<u64>,
        #[serde(default)]
        seen: u64,
    },
    /// Everything the sub-agent `agent` a session ran keeps in a record of
    /// its own.
    Agent { session: SessionKey, agent: String },
    /// The `nth` picture in what the person said in the row `row`, which lies
    /// at or after `from` in the record.
    Picture {
        session: SessionKey,
        row: String,
        #[serde(default)]
        nth: usize,
        #[serde(default)]
        from: u64,
    },
}

/// What a stretch of a record tells, and where it lies in the record, in
/// bytes; or the picture that was asked for.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Reply {
    pub events: Vec<Event>,
    /// Where the stretch starts. Nothing lies before 0.
    pub from: u64,
    /// Where its last turn starts: where to read from again to follow it.
    pub turn: u64,
    /// Where it ends.
    pub to: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
}

/// A picture in a message: its media type, such as `image/png`, and its
/// bytes in base64.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub kind: String,
    pub data: String,
}

/// A record, after the stretches of others it continues: a fork Codex keeps
/// without copying what it was forked from. Each stretch ends where given, in
/// bytes, and the oldest comes first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    pub path: PathBuf,
    pub bases: Vec<(PathBuf, u64)>,
}

impl From<&Path> for Source {
    fn from(path: &Path) -> Self {
        Self { path: path.to_owned(), bases: Vec::new() }
    }
}

/// An agent a chat runs, as the chat speaks to it: each call answers with
/// the lines to write to the agent, if any.
pub trait Driver: Send {
    /// What the agent is told first, and again by whoever finds it running.
    fn hello(&mut self) -> String;
    /// What the agent printed tells, as far as whole lines of it have come,
    /// and what to tell it back.
    fn take(&mut self, printed: &str) -> (Vec<Event>, String);
    /// What the keeper of an agent found running kept of what it printed
    /// tells. The agent was greeted, and its session opened, before Deck let
    /// it go, though what it answered then may be gone from what was kept.
    fn found(&mut self, kept: &str) -> Vec<Event> {
        self.take(kept).0
    }
    /// What the agent said that was no message, as it says why it stopped.
    fn said(&self) -> Option<String>;
    /// What the person typed, with the pictures that go with it, and what is
    /// told at once: a send the agent cannot take ends as a failed turn.
    fn send(&mut self, text: &str, pictures: &[Picture]) -> (String, Vec<Event>);
    /// Asks to change the setting `name` to `value`, and tells what the agent
    /// runs with now where that is known at once.
    fn set(&mut self, name: &str, value: &str) -> Result<(String, Vec<Event>)>;
    /// Stops the turn the agent is taking.
    fn stop(&mut self) -> String;
    /// Answers the ask `id`, which is then asked no more, and tells what is
    /// known at once, such as the questions with their answers.
    fn answer(&mut self, id: &str, answer: Answer) -> Result<(String, Vec<Event>)>;
    /// The ID of a new session, once the agent has chosen it, told once.
    fn started(&mut self) -> Option<String> {
        None
    }
    /// Stops the work `job` the agent runs in the background.
    fn halt(&mut self, job: &str) -> Result<String> {
        bail!("This agent runs no background work to stop: {job}")
    }
    /// Puts the files the agent changed back as they were before the row
    /// `row`, which the person said, and tells how that went as a note.
    fn restore(&mut self, row: &str) -> Result<String> {
        bail!("This agent cannot put files back as they were before {row}")
    }
    /// The session's title, where the agent gives one, told once each time it changes.
    fn titled(&mut self) -> Option<String> {
        None
    }
    /// Whether the rows it tells are its record's, under the same IDs, so
    /// that what it told before is told again when it is found running.
    fn retells(&self) -> bool {
        true
    }
}

/// How an agent's sessions show as chats: read from its record, and spoken
/// to as it runs.
pub(crate) trait Chat {
    /// What reads its record, a line at a time and in order.
    fn decoder(&self) -> Box<dyn Decode> {
        Box::new(|_: &str| Vec::new())
    }
    /// The driver for a chat on the session `id`, or on a new one in
    /// `folder`, where the agent chooses the ID.
    fn driver(&self, id: Option<&str>, folder: &Path) -> Box<dyn Driver>;
    /// The `nth` picture of the row `row`, if `line` of its record holds it.
    fn picture(&self, _line: &str, _row: &str, _nth: usize) -> Option<Picture> {
        None
    }
    /// Where a fork from the row `row` holds, as [`fork_point`] finds it in
    /// the lines of `record`; none when the record no longer holds the row.
    fn fork_point(&self, _record: &[u8], _row: &str) -> Result<Option<Point>> {
        bail!("This agent cannot fork a conversation")
    }
    /// The driver of a new chat forking the session `parent` at `point`,
    /// with what `launch` is given to resume `parent` that far.
    fn fork(&self, _parent: &str, _point: Point, _launch: &mut Launch) -> Result<Box<dyn Driver>> {
        bail!("This agent cannot fork a conversation")
    }
    /// The thread the record `record` continues, and where in that thread's
    /// record it does, for a record that holds only what came after.
    fn base(&self, _record: &Path) -> Result<Option<(String, u64)>> {
        Ok(None)
    }
    /// The record a sub-agent `id` of the session recorded in `record` keeps.
    fn sub_agent(&self, _record: &Path, id: &str) -> Result<PathBuf> {
        bail!("No sub-agent is called {id}")
    }
    /// The files `record` says the agent wrote, as it names them.
    fn written(&self, _record: &Path) -> Vec<PathBuf> {
        Vec::new()
    }
}

/// Reads one agent's lines in order, remembering what a later line completes.
pub(crate) trait Decode {
    fn read(&mut self, line: &str) -> Vec<Event>;
}

impl<F: FnMut(&str) -> Vec<Event>> Decode for F {
    fn read(&mut self, line: &str) -> Vec<Event> {
        self(line)
    }
}

/// Where a fork holds, as [`fork_point`] finds it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub last: Option<String>,
    /// Settings by name, such as the model, as a [`Driver`] is asked to set them.
    pub ran: Vec<(String, String)>,
}

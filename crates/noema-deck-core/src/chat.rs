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
//! An agent a chat runs is spoken to through its [`Driver`].

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use chrono::DateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    agent::{Agent, Launch},
    session::SessionKey,
};

/// The most of a step's output that is passed on, in characters.
pub(crate) const OUTPUT: usize = 4000;
/// How far back a first reading looks for a turn's start, in bytes, and the
/// furthest it looks when none is nearer.
const NEAR: u64 = 1 << 20;
const FAR: u64 = 64 << 20;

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

/// What one line of a record tells, where the line starts, and whether a turn starts with it.
struct Line {
    at: u64,
    turn: bool,
    events: Vec<Event>,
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
    /// Answers the ask `id`, which is then asked no more.
    fn answer(&mut self, id: &str, answer: Answer) -> Result<String>;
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

/// Reads a stretch of `agent`'s record, as [`Request::Read`] asks.
pub fn read(
    agent: Agent,
    record: &Source,
    from: Option<u64>,
    before: Option<u64>,
    seen: u64,
) -> Result<Reply> {
    // A record Codex compressed has gone idle, and does not grow.
    if let Some(from) = from.filter(|_| compressed(&record.path)) {
        return Ok(reply(Vec::new(), from, seen.max(from)));
    }
    read_in(agent, &mut Record::open(record)?, from, before, seen)
}

/// A record kept anywhere, to be read a stretch at a time: on this machine,
/// or on a host.
pub trait Stretches {
    /// Where it ends: how long it is, in bytes.
    fn end(&self) -> u64;
    /// The bytes between `from` and `to`.
    fn bytes(&mut self, from: u64, to: u64) -> Result<Vec<u8>>;
}

/// Reads a stretch of `file`, `agent`'s record, as [`Request::Read`] asks. A
/// first reading starts at a turn, so that what shows is whole, and looks
/// further back for one only when none is near.
pub fn read_in(
    agent: Agent,
    file: &mut dyn Stretches,
    from: Option<u64>,
    before: Option<u64>,
    seen: u64,
) -> Result<Reply> {
    let end = file.end();
    if let Some(from) = from.filter(|from| *from <= end) {
        let grown = end > seen;
        let lines = if grown { stretch(agent, file, from, end)? } else { Vec::new() };
        return Ok(reply(lines, from, end));
    }
    let to = before.map_or(end, |before| before.min(end));
    let mut span = NEAR;
    loop {
        let start = to.saturating_sub(span);
        let lines = stretch(agent, file, start, to)?;
        // The first line of a stretch that starts mid-record is the rest of one.
        let whole = lines.iter().skip(usize::from(start > 0));
        let cut = match whole.clone().find(|line| line.turn) {
            _ if start == 0 => 0,
            Some(line) => line.at,
            None if span < FAR => {
                span *= 4;
                continue;
            }
            None => whole.clone().next().map_or(to, |line| line.at),
        };
        return Ok(reply(lines.into_iter().filter(|line| line.at >= cut).collect(), cut, to));
    }
}

fn reply(lines: Vec<Line>, from: u64, to: u64) -> Reply {
    let turn = lines.iter().rev().find(|line| line.turn).map_or(from, |line| line.at);
    let events = lines.into_iter().flat_map(|line| line.events).collect();
    Reply { events, from, turn, to, picture: None }
}

/// The picture `agent`'s record holds, as [`Request::Picture`] asks. A
/// chat's events only count a message's pictures, each of which may be
/// megabytes, and one is read when it is to be shown.
pub fn picture(agent: Agent, record: &Source, row: &str, nth: usize, from: u64) -> Result<Picture> {
    let chat = agent.behaviour();
    let mut file = Record::open(record)?;
    let bytes = file.bytes(from, file.end())?;
    let found = lines(&bytes).find_map(|line| chat.picture(line, row, nth));
    found.context("The record no longer holds that picture")
}

/// Where a fork of the session `record` holds, from the row `row` the person
/// said on: what the agent takes to resume it only that far, or none when
/// nothing came before the row; and what the session ran with by then,
/// where its record says.
pub fn fork_point(agent: Agent, record: &Source, row: &str) -> Result<Point> {
    let mut file = Record::open(record)?;
    let bytes = file.bytes(0, file.end())?;
    let Some(point) = agent.behaviour().fork_point(&bytes, row)? else {
        bail!(if row.is_empty() {
            "The session has nothing to fork yet"
        } else {
            "The record no longer holds that message"
        })
    };
    Ok(point)
}

/// Where a fork holds, as [`fork_point`] finds it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub last: Option<String>,
    /// Settings by name, such as the model, as a [`Driver`] is asked to set them.
    pub ran: Vec<(String, String)>,
}

/// The whole lines `rest` holds once `printed` joins it, each with its end,
/// leaving a line not yet finished in `rest`. The rest moves once, however
/// many lines there are, as an agent's replay can hold thousands.
pub(crate) fn whole_lines(rest: &mut String, printed: &str) -> Vec<String> {
    rest.push_str(printed);
    let Some(end) = rest.rfind('\n') else { return Vec::new() };
    let lines = rest[..=end].split_inclusive('\n').map(str::to_owned).collect();
    rest.drain(..=end);
    lines
}

/// The lines of `bytes` that are text.
pub(crate) fn lines(bytes: &[u8]) -> impl Iterator<Item = &str> {
    bytes.split(|byte| *byte == b'\n').filter_map(|line| std::str::from_utf8(line).ok())
}

/// The text `value` holds under `key`, or none.
pub(crate) fn word(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

/// A time written as RFC 3339, in milliseconds since 1970.
pub(crate) fn millis(at: &Value) -> Option<u64> {
    let at = DateTime::parse_from_rfc3339(at.as_str()?).ok()?;
    u64::try_from(at.timestamp_millis()).ok()
}

/// `value` as a line to an agent.
pub(crate) fn line(value: &Value) -> String {
    format!("{value}\n")
}

/// A request's ID as an ask names it: JSON-RPC allows a number or a string.
pub(crate) fn request_id(id: &Value) -> String {
    id.as_str().map_or_else(|| id.to_string(), str::to_owned)
}

/// Whether Codex compressed the record at `path`.
pub(crate) fn compressed(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "zst")
}

/// A record to read stretches of: a file, read where asked, or one Codex
/// compressed, read whole.
enum Record {
    File(File, u64),
    Whole(Vec<u8>),
}

impl Record {
    /// A record continuing others is read whole, after what it continues.
    fn open(source: &Source) -> Result<Self> {
        let mut bytes = Vec::new();
        for (base, end) in &source.bases {
            let mut stretch = Self::file(base)?;
            bytes.extend(stretch.bytes(0, *end)?);
        }
        let own = Self::file(&source.path)?;
        Ok(match own {
            Self::File(..) if source.bases.is_empty() => own,
            mut own => {
                bytes.extend(own.bytes(0, own.end())?);
                Self::Whole(bytes)
            }
        })
    }

    fn file(path: &Path) -> Result<Self> {
        let unread = || format!("Read {}", path.display());
        let file = File::open(path).with_context(unread)?;
        if compressed(path) {
            let mut bytes = Vec::new();
            zstd::Decoder::new(file)?.read_to_end(&mut bytes).with_context(unread)?;
            return Ok(Self::Whole(bytes));
        }
        let end = file.metadata()?.len();
        Ok(Self::File(file, end))
    }
}

impl Stretches for Record {
    fn end(&self) -> u64 {
        match self {
            Self::File(_, end) => *end,
            Self::Whole(bytes) => bytes.len() as u64,
        }
    }

    fn bytes(&mut self, from: u64, to: u64) -> Result<Vec<u8>> {
        match self {
            Self::File(file, _) => {
                let mut bytes = Vec::new();
                file.seek(SeekFrom::Start(from))?;
                file.take(to.saturating_sub(from)).read_to_end(&mut bytes)?;
                Ok(bytes)
            }
            Self::Whole(bytes) => {
                let at = |place: u64| usize::try_from(place).unwrap_or(usize::MAX).min(bytes.len());
                Ok(bytes[at(from)..at(to).max(at(from))].to_vec())
            }
        }
    }
}

/// What the lines of `file` between `from` and `to` tell, read in order.
fn stretch(agent: Agent, file: &mut dyn Stretches, from: u64, to: u64) -> Result<Vec<Line>> {
    let bytes = file.bytes(from, to)?;
    let mut decoder = agent.behaviour().decoder();
    let mut at = from;
    let mut lines = Vec::new();
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        let events = std::str::from_utf8(line).map(|line| decoder.read(line)).unwrap_or_default();
        let turn = events.iter().any(|event| {
            matches!(
                event,
                Event::Item(Item { row: Row::Said { by: By::You, .. }, within: None, .. })
            )
        });
        lines.push(Line { at, turn, events });
        at += line.len() as u64;
    }
    Ok(lines)
}

/// What a chat shows next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// A row, new or changed. A row keeps its ID, and one told again replaces
    /// what was told before.
    Item(Item),
    /// Text added to a row still being written.
    More { id: String, text: String },
    /// The agent waits for the person.
    Ask(Ask),
    /// A turn ended.
    Turn(Turn),
    /// What the agent says of itself, as far as that is new.
    Facts(Facts),
}

/// One row of a chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Item {
    pub id: String,
    /// The step of the sub-agent that made it, when one did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub within: Option<String>,
    /// When it was told, in milliseconds since 1970, where the agent says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
    #[serde(flatten)]
    pub row: Row,
}

/// What a row is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "row", rename_all = "snake_case")]
pub enum Row {
    /// What the person or the agent said, as Markdown, and how many pictures
    /// came with it.
    Said {
        by: By,
        text: String,
        #[serde(skip_serializing_if = "none")]
        pictures: usize,
    },
    /// What the agent thought, and for how many milliseconds once that is known.
    Thought { text: String, took: Option<u64> },
    /// A tool the agent called.
    Step(Step),
    /// Something that happened to the conversation itself, in the agent's
    /// own words where it says.
    Note {
        note: Noted,
        #[serde(skip_serializing_if = "String::is_empty")]
        text: String,
    },
    /// The agent's list of what it is to do, told whole.
    Tasks { tasks: Vec<Task> },
}

impl Step {
    /// A step of `tool` that runs, not yet told anything more of.
    pub(crate) fn running(tool: &str) -> Self {
        Self {
            tool: tool.to_owned(),
            does: Does::Other,
            title: String::new(),
            state: State::Running,
            took: None,
            input: String::new(),
            output: String::new(),
            cut: false,
            path: None,
            line: None,
            hunks: Vec::new(),
            agent: None,
            pictures: 0,
        }
    }
}

impl Row {
    /// A note in no words of the agent's own.
    #[must_use]
    pub fn note(note: Noted) -> Self {
        Self::Note { note, text: String::new() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    You,
    Agent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Noted {
    /// What came before was summarised to make room.
    Compacted,
    /// The person stopped the turn.
    Stopped,
    /// The agent could not go on.
    Failed,
    /// The agent nears a limit of the person's plan, or reached it.
    Limit,
    /// The files were put back as they were before a message; the text names them.
    Restored,
}

/// One thing on the agent's list of what it is to do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Task {
    pub text: String,
    pub state: State,
}

/// A tool the agent called, and what came of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Step {
    /// The agent's own name for the tool.
    pub tool: String,
    pub does: Does,
    /// What it did, in a line: a command's own description, a path, a pattern.
    pub title: String,
    pub state: State,
    /// How many milliseconds it ran, once it ended and the agent says when.
    pub took: Option<u64>,
    /// What it was given: a command, else its input as JSON.
    pub input: String,
    /// What it answered, cut at 4,000 characters.
    pub output: String,
    /// Whether `output` was cut.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
    /// The file it concerns, and the line where it names one.
    pub path: Option<String>,
    pub line: Option<u64>,
    /// What an edit changed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hunks: Vec<Hunk>,
    /// The sub-agent it handed work to, where that keeps a record of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// How many pictures it answered with, such as a screenshot, which
    /// [`picture`] reads from the record under the step's ID.
    #[serde(skip_serializing_if = "none")]
    pub pictures: usize,
}

/// What kind of work a step is, whatever the agent calls its tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Does {
    Read,
    Edit,
    Run,
    Search,
    Fetch,
    /// Hands work to a sub-agent.
    Agent,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Not begun: a task still to do.
    Pending,
    Running,
    Done,
    Failed,
}

/// A stretch of a file an edit changed: where it starts before and after, and
/// its lines, each led by a space, `-` or `+`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Hunk {
    pub old: u64,
    pub new: u64,
    pub lines: Vec<String>,
}

/// Something the agent waits for the person to answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Ask {
    /// What the answer goes back under.
    pub id: String,
    /// The step it is about.
    pub step: Option<String>,
    #[serde(flatten)]
    pub about: About,
}

/// What an ask asks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub enum About {
    /// May the agent use this tool? `what` is the tool's own word on the
    /// call, such as the file's name, and `always` what the agent proposes
    /// to be allowed from now on, when it proposes something.
    Allow { tool: String, what: String, always: Option<String> },
    /// Questions, each with choices.
    Question { questions: Vec<Question> },
    /// A plan to approve before the agent acts on it, as Markdown.
    Plan { plan: String },
}

/// What the person answers an ask.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Answer {
    /// Yes, this once.
    Allow,
    /// Yes, and from now on what the agent proposed.
    Always,
    /// No, with what to do instead, if the person said.
    Deny {
        #[serde(default)]
        note: String,
    },
    /// What was chosen or typed for each question, in the questions' order.
    Choices { choices: Vec<Vec<String>> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Question {
    pub text: String,
    pub choices: Vec<Choice>,
    /// Whether several choices may be taken.
    pub many: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub label: String,
    pub detail: String,
}

/// How a turn ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Turn {
    pub failed: bool,
}

/// What an agent that runs says of itself. Only what it tells anew is held.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Facts {
    /// What a person may change of it, every one told whole.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<Setting>,
    /// The commands it takes, typed after a `/`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commands: Option<Vec<Command>>,
    /// How much of its context the conversation takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<Fill>,
    /// What it runs in the background, every one told.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jobs: Option<Vec<Job>>,
}

/// How many tokens of its context window the conversation takes, where the
/// agent says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fill {
    pub used: u64,
    pub window: u64,
}

/// Work the agent runs in the background, which the person may stop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Job {
    pub id: String,
    pub title: String,
    pub does: Does,
}

/// Something of an agent a person may change: its model, how hard it
/// thinks, what it asks leave for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Setting {
    /// What a change of it is asked under.
    pub name: String,
    /// What a person reads it as.
    pub label: String,
    /// The value in use, once the agent says.
    pub now: Option<String>,
    pub choices: Vec<Offer>,
}

impl Setting {
    pub(crate) fn new(name: &str, label: &str, now: Option<String>, choices: Vec<Offer>) -> Self {
        Self { name: name.to_owned(), label: label.to_owned(), now, choices }
    }
}

/// A value a setting may take.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub value: String,
    pub label: String,
    pub detail: String,
}

impl Offer {
    pub(crate) fn new(value: &str, label: &str, detail: &str) -> Self {
        Self { value: value.to_owned(), label: label.to_owned(), detail: detail.to_owned() }
    }
}

/// A command of the agent's own, or a skill.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Command {
    pub name: String,
    /// What it takes after its name, as the agent writes it.
    pub hint: String,
    pub detail: String,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "Serde hands a field by reference")]
fn none(count: &usize) -> bool {
    *count == 0
}

/// One of the agent's questions, with its choices, of which `many` may be taken.
pub(crate) fn question(asked: &Value, many: bool) -> Question {
    let options = asked["options"].as_array().into_iter().flatten();
    Question {
        text: word(asked, "question"),
        choices: options
            .map(|option| Choice {
                label: word(option, "label"),
                detail: word(option, "description"),
            })
            .collect(),
        many,
    }
}

/// What an agent said of trouble: the last few lines of it, the oldest first.
#[derive(Default)]
pub(crate) struct Said(Vec<String>);

impl Said {
    pub(crate) fn keep(&mut self, said: &str) {
        if said.trim().is_empty() {
            return;
        }
        self.0.push(said.trim().to_owned());
        let over = self.0.len().saturating_sub(4);
        self.0.drain(..over);
    }

    pub(crate) fn told(&self) -> Option<String> {
        (!self.0.is_empty()).then(|| self.0.join("\n"))
    }
}

/// An effort level as a person reads it.
pub(crate) fn effort_label(level: &str) -> String {
    let mut letters = level.chars();
    match (level, letters.next()) {
        ("xhigh", _) => "Extra high".into(),
        (_, Some(first)) => first.to_uppercase().chain(letters).collect(),
        _ => String::new(),
    }
}

/// What an edit told as the text before and after it changed, as one hunk
/// from the first line that differs to the last, with a few lines around.
pub(crate) fn diff(old: &str, new: &str) -> Vec<Hunk> {
    const AROUND: usize = 3;
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let tail = (old[head..].iter().rev().zip(new[head..].iter().rev()))
        .take_while(|(a, b)| a == b)
        .count();
    let (gone, came) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    if gone.is_empty() && came.is_empty() {
        return Vec::new();
    }
    let from = head.saturating_sub(AROUND);
    let after = &old[old.len() - tail..][..tail.min(AROUND)];
    let lines = (old[from..head].iter().map(|line| format!(" {line}")))
        .chain(gone.iter().map(|line| format!("-{line}")))
        .chain(came.iter().map(|line| format!("+{line}")))
        .chain(after.iter().map(|line| format!(" {line}")))
        .collect();
    let start = from as u64 + 1;
    vec![Hunk { old: start, new: start, lines }]
}

/// `text` cut at the most a step's output passes on, and whether it was cut.
pub(crate) fn clipped(text: &str) -> (String, bool) {
    match text.char_indices().nth(OUTPUT) {
        Some((end, _)) => (text[..end].to_owned(), true),
        None => (text.to_owned(), false),
    }
}

/// The rows `events` leave on screen: each as last told, where first told,
/// with the text added to it since.
#[cfg(test)]
pub(crate) fn rows(events: &[Event]) -> Vec<Item> {
    let mut rows: Vec<Item> = Vec::new();
    for event in events {
        match event {
            Event::Item(item) => match rows.iter_mut().find(|row| row.id == item.id) {
                Some(row) => *row = item.clone(),
                None => rows.push(item.clone()),
            },
            Event::More { id, text } => {
                let row = rows.iter_mut().find(|row| &row.id == id).expect("more of a row told");
                if let Row::Said { text: told, .. } | Row::Thought { text: told, .. } = &mut row.row
                {
                    told.push_str(text);
                }
            }
            _ => {}
        }
    }
    rows
}

/// The lines kept in `frames` that went `way`: "in" to the agent or "out" of it.
#[cfg(test)]
pub(crate) fn kept(frames: &str, way: &str) -> Result<Vec<Value>> {
    let mut kept = Vec::new();
    for line in frames.lines() {
        let frame: Value = serde_json::from_str(line)?;
        if frame["way"] == way {
            kept.push(frame["line"].clone());
        }
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use serde_json::json;

    use super::*;

    #[test]
    fn an_event_is_written_flat_with_its_kind_named() -> Result<()> {
        let step = Step {
            tool: "Bash".into(),
            does: Does::Run,
            title: "Show the notes".into(),
            state: State::Done,
            took: Some(40),
            input: "cat notes.txt".into(),
            output: "first line".into(),
            cut: false,
            path: None,
            line: None,
            hunks: vec![Hunk { old: 1, new: 1, lines: vec!["+alpha".into()] }],
            agent: None,
            pictures: 0,
        };
        let item = Item { id: "toolu_1".into(), within: None, at: None, row: Row::Step(step) };
        assert_eq!(
            serde_json::to_value(Event::Item(item))?,
            json!({
                "event": "item", "id": "toolu_1", "row": "step", "tool": "Bash", "does": "run",
                "title": "Show the notes", "state": "done", "took": 40, "input": "cat notes.txt",
                "output": "first line", "path": null, "line": null,
                "hunks": [{ "old": 1, "new": 1, "lines": ["+alpha"] }],
            })
        );
        let ask = Ask {
            id: "r1".into(),
            step: Some("toolu_1".into()),
            about: About::Allow { tool: "Edit".into(), what: "notes.txt".into(), always: None },
        };
        assert_eq!(
            serde_json::to_value(Event::Ask(ask))?,
            json!({ "event": "ask", "id": "r1", "step": "toolu_1", "ask": "allow", "tool": "Edit", "what": "notes.txt", "always": null })
        );
        let answer: Answer =
            serde_json::from_value(json!({ "answer": "deny", "note": "Use the other file" }))?;
        assert_eq!(answer, Answer::Deny { note: "Use the other file".into() });
        Ok(())
    }

    /// What the person and the agent said in `reply`, in order.
    fn said_in(reply: &Reply) -> Vec<&str> {
        fn text(event: &Event) -> Option<&str> {
            match event {
                Event::Item(Item { row: Row::Said { text, .. }, .. }) => Some(text),
                _ => None,
            }
        }
        reply.events.iter().filter_map(text).collect()
    }

    #[test]
    fn a_record_is_read_from_its_end_a_turn_at_a_time_and_followed_as_it_grows() -> Result<()> {
        let dir = tempfile::TempDir::new()?;
        let record = dir.path().join("session.jsonl");
        let you = |n: u8| {
            format!(
                r#"{{"type":"user","uuid":"u{n}","message":{{"role":"user","content":"Ask {n}"}}}}"#
            )
        };
        let agent = |n: u8| {
            format!(
                r#"{{"type":"assistant","message":{{"id":"m{n}","content":[{{"type":"text","text":"Answer {n}"}}]}}}}"#
            )
        };
        // After each turn lies more than a first reading looks through at once.
        let other = format!(r#"{{"type":"attachment","pad":"{}"}}"#, "x".repeat(3 << 20));
        let turns: Vec<String> = (1..=3).flat_map(|n| [you(n), agent(n), other.clone()]).collect();
        std::fs::write(&record, turns.join("\n") + "\n")?;

        let last = read(Agent::Claude, &record.as_path().into(), None, None, 0)?;
        assert_eq!(said_in(&last), ["Ask 3", "Answer 3"]);
        assert_eq!((last.turn, last.to), (last.from, std::fs::metadata(&record)?.len()));
        let before = read(Agent::Claude, &record.as_path().into(), None, Some(last.from), 0)?;
        assert_eq!((said_in(&before), before.to), (vec!["Ask 2", "Answer 2"], last.from));
        let first = read(Agent::Claude, &record.as_path().into(), None, Some(before.from), 0)?;
        assert_eq!((said_in(&first), first.from), (vec!["Ask 1", "Answer 1"], 0));

        // Nothing is read again until the record grows, and then its last turn is told whole.
        let same = read(Agent::Claude, &record.as_path().into(), Some(last.turn), None, last.to)?;
        assert_eq!((same.events.len(), same.from, same.to), (0, last.turn, last.to));
        let mut grown = std::fs::OpenOptions::new().append(true).open(&record)?;
        std::io::Write::write_all(&mut grown, (agent(4) + "\n" + &you(5) + "\n").as_bytes())?;
        let more = read(Agent::Claude, &record.as_path().into(), Some(last.turn), None, last.to)?;
        assert_eq!(said_in(&more), ["Ask 3", "Answer 3", "Answer 4", "Ask 5"]);
        assert!(more.turn > last.turn && more.to > last.to);
        // A record shorter than where it was followed from is read from its end again.
        std::fs::write(&record, you(6) + "\n")?;
        assert_eq!(
            said_in(&read(
                Agent::Claude,
                &record.as_path().into(),
                Some(more.turn),
                None,
                more.to
            )?),
            ["Ask 6"]
        );
        Ok(())
    }

    #[test]
    fn a_picture_is_read_from_the_record_when_asked_for() -> Result<()> {
        let dir = tempfile::TempDir::new()?;
        let record = dir.path().join("session.jsonl");
        let image = |data: &str| json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": data } });
        let said = |uuid: &str, blocks: serde_json::Value| {
            json!({ "type": "user", "uuid": uuid, "message": { "role": "user", "content": blocks } })
                .to_string()
        };
        let first =
            said("u1", json!([{ "type": "text", "text": "Two" }, image("b25l"), image("dHdv")]));
        let second = said("u2", json!([image("dGhyZWU=")]));
        std::fs::write(&record, format!("{first}\n{second}\n"))?;

        let found = picture(Agent::Claude, &record.as_path().into(), "u1", 1, 0)?;
        assert_eq!((found.kind.as_str(), found.data.as_str()), ("image/png", "dHdv"));
        // Only what lies from where the chat has read is looked through.
        let from = first.len() as u64 + 1;
        assert_eq!(
            picture(Agent::Claude, &record.as_path().into(), "u2", 0, from)?.data,
            "dGhyZWU="
        );
        assert!(picture(Agent::Claude, &record.as_path().into(), "u1", 0, from).is_err());
        assert!(picture(Agent::Claude, &record.as_path().into(), "u2", 1, 0).is_err());
        let events = read(Agent::Claude, &record.as_path().into(), None, None, 0)?.events;
        let counted: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                Event::Item(Item { row: Row::Said { pictures, .. }, .. }) => Some(*pictures),
                _ => None,
            })
            .collect();
        assert_eq!(counted, [2, 1]);
        Ok(())
    }

    #[test]
    fn long_output_is_cut_between_characters() {
        let long = "é".repeat(OUTPUT + 1);
        let (kept, cut) = clipped(&long);
        assert!(cut);
        assert_eq!(kept.chars().count(), OUTPUT);
        assert_eq!(clipped("short"), ("short".to_owned(), false));
    }

    #[test]
    fn a_fork_is_read_after_the_stretch_of_the_record_it_continues() -> Result<()> {
        let dir = tempfile::TempDir::new()?;
        let said = |id: &str, text: &str| {
            json!({ "type": "event_msg", "payload": { "type": "item_completed", "item":
                { "type": "UserMessage", "id": id, "content": [{ "type": "text", "text": text }] } } })
            .to_string()
                + "\n"
        };
        let (parent, fork) = (dir.path().join("parent.jsonl"), dir.path().join("fork.jsonl"));
        let kept = said("m1", "First") + &said("m2", "Second");
        std::fs::write(&parent, kept.clone() + &said("m3", "Left behind"))?;
        std::fs::write(&fork, said("m4", "Forked"))?;
        let source = Source { path: fork, bases: vec![(parent, kept.len() as u64)] };
        let all = read(Agent::Codex, &source, Some(0), None, 0)?;
        assert_eq!(said_in(&all), ["First", "Second", "Forked"]);
        assert_eq!(all.to, (kept.len() + said("m4", "Forked").len()) as u64);
        Ok(())
    }
}

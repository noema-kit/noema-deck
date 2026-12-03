//! Agents that speak the [Agent Client Protocol](https://agentclientprotocol.com)
//! as chats, such as `agy acp`: JSON-RPC, a line each way.
//!
//! | Message | Becomes |
//! | --- | --- |
//! | `session/update`: `user_message_chunk`, `agent_message_chunk`, `agent_thought_chunk` | What was said or thought: a row begun, and text added to it |
//! | `tool_call`, `tool_call_update` | A step, told whole each time |
//! | `plan` | The task list |
//! | `available_commands_update` | Its commands |
//! | `current_mode_update`, `config_option_update` | What it runs with |
//! | `usage_update` | How full the context is |
//! | `session/request_permission` | An ask |
//! | The answer to `session/prompt` | The turn's end, with a note when it was stopped or cut short |
//!
//! Messages and thoughts are numbered as they come: one goes on until
//! something else is told, or until the agent names another by `messageId`. The person's own message is told by
//! [`Live`] as it is sent, as an agent does not repeat it. An agent whose
//! record Deck reads resumes its session with `session/resume`, and its rows
//! are not the record's; one whose record Deck cannot read replays it with
//! `session/load`.
//!
//! Read from protocol version 1 and `agy` 1.5.21, which also names each
//! call's tool and gives its arguments as its transcript keeps them, so
//! [`super::antigravity`] reads its task list and its tools' output.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use super::{
    About, Answer, Ask, By, Command, Does, Driver, Event, Facts, Fill, Item, Noted, Offer, Picture,
    Row, Setting, State, Step, Task, Turn, antigravity, clipped, diff,
};
use crate::agent::Agent;

/// Reads what an agent tells of a session, an update at a time.
pub struct Decoder {
    agent: Agent,
    /// The row being written, a message or a thought, by the update that
    /// writes it and its ID.
    open: Option<(String, String)>,
    /// Counts the rows numbered here, and the prompts sent.
    rows: u64,
    prompts: u64,
    /// Each tool call told, as its row, which its updates change.
    calls: HashMap<String, Item>,
}

impl Decoder {
    #[must_use]
    pub fn new(agent: Agent) -> Self {
        Self { agent, open: None, rows: 0, prompts: 0, calls: HashMap::new() }
    }

    /// What `update`, a `session/update`'s, tells, as told at `at`.
    pub fn read(&mut self, update: &Value, at: Option<u64>) -> Vec<Event> {
        let kind = update["sessionUpdate"].as_str().unwrap_or_default();
        match kind {
            "user_message_chunk" | "agent_message_chunk" | "agent_thought_chunk" => {
                self.chunk(kind, update, at)
            }
            "tool_call" | "tool_call_update" => {
                self.open = None;
                self.call(update, at).into_iter().collect()
            }
            "plan" => {
                self.open = None;
                let entries = update["entries"].as_array().into_iter().flatten();
                let tasks = entries.map(|entry| Task {
                    text: word(entry, "content"),
                    state: state(entry["status"].as_str()),
                });
                let id = format!("plan:{}", self.prompts);
                let row = Row::Tasks { tasks: tasks.collect() };
                vec![Event::Item(Item { id, within: None, at, row })]
            }
            "available_commands_update" => {
                let listed = update["availableCommands"].as_array().into_iter().flatten();
                let commands = listed.map(|command| Command {
                    name: word(command, "name"),
                    hint: word(&command["input"], "hint"),
                    detail: word(command, "description"),
                });
                vec![Event::Facts(Facts { commands: Some(commands.collect()), ..Facts::default() })]
            }
            "usage_update" => {
                let (Some(used), Some(window)) = (update["used"].as_u64(), update["size"].as_u64())
                else {
                    return Vec::new();
                };
                let context = Some(Fill { used, window });
                vec![Event::Facts(Facts { context, ..Facts::default() })]
            }
            _ => Vec::new(),
        }
    }

    /// A new prompt begins: what was being written is done.
    fn begin(&mut self) {
        self.open = None;
        self.prompts += 1;
    }

    /// A new ID for a row of `kind`.
    fn number(&mut self, kind: &str) -> String {
        self.rows += 1;
        format!("{kind}:{}", self.rows)
    }

    /// A piece of a message or a thought: a new row, or more of the one being
    /// written. Pieces of one message share its ID where the agent gives one.
    fn chunk(&mut self, kind: &str, update: &Value, at: Option<u64>) -> Vec<Event> {
        let content = &update["content"];
        let text = word(content, "text");
        let picture = usize::from(content["type"] == "image");
        let (prefix, row) = match kind {
            "user_message_chunk" => ("you", Row::Said { by: By::You, text, pictures: picture }),
            "agent_message_chunk" => ("said", Row::Said { by: By::Agent, text, pictures: 0 }),
            _ => ("thought", Row::Thought { text, took: None }),
        };
        let named = update["messageId"].as_str().map(|message| format!("{prefix}:{message}"));
        if let Some((open, id)) = &self.open
            && open == kind
            && named.as_ref().is_none_or(|named| named == id)
        {
            let (Row::Said { text, .. } | Row::Thought { text, .. }) = row else {
                return Vec::new();
            };
            let more = Event::More { id: id.clone(), text };
            return if picture > 0 { Vec::new() } else { vec![more] };
        }
        let id = named.unwrap_or_else(|| self.number(prefix));
        self.open = Some((kind.to_owned(), id.clone()));
        vec![Event::Item(Item { id, within: None, at, row })]
    }

    /// A tool call, begun or changed, as it stands now.
    fn call(&mut self, update: &Value, at: Option<u64>) -> Option<Event> {
        let id = update["toolCallId"].as_str()?;
        let name = update["name"].as_str();
        if let Some(row) = name.and_then(|name| antigravity::tasks(name, &update["rawInput"])) {
            return Some(Event::Item(Item { id: id.to_owned(), within: None, at, row }));
        }
        let made = self.calls.entry(id.to_owned()).or_insert_with(|| Item {
            id: id.to_owned(),
            within: None,
            at,
            row: Row::Step(begun()),
        });
        let begun_at = made.at;
        let Row::Step(step) = &mut made.row else { return None };
        if let Some(kind) = update["kind"].as_str() {
            step.does = does(kind);
            kind.clone_into(&mut step.tool);
        }
        if let Some(name) = name {
            name.clone_into(&mut step.tool);
        }
        if let Some(title) = update["title"].as_str() {
            title.clone_into(&mut step.title);
        }
        if let Some(place) = update["locations"].get(0) {
            step.path = place["path"].as_str().map(str::to_owned);
            step.line = place["line"].as_u64();
        }
        if !update["rawInput"].is_null() {
            step.input = input(&update["rawInput"]);
        }
        let status = update["status"].as_str();
        let ended = matches!(status, Some("completed" | "failed"));
        if let Some(content) = update["content"].as_array() {
            let diffs = content.iter().filter(|part| part["type"] == "diff");
            let hunks: Vec<_> = diffs
                .flat_map(|part| {
                    diff(part["oldText"].as_str().unwrap_or_default(), &word(part, "newText"))
                })
                .collect();
            if !hunks.is_empty() {
                step.hunks = hunks;
            }
            let texts = content.iter().filter_map(|part| part["content"]["text"].as_str());
            let text = texts.collect::<Vec<_>>().join("\n");
            if !text.is_empty() {
                (step.output, step.cut) = clipped(&text);
            }
        }
        if status.is_some() {
            step.state = state(status);
        }
        if ended && self.agent == Agent::Antigravity {
            // Its output is headed with when it began and ended, and a command's exit code.
            let output = step.output.clone();
            antigravity::answered(step, &output, status == Some("failed"));
        }
        if ended && step.took.is_none() {
            step.took = at.zip(begun_at).map(|(now, begun)| now.saturating_sub(begun));
        }
        Some(Event::Item(made.clone()))
    }
}

/// A step not yet told anything of.
fn begun() -> Step {
    Step {
        tool: String::new(),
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

/// What kind of work a tool call of ACP's `kind` is.
fn does(kind: &str) -> Does {
    match kind {
        "read" => Does::Read,
        "edit" | "delete" | "move" => Does::Edit,
        "search" => Does::Search,
        "execute" => Does::Run,
        "fetch" => Does::Fetch,
        _ => Does::Other,
    }
}

/// A call's or a task's state, as ACP words it.
fn state(status: Option<&str>) -> State {
    match status {
        Some("completed") => State::Done,
        Some("failed") => State::Failed,
        Some("in_progress") => State::Running,
        _ => State::Pending,
    }
}

/// What a call was given: a command, else its input as JSON.
fn input(raw: &Value) -> String {
    let command = ["command", "CommandLine", "cmd"].iter().find_map(|key| match &raw[key] {
        Value::String(command) => Some(command.clone()),
        Value::Array(parts) => {
            Some(parts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
        }
        _ => None,
    });
    command.or_else(|| raw.as_str().map(str::to_owned)).unwrap_or_else(|| raw.to_string())
}

fn word(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

/// Now, in milliseconds since 1970.
fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

fn line(value: &Value) -> String {
    format!("{value}\n")
}

/// A request's ID as an ask's: the same, as text.
fn request_id(id: &Value) -> String {
    id.as_str().map_or_else(|| id.to_string(), str::to_owned)
}

/// An agent speaking ACP as its chat runs it: the session it works in, the
/// prompt it answers, what it asks, and what it runs with.
pub struct Live {
    decoder: Decoder,
    /// The start of a line whose end is still to come.
    rest: String,
    /// The session, once known, and the folder it works in.
    session: Option<String>,
    folder: PathBuf,
    /// Whether Deck reads the session's record, so that the agent need not
    /// replay it, and what it replays is not told. An agent named in Settings
    /// keeps none Deck reads.
    recorded: bool,
    /// The title to tell, and whether the session has one: what the agent
    /// calls it, else the first words a new one was told.
    title: Option<String>,
    named: bool,
    /// How far the session is opened, and what waits for it to be.
    opened: Opened,
    waiting: Vec<(String, String, Value)>,
    /// Why the session could not be opened, after which what is sent fails at once.
    unopened: Option<String>,
    /// Whether the session is new, and its ID has yet to be handed on.
    new: bool,
    /// When the prompt it answers was sent, and whether the agent has told
    /// anything of it; and what was sent meanwhile.
    since: Option<(u64, bool)>,
    queued: Vec<(String, Vec<Value>)>,
    /// What Deck tells of its own doing, told before what the agent says next.
    told: Vec<Event>,
    /// What it asked and nobody has answered, by the ask's ID: the request's
    /// own ID and the options it offered.
    asks: HashMap<String, (Value, Vec<Value>)>,
    /// What it said of trouble, the oldest first.
    said: Vec<String>,
    /// The mode the session is to run in: Auto, which asks only before what
    /// cannot be undone, as every session Deck opens of an agent it knows
    /// does. An agent named in Settings keeps its own.
    mode: Option<&'static str>,
    /// What it offers to change: its options, or else its modes and models.
    options: Vec<Value>,
    modes: Value,
    models: Value,
    /// Counts requests, so that each has its own ID.
    asked: u64,
}

impl Live {
    /// The chat of `agent`'s session `id`, or of a new one in `folder`.
    #[must_use]
    pub fn new(agent: Agent, id: Option<&str>, folder: &Path) -> Self {
        Self {
            decoder: Decoder::new(agent),
            rest: String::new(),
            session: id.map(str::to_owned),
            folder: folder.to_owned(),
            recorded: agent != Agent::Acp,
            title: None,
            named: id.is_some(),
            opened: Opened::Not,
            waiting: Vec::new(),
            unopened: None,
            new: id.is_none(),
            since: None,
            queued: Vec::new(),
            told: Vec::new(),
            asks: HashMap::new(),
            said: Vec::new(),
            mode: (agent == Agent::Antigravity).then_some("auto"),
            options: Vec::new(),
            modes: Value::Null,
            models: Value::Null,
            asked: 0,
        }
    }

    /// The line that asks `method` with `params`, under an ID that names what
    /// it asks, as its answer names only the ID.
    fn request(&mut self, method: &str, name: &str, params: &Value) -> String {
        self.asked += 1;
        let id = format!("{name}:{}", self.asked);
        line(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
    }

    /// The line that asks `method` of the session, or nothing until the
    /// session is ready, when it is asked.
    fn of_session(&mut self, method: &str, name: &str, mut params: Value) -> String {
        let Some(session) = self.session.clone().filter(|_| self.opened == Opened::Ready) else {
            self.waiting.push((method.to_owned(), name.to_owned(), params));
            return String::new();
        };
        params["sessionId"] = session.into();
        self.request(method, name, &params)
    }

    /// Sends `text` with `blocks`, telling the person's row, or keeps them
    /// for when the prompt the agent answers ends.
    fn prompt(&mut self, text: String, blocks: Vec<Value>) -> String {
        if self.since.is_some() {
            self.queued.push((text, blocks));
            return String::new();
        }
        self.decoder.begin();
        if !(self.recorded || self.named) {
            self.named = true;
            self.title = text.lines().find(|line| !line.trim().is_empty()).map(|line| {
                let line = line.trim();
                line.char_indices().nth(60).map_or(line, |(end, _)| &line[..end]).to_owned()
            });
        }
        let at = now();
        self.since = Some((at, false));
        let pictures = blocks.iter().filter(|block| block["type"] == "image").count();
        let id = self.decoder.number("you");
        let row = Row::Said { by: By::You, text, pictures };
        self.told.push(Event::Item(Item { id, within: None, at: Some(at), row }));
        self.of_session("session/prompt", "prompt", json!({ "prompt": blocks }))
    }

    /// What a message of the agent tells, and what to tell it back.
    fn heard(&mut self, frame: &Value, events: &mut Vec<Event>) -> String {
        let method = frame["method"].as_str();
        let id = &frame["id"];
        match method {
            Some("session/update") => {
                let update = &frame["params"]["update"];
                let replaying = self.opened == Opened::Loading;
                let told = self.decoder.read(update, (!replaying).then(now));
                // A thought, or a message of blank text, as Gemini may end with, is no word.
                let worded = match update["sessionUpdate"].as_str() {
                    Some("agent_thought_chunk") => false,
                    Some("agent_message_chunk") => {
                        !word(&update["content"], "text").trim().is_empty()
                    }
                    _ => true,
                };
                if let Some((_, said)) = &mut self.since {
                    *said |= worded
                        && told
                            .iter()
                            .any(|event| matches!(event, Event::Item(_) | Event::More { .. }));
                }
                if !(replaying && self.recorded) {
                    events.extend(told);
                }
                let changed = match update["sessionUpdate"].as_str() {
                    Some("current_mode_update") => {
                        // Modes told as anything but a map hold no mode to change.
                        if let Some(modes) = self.modes.as_object_mut() {
                            modes.insert("currentModeId".into(), update["currentModeId"].clone());
                        }
                        if let Some(mode) =
                            self.options.iter_mut().find(|option| option["id"] == "mode")
                        {
                            mode["currentValue"] = update["currentModeId"].clone();
                        }
                        true
                    }
                    Some("config_option_update") => {
                        self.options =
                            update["configOptions"].as_array().cloned().unwrap_or_default();
                        true
                    }
                    Some("session_info_update") if !self.recorded => {
                        if let Some(title) = update["title"].as_str() {
                            (self.title, self.named) = (Some(title.to_owned()), true);
                        }
                        false
                    }
                    _ => false,
                };
                if changed {
                    events.push(Event::Facts(Facts {
                        settings: self.settings(),
                        ..Facts::default()
                    }));
                }
            }
            Some("session/request_permission") if !id.is_null() => {
                let params = &frame["params"];
                let call = &params["toolCall"];
                // The call is told as it stands now, an edit's change with it.
                let step = self.decoder.call(call, Some(now()));
                let (tool, what) = match &step {
                    Some(Event::Item(Item { row: Row::Step(step), .. })) => asked_of(step),
                    _ => (word(call, "title"), String::new()),
                };
                events.extend(step);
                let options = params["options"].as_array().cloned().unwrap_or_default();
                let always = options.iter().find(|option| option["kind"] == "allow_always");
                let about =
                    About::Allow { tool, what, always: always.map(|option| word(option, "name")) };
                let ask = Ask {
                    id: request_id(id),
                    step: call["toolCallId"].as_str().map(str::to_owned),
                    about,
                };
                self.asks.insert(ask.id.clone(), (id.clone(), options));
                events.push(Event::Ask(ask));
            }
            // A request Deck does not answer is refused, so the agent never waits on it.
            Some(method) if !id.is_null() => {
                let error = json!({ "code": -32601, "message": format!("Noema Deck does not answer {method}") });
                return line(&json!({ "jsonrpc": "2.0", "id": id, "error": error }));
            }
            Some(_) => {}
            None => return self.answered(frame, events),
        }
        String::new()
    }

    /// What the agent answered one of Deck's requests tells.
    fn answered(&mut self, frame: &Value, events: &mut Vec<Event>) -> String {
        let name = frame["id"].as_str().and_then(|id| id.split(':').next()).unwrap_or_default();
        let result = &frame["result"];
        if let Some(error) = frame["error"]["message"].as_str() {
            self.complain(error);
            return match name {
                "session" => {
                    self.unopen(error, events);
                    String::new()
                }
                "prompt" => {
                    events.extend(self.fails(error));
                    self.next()
                }
                _ => String::new(),
            };
        }
        match name {
            "hello" => return self.open(&result["agentCapabilities"], events),
            "session" => {
                self.session =
                    result["sessionId"].as_str().map(str::to_owned).or(self.session.take());
                // What it replayed is told, and was no turn of its own.
                if self.opened == Opened::Loading && !self.recorded {
                    events.push(Event::Turn(Turn { failed: false, took: 0 }));
                }
                self.opened = Opened::Ready;
                self.options = result["configOptions"].as_array().cloned().unwrap_or_default();
                self.modes = result["modes"].clone();
                self.models = result["models"].clone();
                // It goes into its mode before it is told anything.
                let mut back = String::new();
                if let Some(mode) = self.mode.filter(|mode| {
                    self.settings().iter().any(|setting| {
                        setting.name == "mode"
                            && setting.now.as_deref() != Some(mode)
                            && setting.choices.iter().any(|choice| choice.value == *mode)
                    })
                }) && let Ok((line, _)) = self.set("mode", mode)
                {
                    back += &line;
                }
                events.push(Event::Facts(Facts { settings: self.settings(), ..Facts::default() }));
                for (method, name, params) in std::mem::take(&mut self.waiting) {
                    back += &self.of_session(&method, &name, params);
                }
                return back;
            }
            "prompt" => {
                // An agent may end a turn it could not take with no word of why.
                let quiet = self.since.is_some_and(|(_, said)| !said);
                let cut = match result["stopReason"].as_str() {
                    Some("cancelled") => Some((Noted::Stopped, "")),
                    Some("refusal") => Some((Noted::Failed, "The agent refused to go on")),
                    Some("max_tokens") => {
                        Some((Noted::Failed, "The turn reached the most tokens it may take"))
                    }
                    Some("max_turn_requests") => {
                        Some((Noted::Failed, "The turn reached the most requests it may make"))
                    }
                    _ if quiet => Some((Noted::Failed, "The agent ended its turn without a word")),
                    _ => None,
                };
                if let Some((note, text)) = cut {
                    let id = self.decoder.number("note");
                    let row = Row::Note { note, text: text.to_owned() };
                    events.push(Event::Item(Item { id, within: None, at: Some(now()), row }));
                }
                events.push(Event::Turn(Turn { failed: false, took: self.ended() }));
                return self.next();
            }
            "config" => {
                if let Some(options) = result["configOptions"].as_array() {
                    self.options.clone_from(options);
                    events.push(Event::Facts(Facts {
                        settings: self.settings(),
                        ..Facts::default()
                    }));
                }
            }
            _ => {}
        }
        String::new()
    }

    /// Opens the session, as far as the agent can: resumed where Deck reads
    /// its record, else loaded, which replays it; or a new one.
    fn open(&mut self, can: &Value, events: &mut Vec<Event>) -> String {
        let params = json!({ "cwd": self.folder, "mcpServers": [] });
        let Some(id) = self.session.clone() else {
            return self.request("session/new", "session", &params);
        };
        let mut params = params;
        params["sessionId"] = id.into();
        if self.recorded && can["sessionCapabilities"]["resume"].is_object() {
            return self.request("session/resume", "session", &params);
        }
        if can["loadSession"] == true {
            self.opened = Opened::Loading;
            return self.request("session/load", "session", &params);
        }
        let cannot = "This agent cannot open a session again";
        self.complain(cannot);
        self.unopen(cannot, events);
        String::new()
    }

    /// The session could not be opened: what waits for it is dropped, and
    /// what is sent from now on fails at once.
    fn unopen(&mut self, said: &str, events: &mut Vec<Event>) {
        self.unopened = Some(said.to_owned());
        self.waiting.clear();
        self.queued.clear();
        events.extend(self.fails(said));
    }

    /// The prompt the agent answered, if any, has failed: a note says why, in
    /// the agent's words, and the turn ends.
    fn fails(&mut self, said: &str) -> Vec<Event> {
        let id = self.decoder.number("note");
        let row = Row::Note { note: Noted::Failed, text: said.to_owned() };
        let note = Event::Item(Item { id, within: None, at: Some(now()), row });
        vec![note, Event::Turn(Turn { failed: true, took: self.ended() })]
    }

    /// Sends what waited for the prompt's end.
    fn next(&mut self) -> String {
        if self.queued.is_empty() {
            return String::new();
        }
        let (text, blocks) = self.queued.remove(0);
        self.prompt(text, blocks)
    }

    /// The prompt the agent answered has ended: how long it took, and what it asked goes.
    fn ended(&mut self) -> u64 {
        self.asks.clear();
        self.decoder.begin();
        self.since.take().map_or(0, |(since, _)| now().saturating_sub(since))
    }

    /// Keeps what the agent said of trouble, the last few lines of it.
    fn complain(&mut self, said: &str) {
        if said.trim().is_empty() {
            return;
        }
        self.said.push(said.trim().to_owned());
        let over = self.said.len().saturating_sub(4);
        self.said.drain(..over);
    }

    /// What a person may change of the agent, with what each is now: its
    /// options, or its mode and model.
    fn settings(&self) -> Vec<Setting> {
        let offer = |value: &str, label: &str, detail: &str| Offer {
            value: value.to_owned(),
            label: label.to_owned(),
            detail: detail.to_owned(),
        };
        if !self.options.is_empty() {
            let selects = self.options.iter().filter(|option| option["type"] == "select");
            return selects
                .map(|option| {
                    let listed = option["options"].as_array().into_iter().flatten();
                    // Options may come in groups, each with options of its own.
                    let flat = listed.flat_map(|entry| match entry["options"].as_array() {
                        Some(grouped) => grouped.iter().collect(),
                        None => vec![entry],
                    });
                    Setting {
                        name: word(option, "id"),
                        label: word(option, "name"),
                        now: option["currentValue"].as_str().map(str::to_owned),
                        choices: flat
                            .map(|entry| {
                                offer(
                                    &word(entry, "value"),
                                    &word(entry, "name"),
                                    &word(entry, "description"),
                                )
                            })
                            .collect(),
                    }
                })
                .collect();
        }
        let mut settings = Vec::new();
        if let Some(modes) = self.modes["availableModes"].as_array() {
            settings.push(Setting {
                name: "mode".into(),
                label: "Mode".into(),
                now: self.modes["currentModeId"].as_str().map(str::to_owned),
                choices: modes
                    .iter()
                    .map(|mode| {
                        offer(&word(mode, "id"), &word(mode, "name"), &word(mode, "description"))
                    })
                    .collect(),
            });
        }
        if let Some(models) = self.models["availableModels"].as_array() {
            settings.push(Setting {
                name: "model".into(),
                label: "Model".into(),
                now: self.models["currentModelId"].as_str().map(str::to_owned),
                choices: models
                    .iter()
                    .map(|model| {
                        offer(
                            &word(model, "modelId"),
                            &word(model, "name"),
                            &word(model, "description"),
                        )
                    })
                    .collect(),
            });
        }
        settings
    }
}

/// How far a session is opened: not yet, loading as the agent replays it, or
/// ready for prompts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Opened {
    Not,
    Loading,
    Ready,
}

/// What an ask for leave names: the kind of work, and the file's name or
/// the call's own title.
fn asked_of(step: &Step) -> (String, String) {
    let kind = match step.does {
        Does::Read => "Read",
        Does::Edit => "Edit",
        Does::Run => "Run",
        Does::Search => "Search",
        Does::Fetch => "Fetch",
        Does::Agent => "Agent",
        Does::Other => step.tool.as_str(),
    };
    let file = step.path.as_deref().filter(|_| matches!(step.does, Does::Read | Does::Edit));
    let what = file.map_or(step.title.as_str(), |path| path.rsplit('/').next().unwrap_or(path));
    (kind.to_owned(), what.to_owned())
}

impl Driver for Live {
    /// An agent found running again was greeted before, and has nothing more to say of itself.
    fn hello(&mut self) -> String {
        if self.opened == Opened::Ready {
            return String::new();
        }
        let client = json!({ "name": "noema-deck", "title": "Noema Deck", "version": env!("CARGO_PKG_VERSION") });
        let can =
            json!({ "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false });
        let params =
            json!({ "protocolVersion": 1, "clientCapabilities": can, "clientInfo": client });
        self.request("initialize", "hello", &params)
    }

    fn take(&mut self, printed: &str) -> (Vec<Event>, String) {
        let (mut events, mut back) = (std::mem::take(&mut self.told), String::new());
        for line in super::whole_lines(&mut self.rest, printed) {
            match serde_json::from_str::<Value>(&line) {
                Ok(frame) => back += &self.heard(&frame, &mut events),
                Err(_) if line.trim().is_empty() => {}
                Err(_) => self.complain(&line),
            }
        }
        (events, back)
    }

    /// The agent was greeted, and the session opened, unless what was kept says otherwise.
    fn found(&mut self, kept: &str) -> Vec<Event> {
        let told = self.take(kept).0;
        if self.unopened.is_none() {
            self.opened = Opened::Ready;
        }
        told
    }

    fn said(&self) -> Option<String> {
        (!self.said.is_empty()).then(|| self.said.join("\n"))
    }

    /// What is sent while the agent answers a prompt waits for the prompt's
    /// end, as ACP takes one prompt at a time.
    fn send(&mut self, text: &str, pictures: &[Picture]) -> (String, Vec<Event>) {
        if let Some(error) = self.unopened.clone() {
            return (String::new(), self.fails(&error));
        }
        let mut blocks: Vec<Value> = pictures
            .iter()
            .map(|picture| json!({ "type": "image", "mimeType": picture.kind, "data": picture.data }))
            .collect();
        if !text.trim().is_empty() {
            blocks.push(json!({ "type": "text", "text": text }));
        }
        (self.prompt(text.to_owned(), blocks), Vec::new())
    }

    /// The agent takes a setting at once; it is told as asked, and as the agent has it once it answers.
    fn set(&mut self, name: &str, value: &str) -> Result<(String, Vec<Event>)> {
        let line = if let Some(option) = self.options.iter_mut().find(|option| option["id"] == name)
        {
            option["currentValue"] = value.into();
            self.of_session(
                "session/set_config_option",
                "config",
                json!({ "configId": name, "value": value }),
            )
        } else if name == "mode" && self.modes.is_object() {
            self.modes["currentModeId"] = value.into();
            self.of_session("session/set_mode", "mode", json!({ "modeId": value }))
        } else if name == "model" && self.models.is_object() {
            self.models["currentModelId"] = value.into();
            self.of_session("session/set_model", "model", json!({ "modelId": value }))
        } else {
            bail!("This agent has no setting called {name}")
        };
        let facts = Facts { settings: self.settings(), ..Facts::default() };
        Ok((line, vec![Event::Facts(facts)]))
    }

    /// Cancels the prompt, and with it what the agent asked.
    fn stop(&mut self) -> String {
        let Some(session) = self.session.clone().filter(|_| self.since.is_some()) else {
            return String::new();
        };
        let mut back = String::new();
        for (_, (request, _)) in self.asks.drain() {
            let result = json!({ "outcome": { "outcome": "cancelled" } });
            back += &line(&json!({ "jsonrpc": "2.0", "id": request, "result": result }));
        }
        let cancel = json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": session } });
        back + &line(&cancel)
    }

    fn answer(&mut self, id: &str, answer: Answer) -> Result<String> {
        let (request, options) = self.asks.remove(id).context("That is no longer asked")?;
        let pick = |kinds: &[&str]| {
            let found =
                kinds.iter().find_map(|kind| options.iter().find(|option| option["kind"] == *kind));
            found.and_then(|option| option["optionId"].as_str()).map(str::to_owned)
        };
        let (chosen, note) = match answer {
            Answer::Allow | Answer::Choices { .. } => {
                (pick(&["allow_once", "allow_always"]), String::new())
            }
            Answer::Always => (pick(&["allow_always", "allow_once"]), String::new()),
            Answer::Deny { note } => (pick(&["reject_once", "reject_always"]), note),
        };
        let outcome = chosen.map_or_else(
            || json!({ "outcome": "cancelled" }),
            |option| json!({ "outcome": "selected", "optionId": option }),
        );
        let mut back =
            line(&json!({ "jsonrpc": "2.0", "id": request, "result": { "outcome": outcome } }));
        // What the person said goes to the agent once the prompt ends.
        if !note.trim().is_empty() {
            back += &self.send(&note, &[]).0;
        }
        Ok(back)
    }

    fn started(&mut self) -> Option<String> {
        let id = self.session.clone().filter(|_| self.new && self.opened == Opened::Ready)?;
        self.new = false;
        Some(id)
    }

    fn titled(&mut self) -> Option<String> {
        self.title.take()
    }

    /// An agent whose record Deck reads leaves its rows to the record; one
    /// whose record it cannot read tells them all.
    fn retells(&self) -> bool {
        !self.recorded
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Result;

    use super::*;

    const FRAMES: &str = include_str!("../../../../scripts/stand-ins/chat/agy.jsonl");

    /// The lines the fixture's agent printed, or was given, in order.
    fn kept(way: &str) -> Result<Vec<Value>> {
        let mut kept = Vec::new();
        for line in FRAMES.lines() {
            let frame: Value = serde_json::from_str(line)?;
            if frame["way"] == way {
                kept.push(frame["line"].clone());
            }
        }
        Ok(kept)
    }

    fn rows(events: &[Event]) -> Vec<Item> {
        let mut rows: Vec<Item> = Vec::new();
        for event in events {
            match event {
                Event::Item(item) => match rows.iter_mut().find(|row| row.id == item.id) {
                    Some(row) => *row = item.clone(),
                    None => rows.push(item.clone()),
                },
                Event::More { id, text } => {
                    let row =
                        rows.iter_mut().find(|row| &row.id == id).expect("more of a row told");
                    if let Row::Said { text: told, .. } | Row::Thought { text: told, .. } =
                        &mut row.row
                    {
                        told.push_str(text);
                    }
                }
                _ => {}
            }
        }
        rows
    }

    fn frames(lines: &str) -> Result<Vec<Value>> {
        lines.lines().map(|line| Ok(serde_json::from_str(line)?)).collect()
    }

    #[test]
    fn a_new_session_is_opened_prompted_and_answered_as_agy_was() -> Result<()> {
        let printed = kept("out")?;
        let given = kept("in")?;
        let mut live = Live::new(Agent::Antigravity, None, Path::new("/work/demo"));
        let hello = frames(&live.hello())?;
        assert_eq!(
            (hello[0]["method"].as_str(), &hello[0]["params"]["protocolVersion"]),
            (Some("initialize"), &given[0]["params"]["protocolVersion"])
        );
        // The handshake is answered under Deck's own IDs.
        let mut answer = printed[0].clone();
        answer["id"] = hello[0]["id"].clone();
        let (_, back) = live.take(&line(&answer));
        let opened = frames(&back)?;
        assert_eq!(
            (opened[0]["method"].as_str(), &opened[0]["params"]),
            (Some("session/new"), &json!({ "cwd": "/work/demo", "mcpServers": [] }))
        );
        // A prompt sent before the session is ready waits for it.
        assert_eq!(live.send("Append alpha", &[]).0, "");
        let mut answer = printed[1].clone();
        answer["id"] = opened[0]["id"].clone();
        let (events, back) = live.take(&line(&answer));
        // It goes into Auto mode first, then takes the prompt.
        let [auto, prompt] = &frames(&back)?[..] else { bail!("{back}") };
        assert_eq!(
            (&auto["method"], &auto["params"]["configId"], &auto["params"]["value"]),
            (&json!("session/set_config_option"), &json!("mode"), &json!("auto"))
        );
        assert_eq!(prompt["method"], "session/prompt");
        assert_eq!(prompt["params"]["sessionId"], "77b408d0-f813-43b7-87f6-c069118f1859");
        assert_eq!(live.started().as_deref(), Some("77b408d0-f813-43b7-87f6-c069118f1859"));
        let Some(Event::Facts(facts)) =
            events.iter().find(|event| matches!(event, Event::Facts(_)))
        else {
            panic!("{events:?}")
        };
        let named: Vec<&str> = facts.settings.iter().map(|setting| setting.name.as_str()).collect();
        assert_eq!(named, ["model", "thought_level", "mode"]);
        // The person's row comes with it, then the rest of the turn, with the prompt's answer under Deck's ID.
        let mut told = events;
        let mut answers = Vec::new();
        for frame in &printed[2..] {
            let mut frame = frame.clone();
            if frame["result"]["stopReason"].is_string() {
                frame["id"] = prompt["id"].clone();
            }
            let (events, back) = live.take(&line(&frame));
            for event in &events {
                if let Event::Ask(ask) = event {
                    answers.push(live.answer(&ask.id, Answer::Allow)?);
                }
            }
            assert_eq!(back, "");
            told.extend(events);
        }
        assert_eq!(answers.len(), 2);
        assert_eq!(frames(&answers[0])?[0]["result"], given[3]["result"]);
        let rows = rows(&told);
        let kinds: Vec<String> = rows
            .iter()
            .map(|row| match &row.row {
                Row::Said { by, text, .. } => format!("{by:?}: {text}"),
                Row::Thought { .. } => "thought".into(),
                Row::Step(step) => format!("{:?} {:?} {}", step.does, step.state, step.title),
                other => format!("{other:?}"),
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "You: Append alpha",
                "thought",
                "Read Done File notes.txt",
                "Edit Done File notes.txt",
                "Run Done cat notes.txt",
                "Agent: [notes.txt](file:///work/demo/notes.txt) now shows two lines: `first line` followed by `alpha`.",
            ]
        );
        let Row::Step(edit) = &rows[3].row else { panic!() };
        assert_eq!(edit.hunks[0].lines, [" first line", "+alpha"]);
        let Row::Step(run) = &rows[4].row else { panic!() };
        assert_eq!(
            (run.input.as_str(), run.output.as_str()),
            ("cat notes.txt", "first line\nalpha\n")
        );
        assert!(told.iter().any(|event| matches!(event, Event::Turn(Turn { failed: false, .. }))));
        let context = told.iter().rev().find_map(|event| match event {
            Event::Facts(Facts { context: Some(fill), .. }) => Some(fill.used),
            _ => None,
        });
        assert_eq!(context, Some(10444));
        Ok(())
    }

    #[test]
    fn a_kept_session_is_resumed_and_settings_stops_and_refusals_go_as_acp_has_them() -> Result<()>
    {
        let mut live = Live::new(Agent::Antigravity, Some("s1"), Path::new("/work"));
        let hello = frames(&live.hello())?;
        let can = json!({ "loadSession": true, "sessionCapabilities": { "resume": {} } });
        let (_, back) = live
            .take(&line(&json!({ "id": hello[0]["id"], "result": { "agentCapabilities": can } })));
        let opened = frames(&back)?;
        assert_eq!(
            (opened[0]["method"].as_str(), opened[0]["params"]["sessionId"].as_str()),
            (Some("session/resume"), Some("s1"))
        );
        let modes = json!({ "currentModeId": "default", "availableModes": [{ "id": "default", "name": "Default" }, { "id": "plan", "name": "Plan" }] });
        live.take(&line(&json!({ "id": opened[0]["id"], "result": { "modes": modes } })));
        assert_eq!(live.started(), None);
        let (back, _) = live.set("mode", "plan")?;
        assert_eq!(frames(&back)?[0]["params"], json!({ "modeId": "plan", "sessionId": "s1" }));
        // A prompt, an ask, a stop that cancels both, and what was sent meanwhile.
        let prompt = frames(&live.send("Go", &[]).0)?;
        assert_eq!(live.send("Then this", &[]).0, "");
        let asked = json!({ "id": 7, "method": "session/request_permission", "params": { "toolCall": { "toolCallId": "c1", "kind": "execute", "title": "rm x", "rawInput": { "command": "rm x" } }, "options": [{ "optionId": "y", "kind": "allow_once", "name": "Allow" }, { "optionId": "n", "kind": "reject_once", "name": "Deny" }] } });
        let (events, _) = live.take(&line(&asked));
        assert!(events.iter().any(|event| matches!(event, Event::Ask(Ask { about: About::Allow { tool, what, always: None }, .. }) if tool == "Run" && what == "rm x")));
        let stopped = frames(&live.stop())?;
        assert_eq!(
            stopped[0],
            json!({ "jsonrpc": "2.0", "id": 7, "result": { "outcome": { "outcome": "cancelled" } } })
        );
        assert_eq!(stopped[1]["method"], "session/cancel");
        let (events, back) = live.take(&line(
            &json!({ "id": prompt[0]["id"], "result": { "stopReason": "cancelled" } }),
        ));
        assert!(
            rows(&events)
                .iter()
                .any(|row| matches!(row.row, Row::Note { note: Noted::Stopped, .. }))
        );
        let then = frames(&back)?;
        assert_eq!(then[0]["params"]["prompt"][0]["text"], "Then this");
        // A request Deck does not answer is refused at once.
        let (_, back) =
            live.take(&line(&json!({ "id": 9, "method": "fs/read_text_file", "params": {} })));
        assert_eq!(frames(&back)?[0]["error"]["code"], -32601);
        // A turn the agent ends having told nothing of it says so, though it thought.
        for (kind, text) in [("agent_thought_chunk", "Hmm"), ("agent_message_chunk", "\n")] {
            let update =
                json!({ "sessionUpdate": kind, "content": { "type": "text", "text": text } });
            live.take(&line(&json!({ "method": "session/update", "params": { "sessionId": "s1", "update": update } })));
        }
        let ended = json!({ "id": then[0]["id"], "result": { "stopReason": "end_turn" } });
        let (events, _) = live.take(&line(&ended));
        let noted = rows(&events).into_iter().map(|row| row.row);
        assert!(noted.into_iter().any(|row| matches!(row, Row::Note { note: Noted::Failed, text } if text.ends_with("without a word"))));
        Ok(())
    }

    #[test]
    fn a_session_that_cannot_open_fails_what_is_sent_and_one_found_again_is_not_opened_again()
    -> Result<()> {
        let failed = |events: &[Event]| {
            let noted = rows(events).into_iter().find_map(|row| match row.row {
                Row::Note { note: Noted::Failed, text } => Some(text),
                _ => None,
            });
            noted.filter(|_| matches!(events.last(), Some(Event::Turn(Turn { failed: true, .. }))))
        };
        // What waited for the session is dropped, and what is sent then fails at once, in the agent's words.
        let mut live = Live::new(Agent::Acp, Some("s1"), Path::new("/work"));
        let hello = frames(&live.hello())?;
        let (_, back) = live.take(&line(&json!({ "id": hello[0]["id"], "result": { "agentCapabilities": { "loadSession": true } } })));
        let opened = frames(&back)?;
        assert_eq!(live.send("Hi", &[]).0, "");
        let said = "Session s1 not found";
        let (told, back) =
            live.take(&line(&json!({ "id": opened[0]["id"], "error": { "message": said } })));
        assert_eq!((failed(&told).as_deref(), back.as_str()), (Some(said), ""));
        let (back, told) = live.send("Again", &[]);
        assert_eq!((failed(&told).as_deref(), back.as_str()), (Some(said), ""));

        // A prompt that fails ends its turn, and what waited for it goes next.
        let mut live = Live::new(Agent::Antigravity, Some("s2"), Path::new("/work"));
        live.found("");
        let prompt = frames(&live.send("Go", &[]).0)?;
        assert_eq!(prompt[0]["params"]["sessionId"], "s2");
        assert_eq!(live.send("Then this", &[]).0, "");
        let (told, back) = live.take(&line(
            &json!({ "id": prompt[0]["id"], "error": { "message": "Model unavailable" } }),
        ));
        assert_eq!(failed(&told).as_deref(), Some("Model unavailable"));
        assert_eq!(frames(&back)?[0]["params"]["prompt"][0]["text"], "Then this");

        // A named agent found again is greeted no more, so it replays nothing twice.
        let mut found = Live::new(Agent::Acp, Some("s3"), Path::new("/work"));
        found.found("");
        assert_eq!(found.hello(), "");
        Ok(())
    }

    #[test]
    fn a_loaded_session_replays_its_history_where_deck_reads_no_record() -> Result<()> {
        let mut live = Live::new(Agent::Acp, Some("s1"), Path::new("/work"));
        assert!(live.retells());
        let hello = frames(&live.hello())?;
        let (_, back) = live.take(&line(&json!({ "id": hello[0]["id"], "result": { "agentCapabilities": { "loadSession": true } } })));
        let opened = frames(&back)?;
        assert_eq!(opened[0]["method"], "session/load");
        let update = |update: Value| {
            line(
                &json!({ "method": "session/update", "params": { "sessionId": "s1", "update": update } }),
            )
        };
        let replayed = update(
            json!({ "sessionUpdate": "user_message_chunk", "content": { "type": "text", "text": "Hi" } }),
        ) + &update(
            json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "Hel" } }),
        ) + &update(
            json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "lo" } }),
        );
        let (events, _) = live.take(&replayed);
        let said: Vec<(Option<u64>, String)> = rows(&events)
            .into_iter()
            .map(|row| {
                (
                    row.at,
                    match row.row {
                        Row::Said { text, .. } => text,
                        _ => String::new(),
                    },
                )
            })
            .collect();
        assert_eq!(said, [(None, "Hi".into()), (None, "Hello".into())]);
        // Two messages in a row are two rows where the agent names each.
        let named = |id: &str| {
            update(
                json!({ "sessionUpdate": "user_message_chunk", "messageId": id, "content": { "type": "text", "text": "Again" } }),
            )
        };
        let (events, _) = live.take(&(named("m1") + &named("m2")));
        let ids: Vec<String> = rows(&events).into_iter().map(|row| row.id).collect();
        assert_eq!(ids, ["you:m1", "you:m2"]);
        // A session it reopened keeps its title until the agent gives one, which is told once.
        live.take(&line(&json!({ "id": opened[0]["id"], "result": {} })));
        live.send("Something else", &[]);
        assert_eq!(live.titled(), None);
        live.take(&update(json!({ "sessionUpdate": "session_info_update", "title": "Greeting" })));
        assert_eq!((live.titled().as_deref(), live.titled()), (Some("Greeting"), None));
        Ok(())
    }

    #[test]
    fn a_new_session_of_a_named_agent_is_called_by_its_first_words() {
        let mut live = Live::new(Agent::Acp, None, Path::new("/work"));
        live.send("\n  Fix the build please  \nand more", &[]);
        assert_eq!(live.titled().as_deref(), Some("Fix the build please"));
        live.send("Again", &[]);
        assert_eq!(live.titled(), None);
        // Antigravity's titles are its own, read from its files.
        let mut agy = Live::new(Agent::Antigravity, None, Path::new("/work"));
        agy.send("Hello", &[]);
        assert_eq!(agy.titled(), None);
    }
}

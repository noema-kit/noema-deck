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
//! | `session/request_permission` | An ask for leave |
//! | `elicitation/create`, a form of fields to choose from or write in | An ask of questions |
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
//! Antigravity's own reading of its transcript reads its task list and its
//! tools' output.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::agent::{Agent, antigravity::chat as antigravity};
use crate::chat::{
    About, Answer, Ask, By, Choice, Command, Does, Driver, Event, Facts, Fill, Item, Noted, Offer,
    Picture, Question, Row, Said, Setting, State, Step, Task, Turn, asked, clipped, diff, line,
    now, request_id, word,
};

/// Reads what an agent tells of a session, an update at a time.
struct Decoder {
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
    fn new(agent: Agent) -> Self {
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
        let prefix = match kind {
            "user_message_chunk" => "you",
            "agent_message_chunk" => "said",
            _ => "thought",
        };
        let named = update["messageId"].as_str().map(|message| format!("{prefix}:{message}"));
        if let Some((open, id)) = &self.open
            && open == kind
            && named.as_ref().is_none_or(|named| named == id)
        {
            let more = Event::More { id: id.clone(), text };
            return if picture > 0 { Vec::new() } else { vec![more] };
        }
        let row = match kind {
            "user_message_chunk" => Row::Said { by: By::You, text, pictures: picture },
            "agent_message_chunk" => Row::Said { by: By::Agent, text, pictures: 0 },
            _ => Row::Thought { text, took: None },
        };
        let id = named.unwrap_or_else(|| self.number(prefix));
        self.open = Some((kind.to_owned(), id.clone()));
        vec![Event::Item(Item { id, within: None, at, row })]
    }

    /// The step `step` with the answers the person gave its questions, in
    /// their order, told again; nothing where no step was told.
    fn answered(&mut self, step: &str, choices: &[Vec<String>]) -> Option<Event> {
        let made = self.calls.get_mut(step)?;
        let Row::Step(asking) = &mut made.row else { return None };
        for (asked, chosen) in asking.asked.iter_mut().zip(choices) {
            asked.answer.clone_from(chosen);
        }
        Some(Event::Item(made.clone()))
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
            row: Row::Step(Step::running("")),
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
            // Its questions are kept, with the answers once the person gives them.
            if step.asked.is_empty() {
                step.asked = asked(&update["rawInput"]["questions"]);
            }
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
            let output = std::mem::take(&mut step.output);
            antigravity::answered(step, &output, status == Some("failed"));
        }
        if ended && step.took.is_none() {
            step.took = at.zip(begun_at).map(|(now, begun)| now.saturating_sub(begun));
        }
        Some(Event::Item(made.clone()))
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

/// A prompt the agent answers: whether it has told anything of it, and
/// whether it asks it to compact the session, which `agy` does without a word.
#[derive(Clone, Copy)]
struct Answering {
    said: bool,
    compacting: bool,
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
    /// The prompt it answers, if any; and what was sent meanwhile.
    since: Option<Answering>,
    queued: Vec<(String, Vec<Value>)>,
    /// What Deck tells of its own doing, told before what the agent says next.
    told: Vec<Event>,
    /// What it asked and nobody has answered, by the ask's ID: the request's
    /// own ID and what the answer is to hold.
    asks: HashMap<String, (Value, Asked)>,
    /// What it said of trouble.
    said: Said,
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
            said: Said::default(),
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
        let compacting = text.split_whitespace().next() == Some("/compact");
        self.since = Some(Answering { said: false, compacting });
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
                if let Some(Answering { said, .. }) = &mut self.since {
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
                self.asks.insert(ask.id.clone(), (id.clone(), Asked::Leave(options)));
                events.push(Event::Ask(ask));
            }
            Some("elicitation/create") if !id.is_null() => {
                return self.ask_form(id, &frame["params"], events);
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
            self.said.keep(error);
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
                    events.push(Event::Turn(Turn { failed: false }));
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
                let quiet = self.since.is_some_and(|since| !since.said);
                let compacting = self.since.is_some_and(|since| since.compacting);
                let cut = match result["stopReason"].as_str() {
                    Some("cancelled") => Some((Noted::Stopped, "")),
                    Some("refusal") => Some((Noted::Failed, "The agent refused to go on")),
                    Some("max_tokens") => {
                        Some((Noted::Failed, "The turn reached the most tokens it may take"))
                    }
                    Some("max_turn_requests") => {
                        Some((Noted::Failed, "The turn reached the most requests it may make"))
                    }
                    // A compaction is told as its record tells it, with the summary it left.
                    _ if quiet && compacting => Some((Noted::Compacted, "")),
                    _ if quiet => Some((Noted::Failed, "The agent ended its turn without a word")),
                    _ => None,
                };
                if let Some((note, text)) = cut {
                    let id = self.decoder.number("note");
                    let text = if note == Noted::Compacted { self.summary() } else { text.into() };
                    let row = Row::Note { note, text };
                    events.push(Event::Item(Item { id, within: None, at: Some(now()), row }));
                }
                self.ended();
                events.push(Event::Turn(Turn { failed: false }));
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
        self.said.keep(cannot);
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
        self.ended();
        vec![note, Event::Turn(Turn { failed: true })]
    }

    /// Sends what waited for the prompt's end.
    fn next(&mut self) -> String {
        if self.queued.is_empty() {
            return String::new();
        }
        let (text, blocks) = self.queued.remove(0);
        self.prompt(text, blocks)
    }

    /// A form the agent asks to have filled in, as questions. One Deck
    /// cannot fill, as a URL or a field with nothing to choose from, is
    /// declined at once, and the agent asks in words instead.
    fn ask_form(&mut self, id: &Value, params: &Value, events: &mut Vec<Event>) -> String {
        let filling =
            (params["mode"] == "form").then(|| form(&params["requestedSchema"])).flatten();
        let Some((mut questions, fields)) = filling else {
            let result = json!({ "action": "decline" });
            return line(&json!({ "jsonrpc": "2.0", "id": id, "result": result }));
        };
        // A lone field with nothing to call it is asked by the request's own words.
        if let ([question], Some(message)) = (&mut questions[..], params["message"].as_str())
            && question.text == fields[0].name
        {
            message.clone_into(&mut question.text);
        }
        let ask = Ask {
            id: request_id(id),
            step: params["toolCallId"].as_str().map(str::to_owned),
            about: About::Question { questions },
        };
        self.asks.insert(ask.id.clone(), (id.clone(), Asked::Form(fields, ask.step.clone())));
        events.push(Event::Ask(ask));
        String::new()
    }

    /// What a form the person answered tells the agent: the fields they
    /// chose from, else a decline, with what they typed instead sent as a
    /// message, as a form takes only what it offered.
    fn answer_form(
        &mut self,
        request: &Value,
        fields: &[Field],
        step: Option<&str>,
        answer: Answer,
    ) -> (String, Vec<Event>) {
        let mut told = Vec::new();
        let (result, note) = match answer {
            Answer::Choices { choices } => match filled(fields, &choices) {
                Some(content) => {
                    told.extend(step.and_then(|step| self.decoder.answered(step, &choices)));
                    (json!({ "action": "accept", "content": content }), String::new())
                }
                None => (json!({ "action": "decline" }), typed(fields, &choices)),
            },
            Answer::Deny { note } => (json!({ "action": "decline" }), note),
            Answer::Allow | Answer::Always => (json!({ "action": "cancel" }), String::new()),
        };
        let mut back = line(&json!({ "jsonrpc": "2.0", "id": request, "result": result }));
        if !note.trim().is_empty() {
            back += &self.send(&note, &[]).0;
        }
        (back, told)
    }

    /// The prompt the agent answered has ended, and what it asked goes.
    fn ended(&mut self) {
        self.asks.clear();
        self.decoder.begin();
        self.since = None;
    }

    /// The summary the session's last compaction left in its record, or
    /// nothing where Deck reads none.
    fn summary(&self) -> String {
        let id = self.session.as_deref().filter(|_| self.decoder.agent == Agent::Antigravity);
        id.and_then(crate::agent::antigravity::last_summary).unwrap_or_default()
    }

    /// What a person may change of the agent, with what each is now: its
    /// options, or its mode and model.
    fn settings(&self) -> Vec<Setting> {
        // Each choice is named and described alike, and its value is under `key`.
        let offer = |entry: &Value, key: &str| {
            Offer::new(&word(entry, key), &word(entry, "name"), &word(entry, "description"))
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
                    let now = option["currentValue"].as_str().map(str::to_owned);
                    let choices = flat.map(|entry| offer(entry, "value")).collect();
                    Setting::new(&word(option, "id"), &word(option, "name"), now, choices)
                })
                .collect();
        }
        let mut settings = Vec::new();
        if let Some(modes) = self.modes["availableModes"].as_array() {
            let now = self.modes["currentModeId"].as_str().map(str::to_owned);
            let choices = modes.iter().map(|mode| offer(mode, "id")).collect();
            settings.push(Setting::new("mode", "Mode", now, choices));
        }
        if let Some(models) = self.models["availableModels"].as_array() {
            let now = self.models["currentModelId"].as_str().map(str::to_owned);
            let choices = models.iter().map(|model| offer(model, "modelId")).collect();
            settings.push(Setting::new("model", "Model", now, choices));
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

/// What an ask the agent made waits for: leave to use a tool, one of the
/// options it offered, or a form filled in, a field to a question.
enum Asked {
    Leave(Vec<Value>),
    /// A form's fields, and the step that asks it.
    Form(Vec<Field>, Option<String>),
}

/// A field of a form: the property it fills, the value each of its choices
/// stands for, whether it takes more than one, and the property that takes
/// what the person writes instead: its own, for a field written in, or a
/// companion `<name>_other`.
struct Field {
    name: String,
    picks: Vec<(String, Value)>,
    many: bool,
    other: Option<String>,
}

/// The questions a form asks, and the fields they fill. A field to write in
/// beside a field to choose from, as `agy` sends `q1_other` beside `q1`,
/// takes what the person writes instead of a choice. A form with a field of
/// another kind is none Deck can fill, and the agent is left to ask in words.
fn form(schema: &Value) -> Option<(Vec<Question>, Vec<Field>)> {
    let properties = schema["properties"].as_object()?;
    // Fields come in the order they are required in, as JSON holds an
    // object's own order for nobody, and the rest after them as listed.
    let required = schema["required"].as_array().into_iter().flatten();
    let first = required.filter_map(Value::as_str);
    let mut names: Vec<&str> = Vec::new();
    for name in first.chain(properties.keys().map(String::as_str)) {
        if properties.contains_key(name) && !names.contains(&name) {
            names.push(name);
        }
    }
    let (mut asked, mut fields): (Vec<Question>, Vec<Field>) = (Vec::new(), Vec::new());
    for name in names {
        let field = &properties[name];
        let many = field["type"] == "array";
        let of = if many { &field["items"] } else { field };
        // A list of values alone, a list of values with titles, or yes and no.
        let choice = |label: String, detail: String, value: &Value| {
            (Choice { label, detail }, value.clone())
        };
        let offered: Vec<(Choice, Value)> =
            match (of["enum"].as_array(), of["oneOf"].as_array().or(of["anyOf"].as_array())) {
                // A list may be named beside itself, as an MCP server names one.
                (Some(values), _) => (values.iter().enumerate())
                    .map(|(nth, value)| {
                        let title = of["enumNames"][nth].as_str();
                        let label = title.map_or_else(|| word_of(value), str::to_owned);
                        choice(label, String::new(), value)
                    })
                    .collect(),
                (None, Some(options)) => (options.iter())
                    .map(|option| {
                        let value = &option["const"];
                        let title = option["title"].as_str();
                        let label = title.map_or_else(|| word_of(value), str::to_owned);
                        choice(label, word(option, "description"), value)
                    })
                    .collect(),
                (None, None) if of["type"] == "boolean" => vec![
                    choice("Yes".into(), String::new(), &Value::Bool(true)),
                    choice("No".into(), String::new(), &Value::Bool(false)),
                ],
                (None, None) if field["type"] == "string" => {
                    // Words beside the field before it take the place of its choices.
                    let beside = name.strip_suffix("_other").and_then(|of| {
                        let at = fields.iter().position(|field| field.name == of)?;
                        (fields[at].other.is_none()).then_some(at)
                    });
                    if let Some(at) = beside {
                        fields[at].other = Some(name.to_owned());
                        asked[at].other = true;
                        continue;
                    }
                    Vec::new()
                }
                (None, None) => return None,
            };
        let written = offered.is_empty();
        let (choices, values): (Vec<Choice>, Vec<Value>) = offered.into_iter().unzip();
        let picks = choices.iter().map(|choice| choice.label.clone()).zip(values).collect();
        let text = field["title"].as_str().or(field["description"].as_str()).unwrap_or(name);
        asked.push(Question { text: text.to_owned(), choices, many, other: written });
        let other = written.then(|| name.to_owned());
        fields.push(Field { name: name.to_owned(), picks, many, other });
    }
    (!fields.is_empty()).then_some((asked, fields))
}

/// A value as the person reads it, which for a string is the string itself.
fn word_of(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_owned)
}

/// What a filled-in form answers: each field under its name, with what the
/// choices taken for it stand for, and what was written instead under the
/// field that takes it. Nothing where something was written that no field
/// takes, which goes to the agent as a message instead.
fn filled(fields: &[Field], choices: &[Vec<String>]) -> Option<Value> {
    if fields.len() != choices.len() {
        return None;
    }
    let mut content = serde_json::Map::new();
    for (field, taken) in fields.iter().zip(choices) {
        let (mut values, mut written) = (Vec::new(), Vec::new());
        for label in taken {
            match field.picks.iter().find(|(pick, _)| pick == label) {
                Some((_, value)) => values.push(value.clone()),
                None => written.push(label.as_str()),
            }
        }
        if !written.is_empty() {
            content.insert(field.other.clone()?, written.join("\n").into());
        }
        let value = if field.many {
            (!values.is_empty()).then_some(Value::Array(values))
        } else {
            values.pop()
        };
        if let Some(value) = value {
            content.insert(field.name.clone(), value);
        }
    }
    Some(Value::Object(content))
}

/// What the person typed in answer to a form, which they type once for all
/// its questions.
fn typed(fields: &[Field], choices: &[Vec<String>]) -> String {
    let mut said: Vec<&str> = Vec::new();
    for (field, taken) in fields.iter().zip(choices) {
        for label in taken {
            let chosen = field.picks.iter().any(|(pick, _)| pick == label);
            if !chosen && !said.contains(&label.as_str()) {
                said.push(label);
            }
        }
    }
    said.join("\n")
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
        // Forms are answered in the chat; a URL is not opened, so that mode
        // is left out and the agent asks in words instead.
        let can = json!({
            "fs": { "readTextFile": false, "writeTextFile": false },
            "terminal": false,
            "elicitation": { "form": {} },
        });
        let params =
            json!({ "protocolVersion": 1, "clientCapabilities": can, "clientInfo": client });
        self.request("initialize", "hello", &params)
    }

    fn take(&mut self, printed: &str) -> (Vec<Event>, String) {
        let (mut events, mut back) = (std::mem::take(&mut self.told), String::new());
        for line in crate::chat::whole_lines(&mut self.rest, printed) {
            match serde_json::from_str::<Value>(&line) {
                Ok(frame) => back += &self.heard(&frame, &mut events),
                Err(_) if line.trim().is_empty() => {}
                Err(_) => self.said.keep(&line),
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
        self.said.told()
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
        for (_, (request, asked)) in self.asks.drain() {
            let result = match asked {
                Asked::Leave(_) => json!({ "outcome": { "outcome": "cancelled" } }),
                Asked::Form(..) => json!({ "action": "cancel" }),
            };
            back += &line(&json!({ "jsonrpc": "2.0", "id": request, "result": result }));
        }
        let cancel = json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": session } });
        back + &line(&cancel)
    }

    fn answer(&mut self, id: &str, answer: Answer) -> Result<(String, Vec<Event>)> {
        let (request, asked) = self.asks.remove(id).context("That is no longer asked")?;
        let options = match asked {
            Asked::Leave(options) => options,
            Asked::Form(fields, step) => {
                return Ok(self.answer_form(&request, &fields, step.as_deref(), answer));
            }
        };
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
        Ok((back, Vec::new()))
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
    use crate::chat::rows;

    const FRAMES: &str = include_str!("../../../../../scripts/stand-ins/chat/agy.jsonl");

    /// The lines the fixture's agent printed, or was given, in order.
    fn kept(way: &str) -> Result<Vec<Value>> {
        crate::chat::kept(FRAMES, way)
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
                    answers.push(live.answer(&ask.id, Answer::Allow)?.0);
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
        assert!(told.iter().any(|event| matches!(event, Event::Turn(Turn { failed: false }))));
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
        // A compaction, which `agy` ends without a word, says the earlier turns were summarised.
        let compact = frames(&live.send("/compact", &[]).0)?;
        let ended = json!({ "id": compact[0]["id"], "result": { "stopReason": "end_turn" } });
        let (events, _) = live.take(&line(&ended));
        let noted: Vec<_> = rows(&events).into_iter().map(|row| row.row).collect();
        assert!(noted.iter().any(|row| matches!(row, Row::Note { note: Noted::Compacted, .. })));
        assert!(!noted.iter().any(|row| matches!(row, Row::Note { note: Noted::Failed, .. })));
        Ok(())
    }

    #[test]
    fn a_form_the_agent_asks_to_fill_is_answered_by_its_questions() -> Result<()> {
        let mut live = Live::new(Agent::Antigravity, Some("s1"), Path::new("/work"));
        assert_eq!(
            frames(&live.hello())?[0]["params"]["clientCapabilities"]["elicitation"],
            json!({ "form": {} })
        );
        live.found("");
        let prompt = frames(&live.send("Go", &[]).0)?;
        let schema = json!({
            "type": "object",
            "required": ["format", "topics"],
            "properties": {
                "topics": { "type": "array", "title": "Which parts?", "items": { "anyOf": [
                    { "const": "write", "title": "The write path", "description": "Leases and appends" },
                    { "const": "master", "title": "The master" },
                ] } },
                "format": { "type": "string", "title": "How?", "oneOf": [
                    { "const": "chat", "title": "In chat" },
                    { "const": "note", "title": "As a note" },
                ] },
            },
        });
        let asking = |schema: &Value| json!({ "id": 3, "method": "elicitation/create", "params": { "sessionId": "s1", "toolCallId": "c1", "mode": "form", "message": "Pick what to cover", "requestedSchema": schema } });
        let (events, back) = live.take(&line(&asking(&schema)));
        assert_eq!(back, "");
        let Some(Event::Ask(ask)) = events.into_iter().find(|event| matches!(event, Event::Ask(_)))
        else {
            panic!("no ask")
        };
        let About::Question { questions } = &ask.about else { panic!("{:?}", ask.about) };
        // The fields come in the order they are required in, not by name.
        let asked: Vec<(&str, bool, usize)> = questions
            .iter()
            .map(|question| (question.text.as_str(), question.many, question.choices.len()))
            .collect();
        assert_eq!(asked, [("How?", false, 2), ("Which parts?", true, 2)]);
        assert_eq!(questions[1].choices[0].detail, "Leases and appends");
        assert_eq!(ask.step.as_deref(), Some("c1"));
        // What was chosen answers under the names the form gave, a list where it takes several.
        let choices = vec![vec!["As a note".into()], vec!["The write path".into()]];
        let back = frames(&live.answer(&ask.id, Answer::Choices { choices })?.0)?;
        assert_eq!(
            back[0]["result"],
            json!({ "action": "accept", "content": { "format": "note", "topics": ["write"] } })
        );
        // What the person typed instead is no answer to a form, so it is declined and sent.
        let (events, _) = live.take(&line(&asking(&schema)));
        let Some(Event::Ask(ask)) = events.into_iter().find(|event| matches!(event, Event::Ask(_)))
        else {
            panic!("no ask")
        };
        let typed = vec![vec!["Both, briefly".into()], vec!["Both, briefly".into()]];
        let back = frames(&live.answer(&ask.id, Answer::Choices { choices: typed })?.0)?;
        assert_eq!(back[0]["result"], json!({ "action": "decline" }));
        // It goes to the agent as a message once the prompt it answered ends.
        let ended = json!({ "id": prompt[0]["id"], "result": { "stopReason": "end_turn" } });
        let (_, back) = live.take(&line(&ended));
        assert_eq!(frames(&back)?[0]["params"]["prompt"][0]["text"], "Both, briefly");
        // agy 1.5.25 asks a question as a field to choose from and one beside
        // it to write in, which takes what the person writes instead.
        let agy = json!({ "type": "object", "properties": {
            "q1": { "type": "string", "title": "Which colour?", "oneOf": [{ "const": "1", "title": "Red" }, { "const": "2", "title": "Blue" }] },
            "q1_other": { "type": "string", "title": "Other", "description": "Optional free-form answer to: Which colour?" },
        } });
        let (events, _) = live.take(&line(&asking(&agy)));
        let Some(Event::Ask(ask)) = events.into_iter().find(|event| matches!(event, Event::Ask(_)))
        else {
            panic!("no ask")
        };
        let About::Question { questions } = &ask.about else { panic!("{:?}", ask.about) };
        assert_eq!((questions.len(), questions[0].choices.len(), questions[0].other), (1, 2, true));
        let (back, _) =
            live.answer(&ask.id, Answer::Choices { choices: vec![vec!["Green".into()]] })?;
        assert_eq!(
            frames(&back)?[0]["result"],
            json!({ "action": "accept", "content": { "q1_other": "Green" } })
        );
        // A field to write in alone is a question answered in words.
        let open = json!({ "type": "object", "properties": { "why": { "type": "string", "title": "Why?" } } });
        let (events, _) = live.take(&line(&asking(&open)));
        let Some(Event::Ask(ask)) = events.into_iter().find(|event| matches!(event, Event::Ask(_)))
        else {
            panic!("no ask")
        };
        let (back, _) =
            live.answer(&ask.id, Answer::Choices { choices: vec![vec!["To learn".into()]] })?;
        assert_eq!(
            frames(&back)?[0]["result"],
            json!({ "action": "accept", "content": { "why": "To learn" } })
        );
        // A form asked as a URL is declined at once.
        let url = json!({ "id": 4, "method": "elicitation/create", "params": { "sessionId": "s1", "mode": "url", "elicitationId": "e1", "url": "https://example.com" } });
        let (_, back) = live.take(&line(&url));
        assert_eq!(frames(&back)?[0]["result"], json!({ "action": "decline" }));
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
            noted.filter(|_| matches!(events.last(), Some(Event::Turn(Turn { failed: true }))))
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

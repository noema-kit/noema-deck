//! Claude Code as a chat. Its record and the frames of its structured mode
//! (`claude -p --output-format stream-json`) hold the same messages, a block
//! to a line, under the same IDs, so one decoder reads both.
//!
//! | Line | Becomes |
//! | --- | --- |
//! | `user`, a typed message | What the person said, and what a command of the agent's own printed |
//! | `assistant`, a `text` or `thinking` block | What the agent said or thought |
//! | `assistant`, a `tool_use` block | A step, running |
//! | `user`, a `tool_result` block | That step ended, with its output and an edit's hunks |
//! | `stream_event` | A row begun, and text added to it |
//! | `control_request`, `can_use_tool` | An ask |
//! | `system`, `compact_boundary` | A note |
//! | `system`, `local_command` | What a command of the agent's own printed |
//! | `rate_limit_event`, past a limit | A note |
//! | `result` | The turn's end |
//!
//! A `TodoWrite` call is the agent's task list, and so are the calls of the
//! task tools (`TaskCreate`, `TaskUpdate`, `TaskList`), which Deck turns on
//! for its chats, and of the plan of Claude's desktop app (`update_plan`).
//! An agent that runs also says what it is, which [`Live`] reads: its
//! models, commands and mode from its answer to `initialize`, what it runs
//! with from `get_settings`, `system` frames and its answers to what
//! [`Live::set`] asks, how full its context is from `get_context_usage`, and
//! its background work from `system` `background_tasks_changed`, which
//! `stop_task` stops.
//!
//! Read from Claude Code 2.1.333. Neither format is documented, so only these
//! fields are read, and a line of any other kind tells nothing. Of the
//! requests, Anthropic's Python SDK names `initialize`, `interrupt`,
//! `set_model`, `set_permission_mode`, `get_context_usage`, `stop_task` and
//! `rewind_files`, which keeps files as they were only when Claude Code is
//! started with `CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING`; `get_settings`
//! and `apply_flag_settings` were only seen to work, and an agent that
//! refuses one leaves that setting as it was.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Local, TimeDelta};
use serde::Deserialize;
use serde_json::Value;

use super::{Claude, fork_args};
use crate::{
    agent::Launch,
    chat::{
        About, Answer, Ask, By, Chat, Command, Decode, Does, Driver, Event, Facts, Fill, Hunk,
        Item, Job, Noted, Offer, Picture, Point, Row, Said, Setting, State, Step, Task, Turn,
        answers, asked, clipped, effort_label, line, lines, millis, question, word,
    },
    files::written,
};

impl Chat for Claude {
    fn decoder(&self) -> Box<dyn Decode> {
        Box::<Decoder>::default()
    }

    fn driver(&self, _: Option<&str>, _: &Path) -> Box<dyn Driver> {
        Box::<Live>::default()
    }

    fn picture(&self, line: &str, row: &str, nth: usize) -> Option<Picture> {
        picture(line, row, nth)
    }

    fn fork_point(&self, record: &[u8], row: &str) -> Result<Option<Point>> {
        Ok(fork_point(lines(record), row))
    }

    /// Claude Code resumes the parent and forks it from there itself.
    fn fork(&self, parent: &str, point: Point, launch: &mut Launch) -> Result<Box<dyn Driver>> {
        launch.args.extend(fork_args(parent, point.last.as_deref()));
        Ok(self.driver(None, &launch.folder))
    }

    /// Each sub-agent keeps its record in a folder named after the session's.
    fn sub_agent(&self, record: &Path, id: &str) -> Result<PathBuf> {
        ensure!(
            id.chars().all(|letter| letter.is_ascii_alphanumeric()),
            "No sub-agent is called {id}"
        );
        Ok(record.with_extension("").join("subagents").join(format!("agent-{id}.jsonl")))
    }

    /// The `tool_use` blocks of the tools that write a file.
    fn written(&self, record: &Path) -> Vec<PathBuf> {
        written::read(record, &written::quoted(&EDITS), |record, found| {
            let blocks = record.pointer("/message/content").and_then(Value::as_array);
            for block in blocks.into_iter().flatten().filter(|block| block["type"] == "tool_use") {
                written::calls(block, &EDITS, "input", &PATHS, found);
            }
        })
    }
}

/// The tools that write a file, by name, and the keys their input names it by.
const EDITS: [&str; 4] = ["Edit", "MultiEdit", "Write", "NotebookEdit"];
const PATHS: [&str; 2] = ["file_path", "notebook_path"];

/// The kinds of line that tell something.
const KINDS: [&str; 7] = [
    "assistant",
    "user",
    "stream_event",
    "control_request",
    "system",
    "result",
    "rate_limit_event",
];
/// How what Claude Code writes into a typed message for itself starts: word
/// about a command, word that a task ended, a reminder.
const OWN: [&str; 3] = ["<local-command-", "<task-notification>", "<system-reminder>"];
/// How the summary a compaction leaves begins, in the agent's own words.
const SUMMARY: &str = "This session is being continued from a previous conversation";
/// What it writes around what a command of its own printed.
const PRINTED: [(&str, &str); 2] = [
    ("<local-command-stdout>", "</local-command-stdout>"),
    ("<local-command-stderr>", "</local-command-stderr>"),
];
/// The modes it takes while it runs, with what a person reads each as.
/// `bypassPermissions` it takes only if started so, and `dontAsk` refuses
/// whatever was not allowed beforehand.
const MODES: [(&str, &str, &str); 4] = [
    ("default", "Ask before edits", "Asks before it edits a file or runs a command"),
    ("acceptEdits", "Accept edits", "Edits files without asking"),
    ("plan", "Plan", "Reads and plans, and changes nothing"),
    ("auto", "Auto", "Asks only for what looks risky"),
];
/// How the message it writes when the person stops a turn starts.
const STOPPED: &str = "[Request interrupted by user";

/// Reads a session's lines in order, remembering what a later line completes.
#[derive(Default)]
struct Decoder {
    /// The steps still running, by the ID their result names.
    running: HashMap<String, Item>,
    /// The block now streaming: its message, and its place in that message.
    streaming: Option<(String, u64)>,
    /// How many blocks of the message last read came whole, for a line that
    /// does not say its block's place.
    counted: (String, u64),
    /// How the person's plan stood when last told, so a note is made only of a change.
    limit: String,
    /// The note of a compaction whose summary is still to come, which it then holds.
    compacted: Option<Box<Item>>,
    /// The agent's task list as its task tools have built it so far, each
    /// task under the ID the agent gives it.
    tasks: Vec<(String, Task)>,
    /// The calls of the task tools whose result is still to come, which name
    /// a new task's ID or tell the whole list.
    listing: HashMap<String, Listing>,
}

/// What the result of a call of a task tool tells.
#[derive(Clone, Copy)]
enum Listing {
    /// The ID of the task at this place in the list.
    Made(usize),
    /// The whole list.
    All,
}

impl Decode for Decoder {
    fn read(&mut self, line: &str) -> Vec<Event> {
        Self::read(self, line)
    }
}

impl Decoder {
    /// What one line tells: a line of a record, or a frame.
    fn read(&mut self, line: &str) -> Vec<Event> {
        // A record holds much that is no message, some of it megabytes to a
        // line, so a line's kind is read first and the rest only if it tells.
        #[derive(Deserialize)]
        struct Kind<'a> {
            #[serde(rename = "type")]
            kind: &'a str,
        }
        let told =
            serde_json::from_str::<Kind>(line).is_ok_and(|Kind { kind }| KINDS.contains(&kind));
        let Some(Ok(line)) = told.then(|| serde_json::from_str::<Value>(line)) else {
            return Vec::new();
        };
        match line["type"].as_str() {
            Some("assistant") => self.agent(&line),
            Some("user") => self.person(&line),
            Some("stream_event") => self.stream(&line),
            Some("control_request") => ask(&line).into_iter().collect(),
            Some("system") if line["subtype"] == "compact_boundary" => {
                let note = item(line["uuid"].as_str(), &line, Row::note(Noted::Compacted));
                self.compacted = note.clone().map(Box::new);
                note.map(Event::Item).into_iter().collect()
            }
            // What a command printed, as a record keeps it of an agent that ran as a chat.
            Some("system") if line["subtype"] == "local_command" => {
                let printed = line["content"].as_str().and_then(typed);
                let row = printed.filter(|(by, _)| *by == By::Agent).map(|(by, text)| Row::Said {
                    by,
                    text,
                    pictures: 0,
                });
                let told = row.and_then(|row| item(line["uuid"].as_str(), &line, row));
                told.map(Event::Item).into_iter().collect()
            }
            Some("result") => vec![Event::Turn(Turn { failed: line["is_error"] == true })],
            Some("rate_limit_event") => self.limit(&line).into_iter().collect(),
            _ => Vec::new(),
        }
    }

    /// A note that the person's plan reached a limit, told once for each
    /// change of how it stands. How near one is shows in the plan's limits.
    fn limit(&mut self, line: &Value) -> Option<Event> {
        let info = &line["rate_limit_info"];
        let (status, kind) = (info["status"].as_str()?, word(info, "rateLimitType"));
        let now = format!("{status}:{kind}");
        if std::mem::replace(&mut self.limit, now) == self.limit || status != "rejected" {
            return None;
        }
        let window = match kind.as_str() {
            "five_hour" => "five-hour".into(),
            "seven_day" => "weekly".into(),
            "seven_day_opus" => "weekly Opus".into(),
            "seven_day_sonnet" => "weekly Sonnet".into(),
            other => other.replace('_', " "),
        };
        let mut text = format!("Reached your {window} limit");
        if let Some(at) = info["resetsAt"].as_i64().and_then(|at| DateTime::from_timestamp(at, 0)) {
            let at = at.with_timezone(&Local);
            let soon = at - Local::now() < TimeDelta::hours(20);
            text += &at
                .format(if soon { " · resets %-I:%M %p" } else { " · resets %a %-I:%M %p" })
                .to_string();
        }
        item(line["uuid"].as_str(), line, Row::Note { note: Noted::Limit, text }).map(Event::Item)
    }

    /// The blocks of one of the agent's messages.
    fn agent(&mut self, line: &Value) -> Vec<Event> {
        let message = &line["message"];
        let Some(id) = message["id"].as_str() else { return Vec::new() };
        let first = self.place(id, line);
        let mut events = Vec::new();
        for (nth, block) in (0..).zip(message["content"].as_array().into_iter().flatten()) {
            let place = first + nth;
            self.counted = (id.to_owned(), place + 1);
            let row = match block["type"].as_str() {
                Some("text") => Row::Said { by: By::Agent, text: word(block, "text"), pictures: 0 },
                Some("thinking") => Row::Thought {
                    text: word(block, "thinking"),
                    took: ["thinking_duration_ms", "thinkingDurationMs"]
                        .iter()
                        .find_map(|key| line[key].as_u64()),
                },
                // The task list is told whole each time it changes.
                Some("tool_use") if block["name"] == "TodoWrite" => {
                    let todos = block["input"]["todos"].as_array().into_iter().flatten();
                    let tasks = todos.map(|todo| Task {
                        text: word(todo, "content"),
                        state: task_state(&todo["status"]),
                    });
                    let row = Row::Tasks { tasks: tasks.collect() };
                    events.extend(item(block["id"].as_str(), line, row).map(Event::Item));
                    continue;
                }
                // The task tools and Claude's desktop app's plan change the list a task at a time.
                Some("tool_use")
                    if TASK_TOOLS.contains(&block["name"].as_str().unwrap_or_default()) =>
                {
                    let changed =
                        self.plan(&word(block, "name"), &block["input"], &word(block, "id"));
                    if changed {
                        let row = self.task_row();
                        events.extend(item(block["id"].as_str(), line, row).map(Event::Item));
                    }
                    continue;
                }
                Some("tool_use") => {
                    // Claude's desktop app's next-step box checks off the task in hand, and is a step of its own.
                    if block["name"] == WRAP_UP && self.finish() {
                        let row = self.task_row();
                        let id = format!("{}:tasks", word(block, "id"));
                        events.extend(item(Some(&id), line, row).map(Event::Item));
                    }
                    let row = Row::Step(step(&word(block, "name"), &block["input"]));
                    if let Some(step) = item(block["id"].as_str(), line, row) {
                        self.running.insert(step.id.clone(), step.clone());
                        events.push(Event::Item(step));
                    }
                    continue;
                }
                _ => continue,
            };
            events.extend(item(Some(&format!("{id}:{place}")), line, row).map(Event::Item));
        }
        events
    }

    /// The place in message `id` of the first block `line` holds. A record
    /// says it, a frame follows the block that streamed, and otherwise blocks
    /// are counted as they come.
    fn place(&self, id: &str, line: &Value) -> u64 {
        let streaming = self.streaming.as_ref().filter(|(message, _)| message == id);
        let counted = (self.counted.0 == id).then_some(self.counted.1);
        let told = line["apiBlockIndex"].as_u64().or(streaming.map(|(_, place)| *place));
        told.or(counted).unwrap_or_default()
    }

    /// What the person typed, and the results of the steps the agent ran.
    fn person(&mut self, line: &Value) -> Vec<Event> {
        if let Some(summary) = self.summary(line) {
            return summary;
        }
        if line["isMeta"] == true || line["isSynthetic"] == true {
            return Vec::new();
        }
        let content = &line["message"]["content"];
        let mut typed = content.as_str().map(str::to_owned).into_iter().collect::<Vec<_>>();
        let (mut events, mut pictures) = (Vec::new(), 0);
        for block in content.as_array().into_iter().flatten() {
            match block["type"].as_str() {
                Some("text") => typed.push(word(block, "text")),
                Some("image") => pictures += 1,
                Some("tool_result") => events.extend(self.result(block, line)),
                _ => {}
            }
        }
        let said = typed.join("\n\n");
        let row = if said.trim_start().starts_with(STOPPED) {
            Some(Row::note(Noted::Stopped))
        } else {
            let said =
                self::typed(&said).or_else(|| (pictures > 0).then(|| (By::You, String::new())));
            said.map(|(by, text)| Row::Said { by, text, pictures })
        };
        events.extend(row.and_then(|row| item(line["uuid"].as_str(), line, row)).map(Event::Item));
        events
    }

    /// The summary a compaction left, which the person did not type: the
    /// compaction's note holds it, to unfold. A record marks it; as the agent
    /// runs, it is the message after the compaction in the agent's own words.
    fn summary(&mut self, line: &Value) -> Option<Vec<Event>> {
        let content = &line["message"]["content"];
        let text = content.as_str().map(str::to_owned).or_else(|| {
            let blocks = content.as_array()?.iter();
            Some(blocks.filter_map(|block| block["text"].as_str()).collect::<Vec<_>>().join("\n"))
        })?;
        let marked = line["isCompactSummary"] == true;
        if !(marked || self.compacted.is_some() && text.starts_with(SUMMARY)) {
            return None;
        }
        let Some(mut note) = self.compacted.take() else { return Some(Vec::new()) };
        note.row = Row::Note { note: Noted::Compacted, text };
        Some(vec![Event::Item(*note)])
    }

    /// Changes the task list as a call of `tool` with `input` does, `call`
    /// naming the call, and tells whether it changed.
    fn plan(&mut self, tool: &str, input: &Value, call: &str) -> bool {
        match tool {
            "TaskCreate" => {
                let id = (self.tasks.len() + 1).to_string();
                self.listing.insert(call.to_owned(), Listing::Made(self.tasks.len()));
                self.tasks.push((id, Task { text: word(input, "subject"), state: State::Pending }));
            }
            "TaskUpdate" => {
                let id = word(input, "taskId");
                let Some(at) = self.tasks.iter().position(|(task, _)| *task == id) else {
                    return false;
                };
                if input["status"] == "deleted" {
                    self.tasks.remove(at);
                    return true;
                }
                let task = &mut self.tasks[at].1;
                if !input["status"].is_null() {
                    task.state = task_state(&input["status"]);
                }
                if let Some(subject) = input["subject"].as_str() {
                    subject.clone_into(&mut task.text);
                }
            }
            "TaskList" => {
                self.listing.insert(call.to_owned(), Listing::All);
                return false;
            }
            // Claude's desktop app gives its plan whole, or moves it on a step.
            _ => {
                if let Some(items) = input["items"].as_array() {
                    let task = |(at, item): (usize, &Value)| {
                        (
                            at.to_string(),
                            Task {
                                text: word(item, "content"),
                                state: task_state(&item["status"]),
                            },
                        )
                    };
                    self.tasks = items.iter().enumerate().map(task).collect();
                }
                let mut set = |nth: Option<u64>, to: State| {
                    let at = nth.and_then(|nth| usize::try_from(nth).ok()?.checked_sub(1));
                    if let Some((_, task)) = at.and_then(|at| self.tasks.get_mut(at)) {
                        task.state = to;
                    }
                };
                for nth in input["done"].as_array().into_iter().flatten() {
                    set(nth.as_u64(), State::Done);
                }
                set(input["start"].as_u64(), State::Running);
                if input["advance"] == true {
                    let now = self.tasks.iter().position(|(_, task)| task.state == State::Running);
                    if let Some(now) = now {
                        self.tasks[now].1.state = State::Done;
                    }
                    let next = self.tasks.iter_mut().find(|(_, task)| task.state == State::Pending);
                    if let Some((_, next)) = next {
                        next.state = State::Running;
                    }
                }
            }
        }
        true
    }

    /// The step a `tool_result` block ends, with what it answered.
    fn result(&mut self, block: &Value, line: &Value) -> Option<Event> {
        let call = block["tool_use_id"].as_str()?;
        if let Some(listing) = self.listing.remove(call) {
            return self.listed(listing, call, line);
        }
        let mut ended = self.running.remove(call)?;
        let took =
            millis(&line["timestamp"]).zip(ended.at).map(|(end, start)| end.saturating_sub(start));
        if let Row::Step(step) = &mut ended.row {
            step.state = if block["is_error"] == true { State::Failed } else { State::Done };
            step.took = took;
            (step.output, step.cut) = clipped(&told(&block["content"]));
            step.pictures = images(&block["content"]).count();
            let result = ["tool_use_result", "toolUseResult"].iter().map(|key| &line[key]);
            let result: Vec<&Value> = result.filter(|result| result.is_object()).collect();
            step.hunks =
                result.iter().flat_map(|result| hunks(&result["structuredPatch"])).collect();
            // Answers are kept by the question they answer.
            if let Some(given) = result.iter().find_map(|result| result["answers"].as_object()) {
                for asked in &mut step.asked {
                    asked.answer = given.get(&asked.question).map(answers).unwrap_or_default();
                }
                step.output.clear();
            }
            // A sub-agent keeps its own record, under its ID.
            step.agent = (result.iter())
                .find_map(|result| result["agentId"].as_str())
                .filter(|_| step.does == Does::Agent)
                .map(str::to_owned);
        }
        Some(Event::Item(ended))
    }

    /// The task list as it stands.
    fn task_row(&self) -> Row {
        Row::Tasks { tasks: self.tasks.iter().map(|(_, task)| task.clone()).collect() }
    }

    /// Marks the tasks in hand done, as the end of a turn in Claude's desktop
    /// app does, telling whether any was.
    fn finish(&mut self) -> bool {
        let mut any = false;
        for (_, task) in &mut self.tasks {
            if task.state == State::Running {
                task.state = State::Done;
                any = true;
            }
        }
        any
    }

    /// What the result of a call of a task tool tells: the ID a new task was
    /// given, or the whole list, told again.
    fn listed(&mut self, listing: Listing, call: &str, line: &Value) -> Option<Event> {
        let result = ["tool_use_result", "toolUseResult"]
            .iter()
            .map(|key| &line[key])
            .find(|result| result.is_object())?;
        match listing {
            Listing::Made(at) => {
                let (id, _) = self.tasks.get_mut(at)?;
                *id = word(&result["task"], "id");
                None
            }
            Listing::All => {
                let tasks = result["tasks"].as_array()?;
                self.tasks = (tasks.iter())
                    .map(|task| {
                        let state = task_state(&task["status"]);
                        (word(task, "id"), Task { text: word(task, "subject"), state })
                    })
                    .collect();
                item(Some(&format!("{call}:listed")), line, self.task_row()).map(Event::Item)
            }
        }
    }

    /// A block as it streams: the row begins, then its text comes in pieces.
    fn stream(&mut self, line: &Value) -> Vec<Event> {
        let event = &line["event"];
        let (Some(message), Some(place)) =
            (line["api_message_id"].as_str(), event["index"].as_u64())
        else {
            return Vec::new();
        };
        let id = format!("{message}:{place}");
        let told = match event["type"].as_str() {
            Some("content_block_start") => {
                self.streaming = Some((message.to_owned(), place));
                let row = match event["content_block"]["type"].as_str() {
                    Some("text") => Row::Said { by: By::Agent, text: String::new(), pictures: 0 },
                    Some("thinking") => Row::Thought { text: String::new(), took: None },
                    // A tool's input streams as broken JSON; the call comes whole a moment later.
                    _ => return Vec::new(),
                };
                item(Some(&id), line, row).map(Event::Item)
            }
            Some("content_block_delta") => {
                let delta = &event["delta"];
                let text = ["text", "thinking"].iter().find_map(|key| delta[key].as_str());
                text.filter(|text| !text.is_empty())
                    .map(|text| Event::More { id, text: text.to_owned() })
            }
            Some("content_block_stop") => {
                self.streaming = None;
                None
            }
            _ => None,
        };
        told.into_iter().collect()
    }
}

/// A row under `id`, made when `line` says, by the sub-agent it names if one did.
fn item(id: Option<&str>, line: &Value, row: Row) -> Option<Item> {
    let within = line["parent_tool_use_id"].as_str().map(str::to_owned);
    Some(Item { id: id?.to_owned(), within, at: millis(&line["timestamp"]), row })
}

/// What a typed message reads as, and whose word it is: the person's text, a
/// command as they typed it, or what a command of the agent's own printed,
/// which the agent says as itself when it runs as a chat.
fn typed(text: &str) -> Option<(By, String)> {
    let between =
        |open: &str, close: &str| Some(text.split_once(open)?.1.split_once(close)?.0.trim());
    let start = text.trim_start();
    // A skill's is headed by its name in `<command-message>` instead.
    if start.starts_with("<command-name>") || start.starts_with("<command-message>") {
        let name = between("<command-name>", "</command-name>")?;
        let args = between("<command-args>", "</command-args>").unwrap_or_default();
        return Some((By::You, format!("{name} {args}").trim().to_owned()));
    }
    if let Some((open, close)) = PRINTED.iter().find(|(open, _)| start.starts_with(open)) {
        let printed = unhooked(between(open, close)?);
        // A bare "Compacted" only repeats the compaction's note.
        if printed.is_empty() || printed == "Compacted" {
            return None;
        }
        // It is Markdown, but a `$` in it is a shell's, as a hook's command, never the start of maths.
        return Some((By::Agent, printed.replace('$', "\\$")));
    }
    let own = start.is_empty() || OWN.iter().any(|own| start.starts_with(own));
    (!own).then(|| (By::You, text.to_owned()))
}

/// What a command printed without the reports of hooks that went well, as
/// `PreCompact [command] completed successfully: {}`; a failed one stays.
fn unhooked(printed: &str) -> String {
    let report = |line: &str| {
        if !line.contains("] completed successfully") {
            return None;
        }
        line.match_indices(" [").map(|(at, _)| at).find(|&at| {
            let event = line[..at].rsplit(' ').next().unwrap_or_default();
            event.len() > 2
                && event.starts_with(|c: char| c.is_ascii_uppercase())
                && event.chars().all(|c| c.is_ascii_alphabetic())
        })
    };
    let lines = printed.lines().map(|line| match report(line) {
        Some(at) => line[..at].rsplit_once(' ').map_or("", |(kept, _)| kept).trim_end(),
        None => line,
    });
    lines.filter(|line| !line.trim().is_empty()).collect::<Vec<_>>().join("\n").trim().to_owned()
}

/// The `nth` picture of what the person said in the row `row`, if `line` is
/// that row's line.
fn picture(line: &str, row: &str, nth: usize) -> Option<Picture> {
    // Only a line that names the row is read whole, for a picture makes a long one.
    let line: Value = line.contains(row).then(|| serde_json::from_str(line).ok())??;
    let content = &line["message"]["content"];
    // The row is what the person said, or a step whose result holds pictures.
    let blocks = if line["uuid"] == row {
        content
    } else {
        let blocks = content.as_array()?.iter();
        &blocks
            .filter(|block| block["type"] == "tool_result")
            .find(|block| block["tool_use_id"] == row)?["content"]
    };
    let source = &images(blocks).nth(nth)?["source"];
    Some(Picture { kind: word(source, "media_type"), data: word(source, "data") })
}

/// The pictures among a message's or a result's blocks.
fn images(content: &Value) -> impl Iterator<Item = &Value> {
    content.as_array().into_iter().flatten().filter(|block| block["type"] == "image")
}

/// How a task stands, as every task tool says.
fn task_state(status: &Value) -> State {
    match status.as_str() {
        Some("completed") => State::Done,
        Some("in_progress") => State::Running,
        _ => State::Pending,
    }
}

/// The tools that build the agent's task list: Claude Code's own, and the
/// plan Claude's desktop app keeps, whose sessions Claude Code records.
const TASK_TOOLS: [&str; 4] =
    ["TaskCreate", "TaskUpdate", "TaskList", "mcp__ccd_turn__update_plan"];

/// The next-step box Claude's desktop app shows as a turn ends: what is now
/// true, and what it asks the person, with buttons that answer.
const WRAP_UP: &str = "mcp__ccd_turn__wrap_up";

/// A tool call as a step: what kind of work it is, and what names it.
fn step(tool: &str, input: &Value) -> Step {
    let given = |key: &str| input[key].as_str().map(str::to_owned);
    let path = PATHS.iter().find_map(|key| given(key));
    // The questions it asks, to be answered when its result comes.
    let asked = if tool == "AskUserQuestion" { asked(&input["questions"]) } else { Vec::new() };
    let (does, title) = match tool {
        "Bash" => (Does::Run, given("description").or_else(|| given("command"))),
        "Read" => (Does::Read, path.clone()),
        _ if EDITS.contains(&tool) => (Does::Edit, path.clone()),
        "Grep" | "Glob" => (Does::Search, given("pattern")),
        "WebSearch" | "ToolSearch" => (Does::Search, given("query")),
        "WebFetch" => (Does::Fetch, given("url")),
        "Agent" | "Task" => (Does::Agent, given("description")),
        "AskUserQuestion" => (Does::Other, asked.first().map(|first| first.question.clone())),
        "Skill" => (Does::Other, given("skill")),
        // A tool of an MCP server, `mcp__server__tool`, reads as the two names.
        _ => (Does::Other, tool.strip_prefix("mcp__").map(|name| name.replace("__", " · "))),
    };
    Step {
        does,
        title: title.unwrap_or_else(|| tool.to_owned()),
        input: given("command").unwrap_or_else(|| input.to_string()),
        path,
        line: input["offset"].as_u64(),
        asked,
        ..Step::running(tool)
    }
}

/// The ID of the agent's last message before the person said the row `row`,
/// which Claude Code resumes a fork up to, and none before the first; with
/// no row, its last message of all, for a fork of the whole session. The
/// fork goes on with the session's own model. Nothing where `lines` hold no
/// such message.
fn fork_point<'a>(lines: impl Iterator<Item = &'a str>, row: &str) -> Option<Point> {
    #[derive(Deserialize)]
    struct Head<'a> {
        #[serde(rename = "type")]
        kind: Option<&'a str>,
        uuid: Option<&'a str>,
        #[serde(rename = "isSidechain", default)]
        aside: bool,
    }
    let mut last = None;
    for head in lines.filter_map(|line| serde_json::from_str::<Head>(line).ok()) {
        if !row.is_empty() && head.uuid == Some(row) {
            return Some(Point { last, ran: Vec::new() });
        }
        if head.kind == Some("assistant") && !head.aside {
            last = head.uuid.map(str::to_owned);
        }
    }
    // No row is the whole session, through the agent's last message.
    (row.is_empty() && last.is_some()).then(|| Point { last, ran: Vec::new() })
}

/// What a tool answered: a string, or the text of its blocks.
fn told(content: &Value) -> String {
    let blocks = content.as_array().into_iter().flatten();
    let texts: Vec<_> = blocks.filter_map(|block| block["text"].as_str()).collect();
    content.as_str().map_or_else(|| texts.join("\n"), str::to_owned)
}

/// An edit's hunks, as its result tells them.
fn hunks(patch: &Value) -> Vec<Hunk> {
    let hunk = |hunk: &Value| {
        let lines = hunk["lines"].as_array()?.iter().filter_map(Value::as_str);
        Some(Hunk {
            old: hunk["oldStart"].as_u64()?,
            new: hunk["newStart"].as_u64()?,
            lines: lines.map(str::to_owned).collect(),
        })
    };
    patch.as_array().into_iter().flatten().filter_map(hunk).collect()
}

/// What the agent waits for: an answer to its questions, or leave to use a tool.
fn ask(line: &Value) -> Option<Event> {
    let request = &line["request"];
    if request["subtype"] != "can_use_tool" {
        return None;
    }
    let about = if request["tool_name"] == "AskUserQuestion" {
        let asked = request["input"]["questions"].as_array().into_iter().flatten();
        // The person may always answer in words of their own.
        let questions = asked.map(|asked| question(asked, asked["multiSelect"] == true, true));
        About::Question { questions: questions.collect() }
    } else if request["tool_name"] == "ExitPlanMode" {
        About::Plan { plan: word(&request["input"], "plan") }
    } else {
        let tool = ["display_name", "tool_name"].iter().find_map(|key| request[key].as_str())?;
        let always = always(&request["permission_suggestions"]);
        About::Allow { tool: tool.to_owned(), what: word(request, "description"), always }
    };
    Some(Event::Ask(Ask {
        id: line["request_id"].as_str()?.to_owned(),
        step: request["tool_use_id"].as_str().map(str::to_owned),
        about,
    }))
}

/// What the agent proposes to be allowed from now on, in a few words: the
/// first of its suggestions, which is a rule to add or a mode to take.
fn always(suggestions: &Value) -> Option<String> {
    let first = suggestions.as_array()?.first()?;
    let rule = &first["rules"][0];
    Some(match (first["type"].as_str()?, rule["toolName"].as_str(), rule["ruleContent"].as_str()) {
        ("setMode", ..) if first["mode"] == "acceptEdits" => "Allow edits this session".into(),
        ("addRules", Some(tool), Some(rule)) => format!("Always allow {tool}({rule})"),
        ("addRules", Some(tool), None) => format!("Always allow {tool}"),
        _ => "Always allow".into(),
    })
}

/// A model the agent offers: what it is asked for by, and the model that is.
struct Model {
    offer: Offer,
    resolved: String,
    efforts: Vec<String>,
}

/// An agent as its chat runs it: what it has printed that is not yet a whole
/// line, what it waits to be answered, what it says of itself, and its word
/// on why it could not go on.
#[derive(Default)]
struct Live {
    decoder: Decoder,
    /// The start of a line whose end is still to come.
    rest: String,
    /// What the agent asked and nobody has answered, by the request's ID.
    asks: HashMap<String, Value>,
    /// The last lines it printed that were no frame.
    said: Said,
    /// The models it offers.
    models: Vec<Model>,
    /// What it runs with now, as far as it has said.
    model: Option<String>,
    effort: Option<String>,
    mode: Option<String>,
    /// The model and effort chosen since the last turn began, which go with
    /// the next as in Claude's desktop app: changed in a turn, the model
    /// would change midway and Claude Code would note it inside the turn.
    next: HashMap<String, String>,
    /// Those asked for before the message that takes them, until answered.
    asking: HashMap<String, String>,
    /// What waits to be sent until those are answered.
    held: String,
    /// Whether a turn is under way, from what starts it to its result.
    turning: bool,
    /// Counts the changes the agent refused.
    refused: u64,
    /// What is being put back, by the number of the request: the row it goes
    /// back to, and once a dry run named them, the files.
    restoring: HashMap<u64, (String, Vec<String>)>,
    /// Counts what was asked to be put back.
    restored: u64,
}

/// What asks the agent who it is, which it answers before it takes a turn.
const HELLO: &str = "{\"type\":\"control_request\",\"request_id\":\"hello\",\"request\":{\"subtype\":\"initialize\",\"hooks\":null}}\n";
/// What asks which model and effort it runs with, after its greeting and
/// after each turn, which may have changed them: a command can.
const APPLIED: &str = "{\"type\":\"control_request\",\"request_id\":\"applied\",\"request\":{\"subtype\":\"get_settings\"}}\n";
/// What asks how full its context is, after its greeting and each turn.
const CONTEXT: &str = "{\"type\":\"control_request\",\"request_id\":\"context\",\"request\":{\"subtype\":\"get_context_usage\"}}\n";
/// What stops the turn it is taking.
const STOP: &str = "{\"type\":\"control_request\",\"request_id\":\"stop\",\"request\":{\"subtype\":\"interrupt\"}}\n";

impl Driver for Live {
    fn hello(&mut self) -> String {
        [HELLO, APPLIED, CONTEXT].concat()
    }

    fn take(&mut self, printed: &str) -> (Vec<Event>, String) {
        let (mut events, mut back) = (Vec::new(), String::new());
        for line in crate::chat::whole_lines(&mut self.rest, printed) {
            let told = self.decoder.read(&line);
            match serde_json::from_str::<Value>(&line) {
                // An ask is kept whole, for its answer gives back what it held.
                Ok(frame) if frame["request"]["subtype"] == "can_use_tool" => {
                    let id = frame["request_id"].as_str().unwrap_or_default().to_owned();
                    self.asks.insert(id, frame["request"].clone());
                }
                // Any other request, such as an MCP server's form, Deck does not
                // answer, so it is refused at once and the agent never waits on it.
                Ok(frame) if frame["type"] == "control_request" => {
                    let id = &frame["request_id"];
                    let error = serde_json::json!({ "subtype": "error", "request_id": id, "error": "Deck does not answer this" });
                    let refusal =
                        serde_json::json!({ "type": "control_response", "response": error });
                    back += &crate::chat::line(&refusal);
                }
                // A turn that ends leaves nothing asked.
                Ok(frame) if frame["type"] == "result" => {
                    self.asks.clear();
                    self.turning = false;
                }
                // A call with its result was let run, maybe before Deck last let the agent go.
                Ok(frame) if frame["type"] == "user" => {
                    let blocks = frame["message"]["content"].as_array().into_iter().flatten();
                    for call in blocks.filter_map(|block| block["tool_use_id"].as_str()) {
                        self.asks.retain(|_, request| request["tool_use_id"] != call);
                    }
                }
                Ok(frame)
                    if frame["response"]["request_id"]
                        .as_str()
                        .is_some_and(|id| id.starts_with("restore:")) =>
                {
                    let (told, next) = self.restoring(&frame);
                    events.extend(told);
                    back += &next;
                }
                Ok(frame) if frame["response"]["subtype"] == "error" => {
                    events.extend(self.refusal(&frame["response"]));
                }
                Ok(frame) => events.extend(self.facts(&frame)),
                Err(_) if line.trim().is_empty() => {}
                Err(_) => self.said.keep(&line),
            }
            events.extend(told);
        }
        // What was asked and answered among these lines, as a keeper found again tells them, is asked no more.
        events
            .retain(|event| !matches!(event, Event::Ask(ask) if !self.asks.contains_key(&ask.id)));
        if events.iter().any(|event| matches!(event, Event::Turn(_))) {
            back += &[APPLIED, CONTEXT].concat();
        }
        // The message goes once the agent has answered the changes it takes.
        if self.asking.is_empty() {
            back += &std::mem::take(&mut self.held);
        }
        (events, back)
    }

    fn said(&self) -> Option<String> {
        self.said.told()
    }

    fn send(&mut self, text: &str, pictures: &[Picture]) -> (String, Vec<Event>) {
        let picture = |picture: &Picture| {
            let source = serde_json::json!({ "type": "base64", "media_type": picture.kind, "data": picture.data });
            serde_json::json!({ "type": "image", "source": source })
        };
        let content = if pictures.is_empty() {
            Value::from(text)
        } else {
            let said =
                (!text.is_empty()).then(|| serde_json::json!({ "type": "text", "text": text }));
            said.into_iter().chain(pictures.iter().map(picture)).collect()
        };
        let message = serde_json::json!({ "role": "user", "content": content });
        let said = serde_json::json!({ "type": "user", "message": message, "parent_tool_use_id": null, "session_id": "" });
        let said = line(&said);
        let starts = !std::mem::replace(&mut self.turning, true);
        // Behind a message still held, a message waits its turn.
        if !self.held.is_empty() {
            self.held += &said;
            return (String::new(), Vec::new());
        }
        // A message that starts a turn takes what was chosen since the last,
        // and goes once the agent has made those changes, so the whole turn
        // runs with them. One sent into a turn leaves them for the next.
        if !starts || self.next.is_empty() {
            return (said, Vec::new());
        }
        let mut asked = String::new();
        for (name, value) in std::mem::take(&mut self.next) {
            asked += &change(&name, &value).unwrap_or_default();
            self.asking.insert(name, value);
        }
        self.held = said;
        (asked, Vec::new())
    }

    /// Claude Code takes the mode at once, as it decides what to ask leave
    /// for. The model and effort are taken with the next turn, so they are
    /// told at once as chosen; a choice of what runs now chooses nothing.
    fn set(&mut self, name: &str, value: &str) -> Result<(String, Vec<Event>)> {
        let asked = change(name, value)?;
        if name == "mode" {
            return Ok((asked, Vec::new()));
        }
        if self.runs_with(name, value) {
            self.next.remove(name);
        } else {
            self.next.insert(name.to_owned(), value.to_owned());
        }
        let facts = Facts { settings: self.settings(), ..Facts::default() };
        Ok((String::new(), vec![Event::Facts(facts)]))
    }

    /// Stops the turn, and with it a message still held, which goes first
    /// so that its turn is the one that ends.
    fn stop(&mut self) -> String {
        std::mem::take(&mut self.held) + STOP
    }

    fn halt(&mut self, job: &str) -> Result<String> {
        let request = serde_json::json!({ "subtype": "stop_task", "task_id": job });
        let asked = serde_json::json!({ "type": "control_request", "request_id": format!("halt:{job}"), "request": request });
        Ok(line(&asked))
    }

    /// Asks first which files would go back, as only that answer names them.
    fn restore(&mut self, row: &str) -> Result<String> {
        self.restored += 1;
        self.restoring.insert(self.restored, (row.to_owned(), Vec::new()));
        Ok(rewind(self.restored, row, true))
    }

    fn answer(&mut self, id: &str, answer: Answer) -> Result<(String, Vec<Event>)> {
        let request = self.asks.remove(id).context("That is no longer asked")?;
        let mut input = request["input"].clone();
        let response = match answer {
            Answer::Allow => serde_json::json!({ "behavior": "allow", "updatedInput": input }),
            Answer::Always => serde_json::json!({
                "behavior": "allow",
                "updatedInput": input,
                "updatedPermissions": request["permission_suggestions"],
            }),
            Answer::Deny { note } => {
                let message =
                    if note.trim().is_empty() { "The person declined.".into() } else { note };
                serde_json::json!({ "behavior": "deny", "message": message })
            }
            // Each question is answered under its own text, several choices as one line.
            Answer::Choices { choices } => {
                let asked = input["questions"].as_array().cloned().unwrap_or_default();
                let answers: serde_json::Map<String, Value> = (asked.iter().zip(choices))
                    .filter(|(_, chosen)| !chosen.is_empty())
                    .map(|(question, chosen)| {
                        (word(question, "question"), chosen.join(", ").into())
                    })
                    .collect();
                input["answers"] = answers.into();
                serde_json::json!({ "behavior": "allow", "updatedInput": input })
            }
        };
        let reply =
            serde_json::json!({ "subtype": "success", "request_id": id, "response": response });
        // The answers come back with the step's result.
        let back = line(&serde_json::json!({ "type": "control_response", "response": reply }));
        Ok((back, Vec::new()))
    }
}

impl Live {
    /// Whether the agent runs with `value` for `name` now, with nothing else
    /// asked for it.
    fn runs_with(&self, name: &str, value: &str) -> bool {
        if self.asking.contains_key(name) {
            return false;
        }
        if name == "effort" {
            return self.effort.as_deref() == Some(value);
        }
        // A model is asked for by the name it is offered under, and runs by its own.
        let offered = |now: &str| {
            self.models.iter().any(|model| model.offer.value == value && model.resolved == now)
        };
        self.model.as_deref().is_some_and(|now| now == value || offered(now))
    }

    /// What the agent's refusal of a change tells: a note of why, and the
    /// setting as it is.
    fn refusal(&mut self, response: &Value) -> Vec<Event> {
        let id = response["request_id"].as_str().unwrap_or_default();
        let Some((name, value)) = id.strip_prefix("set:").and_then(|set| set.split_once(':'))
        else {
            return Vec::new();
        };
        self.asking.remove(name);
        self.refused += 1;
        let settings = self.settings();
        let setting = settings.iter().find(|setting| setting.name == name);
        let offer =
            setting.and_then(|setting| setting.choices.iter().find(|offer| offer.value == value));
        let label = offer.map_or(value, |offer| offer.label.as_str());
        let error = response["error"].as_str().unwrap_or("it was refused");
        let text = format!("Could not set {name} to {label}: {error}");
        let row = Row::Note { note: Noted::Failed, text };
        let item = Item { id: format!("set:{}", self.refused), within: None, at: None, row };
        vec![Event::Item(item), Event::Facts(Facts { settings, ..Facts::default() })]
    }

    /// What an answer about putting files back tells: from a dry run, the
    /// files, which are then put back, or a note that there are none; from
    /// putting them back, a note naming them.
    fn restoring(&mut self, frame: &Value) -> (Option<Event>, String) {
        let response = &frame["response"];
        let body = &response["response"];
        let id = response["request_id"].as_str().unwrap_or_default();
        let number = id.split(':').nth(1).and_then(|number| number.parse().ok());
        let Some((number, (row, files))) =
            number.and_then(|number| Some((number, self.restoring.remove(&number)?)))
        else {
            return (None, String::new());
        };
        let note = |note: Noted, text: String| {
            let row = Row::Note { note, text };
            Some(Event::Item(Item { id: format!("restore:{number}"), within: None, at: None, row }))
        };
        let error = response["error"].as_str().or(body["error"].as_str());
        if let Some(error) = error.filter(|_| body["canRewind"] != true) {
            return (note(Noted::Failed, error.to_owned()), String::new());
        }
        if !id.ends_with(":dry") {
            let text = match files.len() {
                1..=3 => format!("Put back {}", files.join(", ")),
                many => format!("Put back {many} files"),
            };
            return (note(Noted::Restored, text), String::new());
        }
        let named: Vec<String> = (body["filesChanged"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .map(|path| path.rsplit('/').next().unwrap_or(path).to_owned())
            .collect();
        if named.is_empty() {
            return (note(Noted::Restored, "No file had changed since then".into()), String::new());
        }
        let back = rewind(number, &row, false);
        self.restoring.insert(number, (row, named));
        (None, back)
    }

    /// What a frame tells of the agent itself, if that is new: what it
    /// offers, in its answer to [`HELLO`], and what it runs with.
    fn facts(&mut self, frame: &Value) -> Option<Event> {
        let word = |value: &Value| value.as_str().map(str::to_owned);
        let before = (self.model.clone(), self.effort.clone(), self.mode.clone());
        let mut facts = Facts::default();
        match (frame["type"].as_str()?, frame["subtype"].as_str()) {
            ("control_response", _) if frame["response"]["subtype"] == "success" => {
                let (id, body) = (&frame["response"]["request_id"], &frame["response"]["response"]);
                let set = id.as_str()?.strip_prefix("set:").and_then(|set| set.split_once(':'));
                match (id.as_str()?, set) {
                    ("hello", _) => {
                        self.models = models(&body["models"]);
                        self.mode = word(&body["current_permission_mode"]).or(self.mode.take());
                        facts.commands = Some(commands(&body["commands"]));
                        facts.settings = self.settings();
                    }
                    ("applied", _) => {
                        self.model = word(&body["applied"]["model"]).or(self.model.take());
                        self.effort = word(&body["applied"]["effort"]).or(self.effort.take());
                    }
                    ("context", _) => facts.context = context(body),
                    (_, Some((name, value))) => {
                        match name {
                            "model" => self.model = word(&body["model"]).or(self.model.take()),
                            "effort" => self.effort = Some(value.to_owned()),
                            _ => self.mode = Some(value.to_owned()),
                        }
                        // What was shown as asked for is shown as the agent has it.
                        self.asking.remove(name);
                        facts.settings = self.settings();
                    }
                    _ => {}
                }
            }
            // A turn begins, though not one Deck began, as a keeper found again tells.
            ("system", Some("init")) => {
                self.turning = true;
                self.model = word(&frame["model"]).or(self.model.take());
                self.mode = word(&frame["permissionMode"]).or(self.mode.take());
            }
            ("system", Some("status")) => {
                self.mode = word(&frame["permissionMode"]).or(self.mode.take());
            }
            ("system", Some("commands_changed")) => {
                facts.commands = Some(commands(&frame["commands"])).filter(|told| !told.is_empty());
            }
            ("system", Some("background_tasks_changed")) => {
                let tasks = frame["tasks"].as_array().into_iter().flatten();
                let job = |task: &Value| Job {
                    id: self::word(task, "task_id"),
                    title: self::word(task, "description"),
                    does: if task["task_type"] == "local_agent" { Does::Agent } else { Does::Run },
                };
                facts.jobs = Some(tasks.map(job).collect());
            }
            _ => {}
        }
        if before != (self.model.clone(), self.effort.clone(), self.mode.clone()) {
            facts.settings = self.settings();
        }
        (facts != Facts::default()).then_some(Event::Facts(facts))
    }

    /// What a person may change of the agent, with what each is now. A model
    /// is told by the name it is asked for by, and one the agent does not
    /// offer by its own. What was chosen for the next turn, or asked for and
    /// not yet answered, is told in place of what runs now.
    fn settings(&self) -> Vec<Setting> {
        let chosen = |name: &str| self.next.get(name).or_else(|| self.asking.get(name));
        let runs = match chosen("model") {
            Some(value) => self.models.iter().find(|model| &model.offer.value == value),
            None => self.models.iter().find(|model| Some(&model.resolved) == self.model.as_ref()),
        };
        // A model thinks as hard as it is told only if it has levels to be told.
        let efforts = runs.map_or(&[][..], |model| &model.efforts);
        let efforts = efforts.iter().map(|level| Offer::new(level, &effort_label(level), ""));
        let named = (chosen("model").cloned())
            .or_else(|| runs.map(|model| model.offer.value.clone()))
            .or(self.model.clone());
        let effort = chosen("effort").cloned().or(self.effort.clone());
        let modes = MODES.iter().map(|(value, label, detail)| Offer::new(value, label, detail));
        let offered = self.models.iter().map(|m| m.offer.clone()).collect();
        vec![
            Setting::new("model", "Model", named, offered),
            Setting::new("effort", "Effort", effort, efforts.collect()),
            Setting::new("mode", "Mode", self.mode.clone(), modes.collect()),
        ]
    }
}

/// The models an agent's greeting offers. Its `default` is left out where it
/// is one of the others, so that each model is offered once.
fn models(offered: &Value) -> Vec<Model> {
    let all: Vec<Model> = (offered.as_array().into_iter().flatten())
        .map(|model| Model {
            offer: Offer::new(
                &word(model, "value"),
                &word(model, "displayName"),
                &word(model, "description"),
            ),
            resolved: word(model, "resolvedModel"),
            efforts: (model["supportedEffortLevels"].as_array().into_iter().flatten())
                .filter_map(|level| level.as_str().map(str::to_owned))
                .collect(),
        })
        .collect();
    let twice: Vec<bool> = (all.iter())
        .map(|model| {
            model.offer.value == "default"
                && all
                    .iter()
                    .any(|other| other.offer.value != "default" && other.resolved == model.resolved)
        })
        .collect();
    all.into_iter().zip(twice).filter(|(_, twice)| !twice).map(|(model, _)| model).collect()
}

/// How full the agent's context is, as its answer to `get_context_usage` says.
fn context(usage: &Value) -> Option<Fill> {
    Some(Fill {
        used: usage["totalTokens"].as_u64()?,
        window: usage["maxTokens"].as_u64().filter(|window| *window > 0)?,
    })
}

/// The request that changes the setting `name` to `value`. Its answer names
/// only the request, so the request names what it changes.
fn change(name: &str, value: &str) -> Result<String> {
    let request = match name {
        "model" => serde_json::json!({ "subtype": "set_model", "model": value }),
        "mode" => serde_json::json!({ "subtype": "set_permission_mode", "mode": value }),
        "effort" => serde_json::json!({
            "subtype": "apply_flag_settings",
            "settings": { "effortLevel": value },
        }),
        _ => anyhow::bail!("Claude Code has no setting called {name}"),
    };
    let id = format!("set:{name}:{value}");
    Ok(line(
        &serde_json::json!({ "type": "control_request", "request_id": id, "request": request }),
    ))
}

/// The request that puts files back as they were before the row `row`, or
/// with `dry` only names them, under the number `number`.
fn rewind(number: u64, row: &str, dry: bool) -> String {
    let request =
        serde_json::json!({ "subtype": "rewind_files", "user_message_id": row, "dry_run": dry });
    let id = format!("restore:{number}{}", if dry { ":dry" } else { "" });
    line(&serde_json::json!({ "type": "control_request", "request_id": id, "request": request }))
}

/// The commands an agent tells, without those it keeps for itself.
fn commands(told: &Value) -> Vec<Command> {
    (told.as_array().into_iter().flatten())
        .filter(|command| command["name"].as_str().is_some_and(|name| !name.starts_with("__")))
        .map(|command| Command {
            name: word(command, "name"),
            hint: word(command, "argumentHint"),
            detail: word(command, "description"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};

    use super::*;
    use crate::chat::{Driver, kept, rows};

    /// One short real turn, kept twice: what the agent printed in its
    /// structured mode, and what it wrote to its record.
    const FRAMES: &str = include_str!("../../../../../scripts/stand-ins/chat/claude.jsonl");
    const RECORD: &str = include_str!("../../../../../scripts/stand-ins/chat/claude-record.jsonl");

    /// What `lines` tell, read in order.
    fn read<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<Event> {
        let mut decoder = Decoder::default();
        lines.flat_map(|line| decoder.read(line)).collect()
    }

    /// What `live` tells of what the agent printed.
    fn take(live: &mut Live, printed: &str) -> Vec<Event> {
        live.take(printed).0
    }

    /// What the agent printed in the kept frames.
    fn printed() -> Result<Vec<String>> {
        Ok(kept(FRAMES, "out")?.iter().map(Value::to_string).collect())
    }

    fn step_of(item: &Item) -> Option<&Step> {
        match &item.row {
            Row::Step(step) => Some(step),
            _ => None,
        }
    }

    #[test]
    fn a_record_and_the_frames_of_one_turn_tell_the_same_rows() -> Result<()> {
        let printed = printed()?;
        let live = rows(&read(printed.iter().map(String::as_str)));
        let kept = rows(&read(RECORD.lines()));
        // The turn's word that a limit nears is not told: the plan's limits show that.
        assert_eq!(live.len(), 7);
        assert_eq!(live, kept);
        Ok(())
    }

    #[test]
    fn a_turn_reads_as_what_was_said_thought_and_done() -> Result<()> {
        let rows = rows(&read(RECORD.lines()));
        let kinds: Vec<_> = rows
            .iter()
            .map(|row| match &row.row {
                Row::Said { by: By::You, .. } => "you",
                Row::Said { by: By::Agent, .. } => "agent",
                Row::Thought { .. } => "thought",
                Row::Step(step) => step.tool.as_str(),
                Row::Note { .. } => "note",
                Row::Tasks { .. } => "tasks",
            })
            .collect();
        assert_eq!(kinds, ["you", "AskUserQuestion", "Read", "thought", "Edit", "Bash", "agent"]);
        assert!(
            matches!(&rows[0].row, Row::Said { text, .. } if text.starts_with("Use the AskUserQuestion tool"))
        );
        assert!(
            matches!(&rows[3].row, Row::Thought { text, took: Some(1491) } if text.contains("trailing newline"))
        );
        assert!(matches!(&rows[6].row, Row::Said { text, .. } if text.starts_with("I appended")));

        let steps: Vec<_> = rows.iter().filter_map(step_of).collect();
        assert!(steps.iter().all(|step| step.state == State::Done && !step.cut));
        let [asked, read, edit, ran] = steps[..] else { bail!("four steps, not {}", steps.len()) };
        assert_eq!(
            (asked.does, asked.title.as_str()),
            (Does::Other, "Which word should I add to notes.txt?")
        );
        assert_eq!((read.does, read.path.as_deref()), (Does::Read, Some("/work/demo/notes.txt")));
        assert_eq!(read.output, "1\tfirst line\n2\t");
        assert_eq!((edit.does, edit.title.as_str()), (Does::Edit, "/work/demo/notes.txt"));
        assert_eq!(
            edit.hunks,
            [Hunk { old: 1, new: 1, lines: vec![" first line".into(), "+alpha".into()] }]
        );
        assert_eq!(
            (ran.does, ran.title.as_str(), ran.input.as_str()),
            (Does::Run, "Show notes.txt contents", "cat notes.txt")
        );
        assert_eq!(ran.output, "first line\nalpha");
        // A step took as long as lay between its call and its result.
        assert_eq!((read.took, edit.took), (Some(35), Some(31)));
        Ok(())
    }

    #[test]
    fn frames_stream_what_is_written_ask_twice_and_end_the_turn() -> Result<()> {
        let printed = printed()?;
        let events = read(printed.iter().map(String::as_str));
        // What streamed into a row adds up to the row as it ends.
        for row in rows(&events) {
            let (Row::Said { by: By::Agent, text, .. } | Row::Thought { text, .. }) = &row.row
            else {
                continue;
            };
            let pieces = events.iter().filter_map(|event| match event {
                Event::More { id, text } if *id == row.id => Some(text.as_str()),
                _ => None,
            });
            assert_eq!(&pieces.collect::<String>(), text, "what streamed into {}", row.id);
        }

        let asks: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                Event::Ask(ask) => Some(ask),
                _ => None,
            })
            .collect();
        let [question, allow] = asks[..] else { bail!("two asks, not {}", asks.len()) };
        let About::Question { questions } = &question.about else {
            bail!("the first ask is a question")
        };
        let [asked] = &questions[..] else { bail!("one question, not {}", questions.len()) };
        assert_eq!(
            (asked.text.as_str(), asked.many),
            ("Which word should I add to notes.txt?", false)
        );
        assert_eq!(
            asked.choices.iter().map(|choice| choice.label.as_str()).collect::<Vec<_>>(),
            ["alpha", "beta"]
        );
        let always = Some("Allow edits this session".into());
        assert_eq!(
            allow.about,
            About::Allow { tool: "Edit".into(), what: "notes.txt".into(), always }
        );
        // Each ask names the step it is about.
        let steps = rows(&events);
        for ask in [question, allow] {
            assert!(
                steps.iter().any(|step| Some(&step.id) == ask.step.as_ref()),
                "the step of ask {}",
                ask.id
            );
        }

        assert_eq!(events.last(), Some(&Event::Turn(Turn { failed: false })));
        Ok(())
    }

    #[test]
    fn what_was_asked_and_answered_before_the_agent_was_found_again_is_asked_no_more() -> Result<()>
    {
        let printed = printed()?;
        let asks = |events: &[Event]| -> Vec<Ask> {
            let asks = events.iter().filter_map(|event| match event {
                Event::Ask(ask) => Some(ask.clone()),
                _ => None,
            });
            asks.collect()
        };
        // Kept until just before the turn ended, both asks were answered and their calls ran.
        let Some(end) = printed.iter().position(|line| line.contains(r#""type":"result""#)) else {
            bail!("the turn has no end")
        };
        let mut live = Live::default();
        assert!(asks(&live.found(&(printed[..end].join("\n") + "\n"))).is_empty());
        assert!(live.answer("anything", Answer::Allow).is_err());
        // Kept until the last ask, that one is still asked.
        let Some(last) = printed.iter().rposition(|line| line.contains("can_use_tool")) else {
            bail!("nothing was asked")
        };
        let mut live = Live::default();
        let [ask] = &asks(&live.found(&(printed[..=last].join("\n") + "\n")))[..] else {
            bail!("one ask")
        };
        assert!(live.answer(&ask.id, Answer::Allow).is_ok());
        Ok(())
    }

    #[test]
    fn a_live_agent_is_read_however_its_lines_come_and_answered_as_it_expects() -> Result<()> {
        let printed = printed()?;
        let text = printed.join("\n") + "\n";
        let letters: Vec<char> = text.chars().collect();
        let (mut live, mut events, mut answers) = (Live::default(), Vec::new(), Vec::new());
        // What it prints comes cut anywhere, and tells what whole lines tell.
        for piece in letters.chunks(997) {
            for event in take(&mut live, &piece.iter().collect::<String>()) {
                if let Event::Ask(ask) = &event {
                    let answer = match ask.about {
                        About::Question { .. } => {
                            Answer::Choices { choices: vec![vec!["alpha".into()]] }
                        }
                        _ => Answer::Allow,
                    };
                    answers.push(serde_json::from_str::<Value>(&live.answer(&ask.id, answer)?.0)?);
                    assert!(
                        live.answer(&ask.id, Answer::Allow).is_err(),
                        "an ask was answered twice"
                    );
                }
                events.push(event);
            }
        }
        assert_eq!(rows(&events), rows(&read(printed.iter().map(String::as_str))));

        // The answers are the lines the agent was in fact given when this turn was kept.
        let mut given = Vec::new();
        for line in FRAMES.lines() {
            let kept: Value = serde_json::from_str(line)?;
            if kept["way"] == "in" && kept["line"]["type"] == "control_response" {
                given.push(kept["line"].clone());
            }
        }
        assert_eq!(answers, given);

        // What it prints that is no frame is its word on what went wrong.
        assert_eq!(live.said(), None);
        assert_eq!(take(&mut live, "Not signed in\n"), []);
        assert_eq!(live.said().as_deref(), Some("Not signed in"));
        let told: Value =
            serde_json::from_str(&Live::default().send("Say \"hi\"\nthen stop", &[]).0)?;
        assert_eq!(told["message"]["content"], "Say \"hi\"\nthen stop");
        Ok(())
    }

    /// The settings `events` tell last, each as its name, what it is now and its choices' values.
    fn settings(events: &[Event]) -> Vec<(String, Option<String>, Vec<String>)> {
        let told = events.iter().rev().find_map(|event| match event {
            Event::Facts(facts) if !facts.settings.is_empty() => Some(&facts.settings),
            _ => None,
        });
        (told.into_iter().flatten())
            .map(|setting| {
                let choices = setting.choices.iter().map(|choice| choice.value.clone());
                (setting.name.clone(), setting.now.clone(), choices.collect())
            })
            .collect()
    }

    #[test]
    fn a_live_agent_tells_what_it_offers_and_what_it_runs_with() -> Result<()> {
        let printed = printed()?;
        let mut live = Live::default();
        let answered = |id: &str, body: Value| {
            let response =
                serde_json::json!({ "subtype": "success", "request_id": id, "response": body });
            format!("{}\n", serde_json::json!({ "type": "control_response", "response": response }))
        };
        let levels = ["low", "medium", "high", "xhigh", "max"].map(String::from).to_vec();
        let modes = MODES.map(|(mode, ..)| mode.to_owned()).to_vec();

        // Its greeting's answer offers its models, each once, its modes and its commands.
        let hello = take(&mut live, &format!("{}\n", printed[0]));
        let [Event::Facts(facts)] = &hello[..] else { bail!("the greeting tells facts alone") };
        let commands = facts.commands.as_deref().unwrap_or_default();
        assert_eq!(
            commands.iter().map(|command| command.name.as_str()).collect::<Vec<_>>(),
            ["compact", "context"]
        );
        assert_eq!(commands[0].hint, "<optional custom summarization instructions>");
        let offered = ["opus", "fable", "sonnet", "claude-haiku-4-5-20251001"].map(String::from);
        assert_eq!(
            settings(&hello),
            [
                ("model".into(), None, offered.to_vec()),
                ("effort".into(), None, Vec::new()),
                ("mode".into(), Some("default".into()), modes.clone()),
            ]
        );
        assert_eq!(
            facts.settings[0].choices[0],
            Offer {
                value: "opus".into(),
                label: "Opus 5.5".into(),
                detail: "For complex work and everyday tasks".into()
            }
        );

        // The model it runs is told by the name it is offered under, with the efforts that model takes.
        let turn: Vec<Event> =
            printed[1..].iter().flat_map(|line| take(&mut live, &format!("{line}\n"))).collect();
        let told = settings(&turn);
        assert_eq!(told[0].1.as_deref(), Some("sonnet"));
        assert_eq!(told[1], ("effort".into(), None, levels.clone()));
        let applied =
            serde_json::json!({ "applied": { "model": "claude-opus-5-5", "effort": "medium" } });
        let told = settings(&take(&mut live, &answered("applied", applied.clone())));
        assert_eq!((told[0].1.as_deref(), told[1].1.as_deref()), (Some("opus"), Some("medium")));
        // Told the same again, it tells nothing.
        assert_eq!(take(&mut live, &answered("applied", applied)), []);

        // A change is asked under the setting's name, and told once the agent has made it.
        let asked: Value = serde_json::from_str(&change("effort", "low")?)?;
        assert_eq!(
            (&asked["request_id"], &asked["request"]),
            (
                &serde_json::json!("set:effort:low"),
                &serde_json::json!({ "subtype": "apply_flag_settings", "settings": { "effortLevel": "low" } })
            )
        );
        let asked: Value = serde_json::from_str(&change("model", "claude-haiku-4-5-20251001")?)?;
        assert_eq!(asked["request"]["model"], "claude-haiku-4-5-20251001");
        assert!(change("speed", "fast").is_err() && Live::default().set("speed", "fast").is_err());
        let told = settings(&take(&mut live, &answered("set:effort:low", Value::Null)));
        assert_eq!(told[1].1.as_deref(), Some("low"));
        // A change the agent refuses is noted with its words, and the setting told as it was.
        let refused =
            serde_json::json!({ "subtype": "error", "request_id": "set:mode:plan", "error": "No" });
        let refused = serde_json::json!({ "type": "control_response", "response": refused });
        let told = take(&mut live, &format!("{refused}\n"));
        let Some(Event::Item(Item { row: Row::Note { note: Noted::Failed, text }, .. })) =
            told.first()
        else {
            bail!("a refusal is noted")
        };
        assert_eq!(text, "Could not set mode to Plan: No");
        assert_eq!(settings(&told)[2].1.as_deref(), Some("default"));
        let haiku = serde_json::json!({ "model": "claude-haiku-4-5-20251001" });
        let told =
            settings(&take(&mut live, &answered("set:model:claude-haiku-4-5-20251001", haiku)));
        // A model with no levels of effort offers none.
        assert_eq!(told[0].1.as_deref(), Some("claude-haiku-4-5-20251001"));
        assert_eq!(told[1].2, Vec::<String>::new());
        // A model the agent does not offer is told by its own name.
        let other = serde_json::json!({ "model": "claude-other-9" });
        let told = settings(&take(&mut live, &answered("set:model:other", other)));
        assert_eq!(told[0].1.as_deref(), Some("claude-other-9"));

        // The mode is told as the agent says it, whoever changed it.
        let status =
            r#"{"type":"system","subtype":"status","status":null,"permissionMode":"acceptEdits"}"#;
        let told = settings(&take(&mut live, &format!("{status}\n")));
        assert_eq!(told[2], ("mode".into(), Some("acceptEdits".into()), modes));
        Ok(())
    }

    #[test]
    fn a_model_chosen_goes_with_the_next_turn_and_its_message_waits_for_it() -> Result<()> {
        const ENDED: &str = "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false}\n";
        let printed = printed()?;
        let mut live = Live::default();
        let answer = |id: &str, subtype: &str, body: Value| {
            let response = serde_json::json!({ "subtype": subtype, "request_id": id, "response": body, "error": "Not allowed" });
            format!("{}\n", serde_json::json!({ "type": "control_response", "response": response }))
        };
        let applied =
            serde_json::json!({ "applied": { "model": "claude-opus-5-5", "effort": "medium" } });
        live.take(&format!("{}\n", printed[0]));
        live.take(&answer("applied", "success", applied));
        let shown = |events: &[Event]| {
            settings(events).into_iter().map(|(_, now, _)| now).collect::<Vec<_>>()
        };
        let said = |text: &str| serde_json::json!({ "type": "user", "message": { "role": "user", "content": text }, "parent_tool_use_id": null, "session_id": "" });
        let lines = |written: &str| -> Result<Vec<Value>> {
            written.lines().map(|line| Ok(serde_json::from_str(line)?)).collect()
        };

        // Chosen in a turn, a model is told at once and asked for by nothing, not even what is sent into the turn.
        assert_eq!(lines(&live.send("Hi", &[]).0)?, [said("Hi")]);
        let (written, told) = live.set("model", "sonnet")?;
        assert_eq!((written.as_str(), shown(&told)[0].as_deref()), ("", Some("sonnet")));
        assert_eq!(shown(&live.set("effort", "high")?.1)[1].as_deref(), Some("high"));
        assert_eq!(lines(&live.send("And this", &[]).0)?, [said("And this")]);
        let (_, back) = live.take(ENDED);
        assert!(!back.contains("set:"));

        // The next turn's message asks for them first, and goes once both are answered.
        let asked = lines(&live.send("Next", &[]).0)?;
        let mut ids: Vec<&str> =
            asked.iter().filter_map(|asked| asked["request_id"].as_str()).collect();
        ids.sort_unstable();
        assert_eq!(ids, ["set:effort:high", "set:model:sonnet"]);
        assert_eq!(live.send("Behind it", &[]).0, "");
        let model = serde_json::json!({ "model": "claude-sonnet-5-5" });
        let (told, back) = live.take(&answer("set:model:sonnet", "success", model));
        assert_eq!((shown(&told)[0].as_deref(), back.as_str()), (Some("sonnet"), ""));
        let (told, back) = live.take(&answer("set:effort:high", "success", Value::Null));
        assert_eq!(shown(&told)[1].as_deref(), Some("high"));
        assert_eq!(lines(&back)?, [said("Next"), said("Behind it")]);
        live.take(ENDED);

        // What runs already is asked for by nothing.
        assert!(
            shown(&live.set("model", "sonnet")?.1)[0].as_deref() == Some("sonnet")
                && live.next.is_empty()
        );
        assert_eq!(lines(&live.send("Same", &[]).0)?, [said("Same")]);
        live.take(ENDED);

        // A change refused is noted, the model told as it runs, and the message still goes.
        live.set("model", "fable")?;
        assert_eq!(lines(&live.send("Try", &[]).0)?[0]["request_id"], "set:model:fable");
        let (told, back) = live.take(&answer("set:model:fable", "error", Value::Null));
        let Some(Event::Item(Item { row: Row::Note { note: Noted::Failed, text }, .. })) =
            told.first()
        else {
            bail!("a refused model is noted")
        };
        assert_eq!(text, "Could not set model to Fable 5.2: Not allowed");
        assert_eq!(
            (shown(&told)[0].as_deref(), lines(&back)?),
            (Some("sonnet"), vec![said("Try")])
        );
        live.take(ENDED);

        // A stop sends a message still held, so that its turn is the one that stops.
        live.set("model", "opus")?;
        live.send("Wait", &[]);
        assert_eq!(live.stop(), format!("{}{STOP}", line(&said("Wait"))));
        Ok(())
    }

    #[test]
    fn pictures_go_with_what_is_typed_and_are_counted_in_what_was_said() -> Result<()> {
        let picture = Picture { kind: "image/png".into(), data: "aGk=".into() };
        let told: Value =
            serde_json::from_str(&Live::default().send("Look", std::slice::from_ref(&picture)).0)?;
        let image = serde_json::json!({
            "type": "image",
            "source": { "type": "base64", "media_type": "image/png", "data": "aGk=" },
        });
        assert_eq!(
            told["message"]["content"],
            serde_json::json!([{ "type": "text", "text": "Look" }, image])
        );
        let alone: Value =
            serde_json::from_str(&Live::default().send("", std::slice::from_ref(&picture)).0)?;
        assert_eq!(alone["message"]["content"], serde_json::json!([image]));

        let mut line = told.clone();
        line["uuid"] = "u1".into();
        let said = rows(&read([line.to_string().as_str()].into_iter()));
        assert_eq!(said[0].row, Row::Said { by: By::You, text: "Look".into(), pictures: 1 });
        let mut line = alone;
        line["uuid"] = "u2".into();
        let line = line.to_string();
        let said = rows(&read([line.as_str()].into_iter()));
        assert_eq!(said[0].row, Row::Said { by: By::You, text: String::new(), pictures: 1 });

        // A picture is found in its row's line, and in no line that only names the row.
        assert_eq!(super::picture(&line, "u2", 0), Some(picture));
        assert_eq!(super::picture(&line, "u2", 1), None);
        let next = r#"{"type":"assistant","uuid":"a1","parentUuid":"u2","message":{"content":[]}}"#;
        assert_eq!(super::picture(next, "u2", 0), None);
        Ok(())
    }

    #[test]
    fn a_compaction_holds_its_summary_and_what_a_command_printed_takes_no_maths() {
        let summary =
            "This session is being continued from a previous conversation. Summary: done.";
        let boundary = r#"{"type":"system","subtype":"compact_boundary","uuid":"s1","timestamp":"2026-12-03T01:00:00Z"}"#;
        let marked = serde_json::json!({ "type": "user", "uuid": "u1", "isCompactSummary": true, "message": { "role": "user", "content": summary } }).to_string();
        // As the agent runs, the summary may come unmarked, right after the compaction.
        let live = serde_json::json!({ "type": "user", "uuid": "u2", "message": { "role": "user", "content": [{ "type": "text", "text": summary }] } }).to_string();
        // Hooks that went well are left out, and with them a bare "Compacted".
        let hook = r#"{"type":"user","uuid":"u3","message":{"role":"user","content":"<local-command-stdout>Compacted PreCompact [python3 \"$DIR/a.py\"] completed successfully: {}\nPostCompact [if [ -n \"${HOME-}\" ]; then :; fi] completed successfully: {}</local-command-stdout>"}}"#;
        let failed = r#"{"type":"user","uuid":"u5","message":{"role":"user","content":"<local-command-stdout>Compacted PreCompact [python3 \"$DIR/a.py\"] completed successfully: {}\nPostCompact [\"$DIR/b.sh\"] failed: no such file</local-command-stdout>"}}"#;
        let note = Row::Note { note: Noted::Compacted, text: summary.into() };
        for told in [marked.as_str(), live.as_str()] {
            let rows = rows(&read([boundary, told, hook, failed].into_iter()));
            assert_eq!(rows.len(), 2, "{rows:?}");
            assert_eq!((rows[0].id.as_str(), &rows[0].row), ("s1", &note));
            let printed = "Compacted\nPostCompact [\"\\$DIR/b.sh\"] failed: no such file";
            assert_eq!(rows[1].row, Row::Said { by: By::Agent, text: printed.into(), pictures: 0 });
        }
        // What the person types after it is theirs.
        let typed = r#"{"type":"user","uuid":"u4","message":{"role":"user","content":"Go on"}}"#;
        let rows = rows(&read([boundary, typed].into_iter()));
        assert_eq!(rows[1].row, Row::Said { by: By::You, text: "Go on".into(), pictures: 0 });
    }

    #[test]
    fn a_step_that_answered_with_a_picture_counts_it_and_finds_it() {
        let call = r#"{"type":"assistant","uuid":"a1","message":{"id":"msg_1","content":[{"type":"tool_use","id":"toolu_s","name":"mcp__browser__screenshot","input":{}}]}}"#;
        let result = r#"{"type":"user","uuid":"u1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_s","content":[{"type":"text","text":"Captured"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"c2hvdA=="}}]}]}}"#;
        let steps = rows(&read([call, result].into_iter()));
        let Row::Step(step) = &steps[0].row else { panic!("no step: {steps:?}") };
        assert_eq!(
            (steps[0].id.as_str(), step.pictures, step.output.as_str()),
            ("toolu_s", 1, "Captured")
        );
        let shot = Picture { kind: "image/png".into(), data: "c2hvdA==".into() };
        assert_eq!(super::picture(result, "toolu_s", 0), Some(shot));
        assert_eq!(super::picture(result, "toolu_s", 1), None);
        assert_eq!(super::picture(result, "toolu_other", 0), None);
    }

    #[test]
    fn a_line_of_another_kind_tells_nothing() {
        let lines = [
            "not a record",
            r#"{"type":"last-prompt","lastPrompt":"Hello"}"#,
            r#"{"type":"system","subtype":"status","status":"requesting"}"#,
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#,
            r#"{"type":"user","uuid":"u1","isMeta":true,"message":{"role":"user","content":"Caveat"}}"#,
            r#"{"type":"user","uuid":"u2","message":{"role":"user","content":"<local-command-stdout></local-command-stdout>"}}"#,
            r#"{"type":"user","uuid":"u4","message":{"role":"user","content":"<task-notification>\n<task-id>a1</task-id>"}}"#,
            r#"{"type":"api-request","params":{"messages":[{"type":"user","uuid":"u5","message":{"role":"user","content":"Inside"}}]}}"#,
            r#"{"type":"user","uuid":"u3","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"unknown","content":"late"}]}}"#,
            r#"{"type":"control_request","request_id":"r1","request":{"subtype":"hook_callback"}}"#,
        ];
        assert_eq!(read(lines.into_iter()), []);
    }

    #[test]
    fn a_command_reads_as_typed_with_what_it_printed_and_a_failed_step_as_failed() -> Result<()> {
        let lines = [
            r#"{"type":"user","uuid":"u1","message":{"role":"user","content":"<command-name>/compact</command-name>\n<command-args>keep the plan</command-args>"}}"#,
            r#"{"type":"user","uuid":"u4","message":{"role":"user","content":"<command-message>noema-recall</command-message>\n<command-name>/noema-recall</command-name>\n<command-args>Linux DAX</command-args>"}}"#,
            r#"{"type":"user","uuid":"u3","message":{"role":"user","content":"<local-command-stdout>Compacted **12k** tokens</local-command-stdout>"}}"#,
            r#"{"type":"system","subtype":"local_command","uuid":"s0","content":"<local-command-stdout>## Context Usage</local-command-stdout>"}"#,
            r#"{"type":"system","subtype":"local_command","uuid":"s2","content":"<command-name>/context</command-name>"}"#,
            r#"{"type":"system","subtype":"compact_boundary","uuid":"s1","timestamp":"2026-12-01T13:24:07Z"}"#,
            r#"{"type":"assistant","uuid":"a1","parent_tool_use_id":"toolu_agent","message":{"id":"msg_1","content":[{"type":"text","text":"Trying."},{"type":"tool_use","id":"toolu_1","name":"Grep","input":{"pattern":"TODO"}}]}}"#,
            r#"{"type":"user","uuid":"u2","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","is_error":true,"content":[{"type":"text","text":"No such folder"}]}]}}"#,
        ];
        let rows = rows(&read(lines.into_iter()));
        let [typed, skill, printed, again, note, said, step] = &rows[..] else {
            bail!("seven rows, not {}", rows.len())
        };
        let you = Row::Said { by: By::You, text: "/compact keep the plan".into(), pictures: 0 };
        assert_eq!(typed.row, you);
        let you = Row::Said { by: By::You, text: "/noema-recall Linux DAX".into(), pictures: 0 };
        assert_eq!(skill.row, you);
        // What the command printed is the agent's word, as it is when the agent runs as a chat.
        let agent =
            Row::Said { by: By::Agent, text: "Compacted **12k** tokens".into(), pictures: 0 };
        assert_eq!(printed.row, agent);
        // A record of an agent that ran as a chat keeps it on a line of the system's.
        assert!(
            matches!(&again.row, Row::Said { by: By::Agent, text, .. } if text == "## Context Usage")
        );
        assert_eq!(note.row, Row::note(Noted::Compacted));
        assert_eq!(note.at, Some(1_796_131_447_000));
        // A line that numbers no block counts them, and a sub-agent's rows name its step.
        assert_eq!((said.id.as_str(), said.within.as_deref()), ("msg_1:0", Some("toolu_agent")));
        let Some(step) = step_of(step) else { bail!("the last row is a step") };
        assert_eq!(
            (step.does, step.title.as_str(), step.state),
            (Does::Search, "TODO", State::Failed)
        );
        assert_eq!(step.output, "No such folder");
        Ok(())
    }

    #[test]
    fn a_task_list_a_limit_and_a_sub_agent_read_as_rows() -> Result<()> {
        // As Claude Code 2.1.333 told them, but for the task list, which its
        // structured mode did not offer: its shape is the one Anthropic documents.
        let lines = [
            r#"{"type":"assistant","uuid":"a1","message":{"id":"msg_1","content":[{"type":"tool_use","id":"toolu_t","name":"TodoWrite","input":{"todos":[{"content":"Read the notes","status":"completed","activeForm":"Reading"},{"content":"Count the lines","status":"in_progress","activeForm":"Counting"},{"content":"Reply","status":"pending","activeForm":"Replying"}]}}]}}"#,
            r#"{"type":"user","uuid":"u1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_t","content":"Todos have been modified"}]}}"#,
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","rateLimitType":"five_hour"},"uuid":"r0"}"#,
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":1796160600,"rateLimitType":"five_hour"},"uuid":"r1"}"#,
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1796160600,"rateLimitType":"five_hour"},"uuid":"r2"}"#,
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1796160600,"rateLimitType":"five_hour"},"uuid":"r3"}"#,
            r#"{"type":"assistant","uuid":"a2","message":{"id":"msg_2","content":[{"type":"tool_use","id":"toolu_a","name":"Agent","input":{"description":"Count lines in notes.txt","subagent_type":"general-purpose","prompt":"Run wc -l"}}]}}"#,
            r#"{"type":"user","uuid":"u2","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_a","content":"Async agent launched"}]},"tool_use_result":{"isAsync":true,"status":"async_launched","agentId":"a295708b431651382"}}"#,
            r#"{"type":"assistant","uuid":"a3","parent_tool_use_id":"toolu_a","message":{"id":"msg_3","content":[{"type":"tool_use","id":"toolu_w","name":"Bash","input":{"command":"wc -l notes.txt","description":"Count lines in notes.txt"}}]}}"#,
        ];
        let rows = rows(&read(lines.into_iter()));
        let [tasks, limit, agent, within] = &rows[..] else {
            bail!("four rows, not {}", rows.len())
        };
        let Row::Tasks { tasks } = &tasks.row else { bail!("the first row is the task list") };
        let told: Vec<_> = tasks.iter().map(|task| (task.text.as_str(), task.state)).collect();
        assert_eq!(
            told,
            [
                ("Read the notes", State::Done),
                ("Count the lines", State::Running),
                ("Reply", State::Pending)
            ]
        );
        // A limit reached is noted once for each change of how the plan stands; one only neared is not.
        let Row::Note { note: Noted::Limit, text } = &limit.row else { bail!("a limit note") };
        assert!(text.starts_with("Reached your five-hour limit · resets "), "{text}");
        let Some(step) = step_of(agent) else { bail!("the third row is a step") };
        assert_eq!((step.does, step.agent.as_deref()), (Does::Agent, Some("a295708b431651382")));
        assert_eq!(within.within.as_deref(), Some("toolu_a"));
        Ok(())
    }

    #[test]
    fn a_live_agent_tells_its_context_and_background_work_which_it_stops_and_puts_files_back()
    -> Result<()> {
        let mut live = Live::default();
        assert!(live.hello().contains(r#""subtype":"get_context_usage""#));
        let usage = r#"{"type":"control_response","response":{"subtype":"success","request_id":"context","response":{"categories":[{"name":"System prompt","tokens":3778,"kind":"used"},{"name":"System tools (deferred)","tokens":26392,"isDeferred":true,"kind":"deferred"},{"name":"Messages","tokens":10,"kind":"used"},{"name":"Free space","tokens":937961,"kind":"free"}],"totalTokens":29039,"maxTokens":1000000}}}"#;
        let jobs = r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b5jnwtq8x","task_type":"local_bash","description":"Sleep 45 seconds in background"},{"task_id":"a2957","task_type":"local_agent","description":"Count lines"}]}"#;
        let told = take(&mut live, &format!("{usage}\n{jobs}\n"));
        let [Event::Facts(fill), Event::Facts(work)] = &told[..] else {
            bail!("two facts: {told:?}")
        };
        let fill = fill.context.as_ref().context("how full the context is")?;
        assert_eq!((fill.used, fill.window), (29039, 1_000_000));
        let jobs = work.jobs.as_ref().context("the background work")?;
        let jobs: Vec<_> = jobs.iter().map(|job| (job.id.as_str(), job.does)).collect();
        assert_eq!(jobs, [("b5jnwtq8x", Does::Run), ("a2957", Does::Agent)]);
        // Each turn's end asks again how full the context is.
        let (_, back) = live.take("{\"type\":\"result\",\"duration_ms\":10}\n");
        assert!(back.contains(r#""request_id":"context""#));

        let halt: Value = serde_json::from_str(&live.halt("b5jnwtq8x")?)?;
        assert_eq!(
            halt["request"],
            serde_json::json!({ "subtype": "stop_task", "task_id": "b5jnwtq8x" })
        );
        // Putting files back asks first which would go back, as only that answer names them.
        let dry: Value = serde_json::from_str(&live.restore("u1")?)?;
        assert_eq!(
            (&dry["request"]["user_message_id"], &dry["request"]["dry_run"]),
            (&serde_json::json!("u1"), &serde_json::json!(true))
        );
        let answer = |id: &str, body: &str| {
            format!(
                r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"{id}","response":{body}}}}}"#
            ) + "\n"
        };
        let id = dry["request_id"].as_str().context("an ID")?;
        let (told, back) = live.take(&answer(
            id,
            r#"{"canRewind":true,"filesChanged":["/work/notes.txt"],"insertions":1,"deletions":0}"#,
        ));
        let put: Value = serde_json::from_str(&back)?;
        assert!(
            told.is_empty()
                && put["request"]["dry_run"] == false
                && put["request"]["user_message_id"] == "u1"
        );
        // Claude Code leaves the files out of what it answers once it put them back.
        let (told, _) = live
            .take(&answer(put["request_id"].as_str().context("an ID")?, r#"{"canRewind":true}"#));
        let none = live.restore("u2")?;
        let none: Value = serde_json::from_str(&none)?;
        let (refused, _) = live.take(&answer(
            none["request_id"].as_str().context("an ID")?,
            r#"{"canRewind":false,"error":"No file checkpoint found for this message."}"#,
        ));
        let notes: Vec<_> =
            rows(&[told, refused].concat()).into_iter().map(|item| item.row).collect();
        assert_eq!(
            notes,
            [
                Row::Note { note: Noted::Restored, text: "Put back notes.txt".into() },
                Row::Note {
                    note: Noted::Failed,
                    text: "No file checkpoint found for this message.".into()
                },
            ]
        );
        Ok(())
    }

    #[test]
    fn a_fork_resumes_up_to_the_agents_last_message_before_the_row() {
        let lines = [
            r#"{"type":"user","uuid":"u1","message":{"content":"First"}}"#,
            r#"{"type":"assistant","uuid":"a1","message":{"id":"m1","content":[]}}"#,
            r#"{"type":"assistant","uuid":"s1","isSidechain":true,"message":{"id":"m2","content":[]}}"#,
            r#"{"type":"user","uuid":"u2","message":{"content":"Second"}}"#,
        ];
        let last = |row: &str| fork_point(lines.into_iter(), row).map(|point| point.last);
        assert_eq!(last("u2"), Some(Some("a1".into())));
        assert_eq!(fork_point(lines.into_iter(), "u1"), Some(Point::default()));
        assert_eq!(last("u9"), None);
        // No row forks the whole session, through the agent's last message.
        assert_eq!(last(""), Some(Some("a1".into())));
        assert!(fork_point(lines[..1].iter().copied(), "").is_none());
        let args = crate::agent::claude::fork_args("p1", Some("a1"));
        assert_eq!(args, ["--resume", "p1", "--fork-session", "--resume-session-at", "a1"]);
        assert!(crate::agent::claude::fork_args("p1", None).is_empty());
    }

    #[test]
    fn a_question_is_kept_with_its_answers() {
        // As Claude Code 2.1.337 keeps an answered `AskUserQuestion`.
        let lines = [
            r#"{"type":"assistant","uuid":"a1","timestamp":"2026-12-07T03:00:00Z","message":{"id":"msg_q","content":[{"type":"tool_use","id":"toolu_q","name":"AskUserQuestion","input":{"questions":[{"question":"Which features?","header":"Features","options":[{"label":"Inbox","description":"A list of what waits"},{"label":"Skills","description":"Agents drive Deck"}],"multiSelect":true},{"question":"Bugs first?","header":"Bugs","options":[{"label":"Yes","description":""}],"multiSelect":false}]}}]}}"#,
            r#"{"type":"user","uuid":"u1","timestamp":"2026-12-07T03:00:09Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_q","content":"The user answered: \"Which features?\"=\"Inbox\", \"Bugs first?\"=\"Later\"."}]},"toolUseResult":{"questions":[],"answers":{"Which features?":["Inbox","Skills"],"Bugs first?":"Later"}}}"#,
        ];
        let mut decoder = Decoder::default();
        let events: Vec<Event> = lines.iter().flat_map(|line| decoder.read(line)).collect();
        let rows = rows(&events);
        let Row::Step(step) = &rows[0].row else { panic!("{rows:?}") };
        let answered: Vec<_> = step
            .asked
            .iter()
            .map(|asked| (asked.question.as_str(), asked.answer.clone()))
            .collect();
        assert_eq!(
            answered,
            [
                ("Which features?", vec!["Inbox".to_owned(), "Skills".to_owned()]),
                ("Bugs first?", vec!["Later".to_owned()])
            ]
        );
        // The answers stand for what the tool said of them.
        assert_eq!((step.title.as_str(), step.output.as_str()), ("Which features?", ""));
    }

    #[test]
    fn task_tools_and_the_desktop_plan_keep_one_task_list() {
        // As Claude Code 2.1.337 keeps its task tools' calls and results.
        let lines = [
            r#"{"type":"assistant","uuid":"a1","message":{"id":"m1","content":[{"type":"tool_use","id":"t1","name":"TaskCreate","input":{"subject":"Alpha","description":"A"}}]}}"#,
            r#"{"type":"user","uuid":"u1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"Task #7 created successfully: Alpha"}]},"toolUseResult":{"task":{"id":"7","subject":"Alpha"}}}"#,
            r#"{"type":"assistant","uuid":"a2","message":{"id":"m2","content":[{"type":"tool_use","id":"t2","name":"TaskCreate","input":{"subject":"Beta","description":"B"}}]}}"#,
            r#"{"type":"assistant","uuid":"a3","message":{"id":"m3","content":[{"type":"tool_use","id":"t3","name":"TaskUpdate","input":{"taskId":"7","status":"in_progress"}}]}}"#,
        ];
        let mut decoder = Decoder::default();
        let events: Vec<Event> = lines.iter().flat_map(|line| decoder.read(line)).collect();
        let listed = |events: &[Event]| -> Vec<(String, State)> {
            let rows = rows(events);
            let Some(Row::Tasks { tasks }) = rows
                .iter()
                .rev()
                .map(|item| &item.row)
                .find(|row| matches!(row, Row::Tasks { .. }))
            else {
                panic!("no task list in {rows:?}")
            };
            tasks.iter().map(|task| (task.text.clone(), task.state)).collect()
        };
        assert_eq!(
            listed(&events),
            [("Alpha".to_owned(), State::Running), ("Beta".to_owned(), State::Pending)]
        );
        // No step is drawn for them.
        assert!(!rows(&events).iter().any(|item| matches!(item.row, Row::Step(_))));
        // Claude's desktop app gives its plan whole, then moves it on.
        let plan = [
            r#"{"type":"assistant","uuid":"a4","message":{"id":"m4","content":[{"type":"tool_use","id":"p1","name":"mcp__ccd_turn__update_plan","input":{"items":[{"content":"Look","status":"in_progress"},{"content":"Fix","status":"pending"},{"content":"Test","status":"pending"}]}}]}}"#,
            r#"{"type":"assistant","uuid":"a5","message":{"id":"m5","content":[{"type":"tool_use","id":"p2","name":"mcp__ccd_turn__update_plan","input":{"advance":true}}]}}"#,
        ];
        let events: Vec<Event> = plan.iter().flat_map(|line| decoder.read(line)).collect();
        assert_eq!(
            listed(&events),
            [
                ("Look".to_owned(), State::Done),
                ("Fix".to_owned(), State::Running),
                ("Test".to_owned(), State::Pending)
            ]
        );
        // Its next-step box checks off the task in hand and stays a step of its own.
        let wrap = r#"{"type":"assistant","uuid":"a6","message":{"id":"m6","content":[{"type":"tool_use","id":"w1","name":"mcp__ccd_turn__wrap_up","input":{"recap":"Fixed.","ask":"Commit?","actions":[{"label":"Commit it"}]}}]}}"#;
        let events = decoder.read(wrap);
        assert_eq!(
            listed(&events),
            [
                ("Look".to_owned(), State::Done),
                ("Fix".to_owned(), State::Done),
                ("Test".to_owned(), State::Pending)
            ]
        );
        let rows = rows(&events);
        assert!(rows.iter().any(
            |item| matches!(&item.row, Row::Step(step) if step.tool == "mcp__ccd_turn__wrap_up")
        ));
    }
}

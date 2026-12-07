//! Codex as a chat. Its rollout and its app server (`codex app-server`) tell
//! a turn's work as the same items under the same IDs: the rollout keeps each
//! item as it ended, in an `item_completed` event spelled as Codex spells its
//! own types, and the server tells it begun and ended, spelled in camel case.
//! One decoder reads both.
//!
//! | Item or message | Becomes |
//! | --- | --- |
//! | `userMessage` | What the person said |
//! | `agentMessage`, `plan`, `reasoning` | What the agent said or thought |
//! | `commandExecution`, `fileChange`, `mcpToolCall`, `webSearch`, `extension`, `imageView`, `subAgentActivity`, `collabAgentToolCall`, `dynamicToolCall` | A step |
//! | `contextCompaction`; `error`, when Codex gives up | A note |
//! | `turn/plan/updated`, and in the rollout an `update_plan` call | The task list |
//! | `item/agentMessage/delta`, `item/reasoning/summaryTextDelta` and the like | Text added to a row |
//! | `item/commandExecution/requestApproval`, `item/fileChange/requestApproval`, `item/tool/requestUserInput` | An ask |
//! | In the rollout, a `request_user_input` call and its output | A step of questions, with their answers |
//! | `turn/completed`, and in the rollout `task_complete` and `turn_aborted` | The turn's end |
//! | `thread/tokenUsage/updated` | How full the context is |
//!
//! [`Live`] speaks to the server: it starts, resumes or forks the session's
//! thread, starts and steers turns, answers what the agent asks, and tells
//! the models, efforts and modes it offers.
//!
//! A thread forked since Codex keeps history in pages holds only what came
//! after the fork, and names how much of its parent's rollout comes before,
//! which [`base`] reads.
//!
//! Read from Codex 0.172.0. The server publishes its schema
//! (`codex app-server generate-json-schema`) and calls itself experimental;
//! the rollout is undocumented. Only these fields are read.

use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Codex;
use crate::{
    agent::Launch,
    chat::{
        About, Answer, Ask, By, Chat, Command, Decode, Does, Driver, Event, Facts, Fill, Hunk,
        Item, Noted, Offer, Picture, Point, Row, Said, Setting, State, Step, Task, Turn, answers,
        asked, clipped, compressed, effort_label, line, lines, millis, now, question, request_id,
        word,
    },
    files::written,
};

impl Chat for Codex {
    fn decoder(&self) -> Box<dyn Decode> {
        Box::<Decoder>::default()
    }

    fn driver(&self, id: Option<&str>, folder: &Path) -> Box<dyn Driver> {
        Box::new(Live::new(id, folder))
    }

    fn picture(&self, line: &str, row: &str, nth: usize) -> Option<Picture> {
        picture(line, row, nth)
    }

    fn fork_point(&self, record: &[u8], row: &str) -> Result<Option<Point>> {
        Ok(fork_point(lines(record), row))
    }

    /// The app server forks the thread itself, as the chat begins.
    fn fork(&self, parent: &str, point: Point, launch: &mut Launch) -> Result<Box<dyn Driver>> {
        Ok(Box::new(Live::fork(parent, point, &launch.folder)))
    }

    fn base(&self, rollout: &Path) -> Result<Option<(String, u64)>> {
        base(rollout)
    }

    /// The paths of a `FileChange` item, or the headers of a patch applied
    /// through a tool.
    fn written(&self, record: &Path) -> Vec<PathBuf> {
        let marks = ["FileChange".into(), "apply_patch".into()];
        written::read(record, &marks, |record, found| {
            let payload = &record["payload"];
            if payload["item"]["type"] == "FileChange" {
                if let Some(changes) = payload["item"]["changes"].as_object() {
                    found.extend(changes.keys().map(PathBuf::from));
                }
                return;
            }
            for field in ["input", "arguments"] {
                if let Some(text) = payload[field].as_str() {
                    found.extend(written::patched(text));
                }
            }
        })
    }
}

/// The modes Deck offers, each a policy for asking, a sandbox and who
/// reviews what is asked: the four Codex's own interface offers.
const MODES: [(&str, &str, &str, &str, &str, &str); 4] = [
    (
        "read-only",
        "Read only",
        "Reads, and asks before it edits or runs anything",
        "on-request",
        "readOnly",
        "user",
    ),
    (
        "default",
        "Default",
        "Edits and runs in its folder, and asks to go beyond it",
        "on-request",
        "workspaceWrite",
        "user",
    ),
    (
        "auto",
        "Auto",
        "Edits and runs in its folder, and asks only for what looks risky",
        "on-request",
        "workspaceWrite",
        "auto_review",
    ),
    (
        "full-access",
        "Full access",
        "Edits and runs anything without asking",
        "never",
        "dangerFullAccess",
        "user",
    ),
];

/// Plan mode, where Codex talks a plan through and asks its questions
/// before it changes anything: a collaboration mode of its own, beside the
/// policy for asking, which it keeps.
const PLAN: (&str, &str, &str) = (
    "plan",
    "Plan",
    "Talks the plan through with you, asking questions, before it changes anything",
);

/// What a thread Deck starts, resumes or forks is opened with: Auto mode,
/// as for every agent, which Codex calls Approve for me.
fn in_auto(mut params: Value) -> Value {
    params["approvalPolicy"] = "on-request".into();
    params["sandbox"] = "workspace-write".into();
    params["approvalsReviewer"] = "auto_review".into();
    params
}

/// Codex's commands that are requests of their own, not words to the model.
const COMMANDS: [(&str, &str); 2] = [
    ("compact", "Summarise the conversation to free up its context"),
    ("review", "Review the changes not yet committed"),
];

/// Reads a session's lines in order: a rollout's, or the server's messages.
#[derive(Default)]
struct Decoder {
    /// What the files an edit begun and not yet ended changes are called, by
    /// its ID, for the ask about it.
    editing: HashMap<String, String>,
    /// The thoughts whose words have begun to come, which have rows.
    thinking: HashSet<String>,
    /// The steps begun and not yet ended. Codex never ends one its turn was
    /// stopped in.
    running: HashMap<String, Item>,
    /// The questions asked and not yet answered in a rollout, by the call's
    /// ID, with the ID each question is answered under.
    asking: HashMap<String, (Item, Vec<String>)>,
}

impl Decode for Decoder {
    fn read(&mut self, line: &str) -> Vec<Event> {
        Self::read(self, line)
    }
}

impl Decoder {
    /// What one line tells.
    fn read(&mut self, line: &str) -> Vec<Event> {
        // A rollout holds much that is no item, some of it megabytes to a
        // line, so a line's kind is read first and the rest only if it tells.
        #[derive(Deserialize)]
        struct Head<'a> {
            #[serde(rename = "type")]
            kind: Option<&'a str>,
            method: Option<&'a str>,
            payload: Option<Inner<'a>>,
        }
        #[derive(Deserialize)]
        struct Inner<'a> {
            #[serde(rename = "type")]
            kind: Option<&'a str>,
        }
        let Ok(head) = serde_json::from_str::<Head>(line) else { return Vec::new() };
        let event = head.payload.and_then(|payload| payload.kind);
        let told = matches!(
            (head.kind, head.method, event),
            (
                Some("event_msg"),
                _,
                Some("item_completed" | "task_complete" | "turn_aborted" | "error")
            ) | (Some("response_item"), _, Some("function_call"))
                | (_, Some(_), _)
        ) || (event == Some("function_call_output") && !self.asking.is_empty());
        let Some(Ok(line)) = told.then(|| serde_json::from_str::<Value>(line)) else {
            return Vec::new();
        };
        match line["method"].as_str() {
            Some(method) => self.message(method, &line),
            None => self.event(&line["payload"], &word(&line, "timestamp")),
        }
    }

    /// What an event of a rollout, written at `at`, tells.
    fn event(&mut self, event: &Value, at: &str) -> Vec<Event> {
        match event["type"].as_str() {
            Some("item_completed") => {
                let at = (event["started_at_ms"].as_u64(), event["completed_at_ms"].as_u64());
                self.item(&event["item"], at, true)
            }
            Some("task_complete") => vec![Event::Turn(Turn { failed: false })],
            Some("turn_aborted") => stopped(&word(event, "turn_id")),
            Some("error") => failed(&format!("error:{at}"), &word(event, "message")),
            Some("function_call") if event["name"] == "update_plan" => {
                let given = event["arguments"]
                    .as_str()
                    .and_then(|given| serde_json::from_str::<Value>(given).ok());
                given
                    .map(|given| tasks(&word(event, "call_id"), &given["plan"]))
                    .unwrap_or_default()
            }
            Some("function_call") if event["name"] == "request_user_input" => {
                let given = event["arguments"]
                    .as_str()
                    .and_then(|given| serde_json::from_str::<Value>(given).ok());
                let Some(given) = given else { return Vec::new() };
                let call = word(event, "call_id");
                let asked = questioning(&call, &given["questions"], millis(&Value::from(at)));
                let ids = given["questions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|question| word(question, "id"));
                self.asking.insert(call, (asked.clone(), ids.collect()));
                vec![Event::Item(asked)]
            }
            // What the person answered is kept as the call's output, by each question's ID.
            Some("function_call_output") => {
                let Some((mut asked, ids)) =
                    self.asking.remove(event["call_id"].as_str().unwrap_or_default())
                else {
                    return Vec::new();
                };
                let given = event["output"]
                    .as_str()
                    .and_then(|given| serde_json::from_str::<Value>(given).ok())
                    .unwrap_or_default();
                let chosen: Vec<Vec<String>> =
                    ids.iter().map(|id| answers(&given["answers"][id]["answers"])).collect();
                answer_step(&mut asked, &chosen);
                vec![Event::Item(asked)]
            }
            _ => Vec::new(),
        }
    }

    /// What a message of the server tells: an item begun or ended, text added
    /// to one, an ask, or a turn's end.
    fn message(&mut self, method: &str, line: &Value) -> Vec<Event> {
        let params = &line["params"];
        match method {
            "item/started" | "item/completed" => {
                let item = &params["item"];
                let ended = item["completedAtMs"].as_u64().or(params["completedAtMs"].as_u64());
                let at = (item["startedAtMs"].as_u64(), ended);
                self.item(item, at, method == "item/completed")
            }
            "item/agentMessage/delta" | "item/plan/delta" => {
                let text = word(params, "delta");
                let id = word(params, "itemId");
                if text.is_empty() { Vec::new() } else { vec![Event::More { id, text }] }
            }
            // A thought has a row once its first words come.
            "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => {
                let (id, text) = (word(params, "itemId"), word(params, "delta"));
                if text.is_empty() {
                    return Vec::new();
                }
                if self.thinking.insert(id.clone()) {
                    let row = Row::Thought { text, took: None };
                    return vec![Event::Item(Item { id, within: None, at: None, row })];
                }
                vec![Event::More { id, text }]
            }
            // A thought's summary comes in parts, a paragraph each.
            "item/reasoning/summaryPartAdded"
                if self.thinking.contains(params["itemId"].as_str().unwrap_or_default()) =>
            {
                vec![Event::More { id: word(params, "itemId"), text: "\n\n".into() }]
            }
            "turn/plan/updated" => {
                tasks(&format!("plan:{}", word(params, "turnId")), &params["plan"])
            }
            "error" if params["willRetry"] != true => {
                let turn = word(params, "turnId");
                failed(&format!("error:{turn}"), &word(&params["error"], "message"))
            }
            "thread/tokenUsage/updated" => {
                let usage = &params["tokenUsage"];
                let fill = usage["modelContextWindow"].as_u64().filter(|window| *window > 0).map(
                    |window| Fill {
                        used: usage["last"]["totalTokens"].as_u64().unwrap_or_default(),
                        window,
                    },
                );
                fill.map(|fill| Event::Facts(Facts { context: Some(fill), ..Facts::default() }))
                    .into_iter()
                    .collect()
            }
            "turn/completed" => {
                let turn = &params["turn"];
                // A step still running when its turn ends was cut short.
                let mut events: Vec<Event> = (self.running.drain())
                    .map(|(_, mut cut)| {
                        if let Row::Step(step) = &mut cut.row {
                            step.state = State::Failed;
                        }
                        Event::Item(cut)
                    })
                    .collect();
                events.extend(match turn["status"].as_str() {
                    Some("interrupted") => stopped(&word(turn, "id")),
                    status => vec![Event::Turn(Turn { failed: status == Some("failed") })],
                });
                events
            }
            _ if !line["id"].is_null() => self.ask(method, line).into_iter().collect(),
            _ => Vec::new(),
        }
    }

    /// An item as a row, begun at `at.0` and ended at `at.1`, in milliseconds
    /// since 1970. A change of several files is a step for each.
    fn item(&mut self, item: &Value, at: (Option<u64>, Option<u64>), ended: bool) -> Vec<Event> {
        let events = self.rows(item, at, ended);
        for event in &events {
            if let Event::Item(told @ Item { row: Row::Step(step), .. }) = event {
                if step.state == State::Running {
                    self.running.insert(told.id.clone(), told.clone());
                } else {
                    self.running.remove(&told.id);
                }
            }
        }
        events
    }

    /// The rows an item makes.
    fn rows(&mut self, item: &Value, at: (Option<u64>, Option<u64>), ended: bool) -> Vec<Event> {
        let Some(id) = item["id"].as_str() else { return Vec::new() };
        let took = at.1.zip(at.0).map(|(end, start)| end.saturating_sub(start)).filter(|_| ended);
        let row =
            |row: Row| vec![Event::Item(Item { id: id.to_owned(), within: None, at: at.0, row })];
        let kind = kind(item);
        match kind.as_str() {
            "userMessage" => {
                let content = item["content"].as_array().into_iter().flatten();
                let (texts, pictures): (Vec<&Value>, Vec<&Value>) =
                    content.partition(|part| part["type"] == "text");
                let text = texts.iter().map(|part| word(part, "text")).collect::<Vec<_>>();
                let pictures = pictures.iter().filter(|part| is_picture(part)).count();
                let text = text.join("\n\n");
                if text.trim().is_empty() && pictures == 0 {
                    return Vec::new();
                }
                row(Row::Said { by: By::You, text, pictures })
            }
            "agentMessage" | "plan" => {
                let parts = item["content"].as_array().into_iter().flatten();
                let text = item["text"].as_str().map_or_else(
                    || parts.map(|part| word(part, "text")).collect::<String>(),
                    str::to_owned,
                );
                row(Row::Said { by: By::Agent, text, pictures: 0 })
            }
            "reasoning" => {
                let parts = |key: &str| {
                    let parts = field(item, key).as_array().into_iter().flatten();
                    parts.filter_map(Value::as_str).collect::<Vec<_>>().join("\n\n")
                };
                let summary = [parts("summary"), parts("summaryText")].concat();
                let text = if summary.is_empty() {
                    [parts("content"), parts("rawContent")].concat()
                } else {
                    summary
                };
                if ended {
                    self.thinking.remove(id);
                }
                // Codex keeps a thought only once it is over, often with no
                // words, so it shows by its words alone, and for no time.
                if text.is_empty() {
                    return Vec::new();
                }
                row(Row::Thought { text, took: None })
            }
            "contextCompaction" => row(Row::note(Noted::Compacted)),
            "fileChange" => {
                let changes = changes(item);
                let failed = matches!(word(item, "status").as_str(), "failed" | "declined");
                let state = state(ended, failed);
                if ended {
                    self.editing.remove(id);
                } else {
                    let names = changes.iter().map(|(path, _)| name_of(path));
                    self.editing.insert(id.to_owned(), names.collect::<Vec<_>>().join(", "));
                }
                (changes.into_iter().enumerate())
                    .map(|(nth, (path, hunks))| {
                        let id = if nth == 0 { id.to_owned() } else { format!("{id}:{nth}") };
                        let step = Step {
                            does: Does::Edit,
                            title: path.clone(),
                            state,
                            took,
                            path: Some(path),
                            hunks,
                            ..Step::running("apply_patch")
                        };
                        Event::Item(Item { id, within: None, at: at.0, row: Row::Step(step) })
                    })
                    .collect()
            }
            _ => match step(&kind, item, ended) {
                Some(mut step) => {
                    step.took = took;
                    row(Row::Step(step))
                }
                None => Vec::new(),
            },
        }
    }

    /// What the server asks the person. An ask it makes that Deck cannot
    /// answer is answered by [`Live`] at once, and tells nothing.
    fn ask(&self, method: &str, line: &Value) -> Option<Event> {
        let params = &line["params"];
        let about = match method {
            // Codex asks before it runs any command, so the ask names the command.
            "item/commandExecution/requestApproval" => About::Allow {
                tool: "Command".into(),
                what: typed(params).0.lines().next().unwrap_or_default().to_owned(),
                always: always(params).map(|(label, _)| label),
            },
            "item/fileChange/requestApproval" => About::Allow {
                tool: "Edit".into(),
                what: self.editing.get(params["itemId"].as_str()?).cloned().unwrap_or_default(),
                always: always(params).map(|(label, _)| label),
            },
            "item/tool/requestUserInput" => {
                let asked = params["questions"].as_array().into_iter().flatten();
                let asked = asked.map(|asked| question(asked, false, asked["isOther"] == true));
                About::Question { questions: asked.collect() }
            }
            _ => return None,
        };
        let step = params["itemId"].as_str().map(str::to_owned);
        Some(Event::Ask(Ask { id: request_id(&line["id"]), step, about }))
    }
}

/// A call that asks the person `questions`, under the call's ID: a step
/// named by its first question, its answers still to come.
fn questioning(call: &str, questions: &Value, at: Option<u64>) -> Item {
    let asked = asked(questions);
    let step = Step {
        title: asked.first().map(|first| first.question.clone()).unwrap_or_default(),
        input: String::new(),
        asked,
        ..Step::running("request_user_input")
    };
    Item { id: call.to_owned(), within: None, at, row: Row::Step(step) }
}

/// Ends a step that asked questions with the answers given, in their order.
fn answer_step(asking: &mut Item, chosen: &[Vec<String>]) {
    let Row::Step(step) = &mut asking.row else { return };
    for (asked, answer) in step.asked.iter_mut().zip(chosen) {
        asked.answer.clone_from(answer);
    }
    step.state = State::Done;
}

/// What a turn the person stopped leaves: a note, and its end.
fn stopped(turn: &str) -> Vec<Event> {
    let note = Item {
        id: format!("{turn}:stopped"),
        within: None,
        at: None,
        row: Row::note(Noted::Stopped),
    };
    vec![Event::Item(note), Event::Turn(Turn { failed: false })]
}

/// A note that Codex could not go on, in its own words. Codex lets one
/// process write a thread at a time, so one open in the Codex app or in
/// another Deck is noted as open elsewhere.
fn failed(id: &str, said: &str) -> Vec<Event> {
    let note = if said.contains("already has an active writer") {
        Noted::Elsewhere
    } else {
        Noted::Failed
    };
    let row = Row::Note { note, text: said.trim().to_owned() };
    vec![Event::Item(Item { id: id.to_owned(), within: None, at: None, row })]
}

/// The task list under `id`, from the steps of a plan Codex keeps.
fn tasks(id: &str, plan: &Value) -> Vec<Event> {
    let steps = plan.as_array().into_iter().flatten();
    let tasks = steps.map(|step| Task {
        text: word(step, "step"),
        state: match step["status"].as_str() {
            Some("completed") => State::Done,
            Some("inProgress" | "in_progress") => State::Running,
            _ => State::Pending,
        },
    });
    let row = Row::Tasks { tasks: tasks.collect() };
    vec![Event::Item(Item { id: id.to_owned(), within: None, at: None, row })]
}

/// An item's kind as the server spells it: `commandExecution` where the
/// rollout has `CommandExecution`.
fn kind(item: &Value) -> String {
    let kind = item["type"].as_str().unwrap_or_default();
    let mut letters = kind.chars();
    letters.next().map(|first| first.to_lowercase().chain(letters).collect()).unwrap_or_default()
}

/// The field `camel` of an item, which the rollout spells in snake case.
fn field<'a>(item: &'a Value, camel: &str) -> &'a Value {
    let found = &item[camel];
    if !found.is_null() {
        return found;
    }
    let snake: String = camel
        .chars()
        .flat_map(|letter| {
            let lower = letter.to_ascii_lowercase();
            (letter.is_ascii_uppercase().then_some('_').into_iter()).chain([lower])
        })
        .collect();
    &item[snake.as_str()]
}

/// A path as a file's address, which the rollout writes as `file://`.
fn path_of(value: &Value) -> Option<String> {
    let path = value.as_str()?;
    Some(path.strip_prefix("file://").unwrap_or(path).to_owned())
}

/// The last part of a path.
fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether a part of what the person said is a picture.
fn is_picture(part: &Value) -> bool {
    matches!(part["type"].as_str(), Some("image" | "localImage" | "local_image"))
}

fn state(ended: bool, failed: bool) -> State {
    match (ended, failed) {
        (false, _) => State::Running,
        (true, false) => State::Done,
        (true, true) => State::Failed,
    }
}

/// A tool call as a step, for the items that are one.
fn step(kind: &str, item: &Value, ended: bool) -> Option<Step> {
    let status = word(item, "status");
    let mut failed = matches!(status.as_str(), "failed" | "declined");
    let mut step = Step::running(kind);
    match kind {
        "commandExecution" => failed |= command(&mut step, item),
        "mcpToolCall" => {
            let (server, tool) = (word(item, "server"), word(item, "tool"));
            step.tool = format!("mcp__{server}__{tool}");
            step.title = format!("{server} · {tool}");
            step.input = item["arguments"].to_string();
            let error = item["error"]["message"].as_str();
            let result = item["result"]["content"].as_array().into_iter().flatten();
            let told =
                result.filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n");
            (step.output, step.cut) = clipped(error.unwrap_or(&told));
            failed |= error.is_some();
        }
        "webSearch" | "extension" if kind == "webSearch" || item["kind"] == "web.search" => {
            let action = &item["action"];
            step.tool = "web_search".into();
            (step.does, step.title) = match action["type"].as_str() {
                Some("openPage" | "open_page") => (Does::Fetch, word(action, "url")),
                _ => {
                    (Does::Search, item["query"].as_str().or(action["query"].as_str())?.to_owned())
                }
            };
            step.input.clone_from(&step.title);
        }
        // The agent waited by the clock, which it asks an extension to do.
        "extension" if item["kind"] == "clock.sleep" => {
            step.does = Does::Run;
            step.title =
                format!("sleep {}", item["durationMs"].as_u64().unwrap_or_default() / 1000);
            step.input.clone_from(&step.title);
        }
        "imageView" => {
            step.path = path_of(&item["path"]);
            step.does = Does::Read;
            step.title = step.path.clone()?;
        }
        // What a sub-agent of the thread is doing: started, sent to, or done.
        "subAgentActivity" => {
            let path = field(item, "agentPath").as_str().unwrap_or_default().to_owned();
            let name = name_of(&path).to_owned();
            step.does = Does::Agent;
            step.title = match word(item, "kind").as_str() {
                "started" => format!("Started {name}"),
                "completed" => format!("{name} finished"),
                "interrupted" => format!("{name} stopped"),
                _ => format!("Sent to {name}"),
            };
            step.input = path;
            failed |= item["kind"] == "interrupted";
        }
        "collabAgentToolCall" => {
            step.does = Does::Agent;
            let prompt = item["prompt"].as_str().unwrap_or_default();
            step.title = prompt.lines().next().map_or_else(|| word(item, "tool"), str::to_owned);
            prompt.clone_into(&mut step.input);
        }
        "dynamicToolCall" => {
            step.tool = word(item, "tool");
            step.title.clone_from(&step.tool);
            step.input = item["arguments"].to_string();
            failed |= item["success"] == false;
        }
        _ => return None,
    }
    let done = ended || !matches!(status.as_str(), "" | "inProgress" | "in_progress");
    step.state = state(done, failed);
    Some(step)
}

/// Fills in `step` from a command the agent ran: a reading of a file where
/// it only read one, a search where it only searched, else a run. True when
/// the command failed.
fn command(step: &mut Step, item: &Value) -> bool {
    let (command, actions) = typed(item);
    let all = |kinds: &[&str]| {
        !actions.is_empty()
            && actions
                .iter()
                .all(|action| kinds.contains(&action["type"].as_str().unwrap_or_default()))
    };
    // The rollout names a file from where the command ran.
    let folder = path_of(&item["cwd"]).unwrap_or_default();
    let path = actions.first().and_then(|action| path_of(&action["path"])).map(|path| {
        if path.starts_with('/') || folder.is_empty() { path } else { format!("{folder}/{path}") }
    });
    (step.does, step.title, step.path) = if all(&["read"]) && actions.len() == 1 {
        (Does::Read, path.clone().unwrap_or_else(|| command.clone()), path)
    } else if all(&["search", "listFiles", "list_files"]) {
        let query = actions.first().and_then(|action| action["query"].as_str());
        (Does::Search, query.map_or_else(|| command.clone(), str::to_owned), None)
    } else {
        (Does::Run, command.clone(), None)
    };
    step.input = command;
    (step.output, step.cut) = clipped(field(item, "aggregatedOutput").as_str().unwrap_or_default());
    field(item, "exitCode").as_i64().is_some_and(|code| code != 0)
}

/// The command an item or an ask names, as it was typed, and what Codex
/// makes of it: a reading, a search, or something else.
fn typed(item: &Value) -> (String, Vec<&Value>) {
    let actions = [field(item, "commandActions"), field(item, "parsedCmd")];
    let actions: Vec<&Value> =
        actions.into_iter().flat_map(|actions| actions.as_array().into_iter().flatten()).collect();
    let words = |action: &Value| {
        action["command"].as_str().or(action["cmd"].as_str()).unwrap_or_default().to_owned()
    };
    let command = match &actions[..] {
        [one] if !words(one).is_empty() => words(one),
        _ => inner(&item["command"]),
    };
    (command, actions)
}

/// The command a shell was given, without the shell: `cat notes.txt` for
/// `/bin/zsh -lc 'cat notes.txt'`, which the rollout keeps as three words.
fn inner(command: &Value) -> String {
    if let Some(words) = command.as_array() {
        let words: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
        return match &words[..] {
            [_, flag, given] if flag.starts_with('-') && flag.ends_with('c') => (*given).to_owned(),
            _ => words.join(" "),
        };
    }
    let command = command.as_str().unwrap_or_default();
    let given =
        [" -lc ", " -c "].iter().find_map(|flag| command.split_once(flag)).map(|(_, given)| given);
    let Some(given) = given else { return command.to_owned() };
    match (given.strip_prefix('\''), given.strip_prefix('"')) {
        (Some(quoted), _) if quoted.ends_with('\'') => {
            quoted[..quoted.len() - 1].replace("'\\''", "'")
        }
        (_, Some(quoted)) if quoted.ends_with('"') => quoted[..quoted.len() - 1]
            .replace("\\\"", "\"")
            .replace("\\$", "$")
            .replace("\\\\", "\\"),
        _ => given.to_owned(),
    }
}

/// The files a change touches, each with its hunks. The server lists them,
/// and the rollout keeps them by path.
fn changes(item: &Value) -> Vec<(String, Vec<Hunk>)> {
    let change = |path: String, change: &Value| {
        let kind = change["kind"]["type"].as_str().or(change["type"].as_str()).unwrap_or_default();
        let diff = change["diff"].as_str().or(change["unified_diff"].as_str()).unwrap_or_default();
        (path, hunks(kind, diff))
    };
    match &item["changes"] {
        Value::Array(changes) => changes.iter().map(|one| change(word(one, "path"), one)).collect(),
        Value::Object(changes) => {
            changes.iter().map(|(path, one)| change(path.clone(), one)).collect()
        }
        _ => Vec::new(),
    }
}

/// The hunks of a unified diff. A file added or deleted is told whole, with
/// no hunk's head, and is one hunk of lines added or taken away.
fn hunks(kind: &str, diff: &str) -> Vec<Hunk> {
    if !diff.starts_with("@@") {
        let sign = if kind == "delete" { '-' } else { '+' };
        let lines = diff.lines().map(|line| format!("{sign}{line}")).collect();
        return vec![Hunk { old: 1, new: 1, lines }];
    }
    let start = |range: &str| range.get(1..)?.split(',').next().and_then(|line| line.parse().ok());
    let mut hunks: Vec<Hunk> = Vec::new();
    for line in diff.lines() {
        if let Some(head) = line.strip_prefix("@@ ") {
            let mut ranges = head.split(' ');
            let (old, new) = (ranges.next().and_then(start), ranges.next().and_then(start));
            hunks.push(Hunk { old: old.unwrap_or(1), new: new.unwrap_or(1), lines: Vec::new() });
        } else if let Some(hunk) = hunks.last_mut().filter(|_| !line.starts_with('\\')) {
            hunk.lines.push(line.to_owned());
        }
    }
    hunks
}

/// What the agent proposes to be allowed from now on, in a few words, and
/// the decision that allows it, if the ask offers one.
fn always(params: &Value) -> Option<(String, Value)> {
    let offered = params["availableDecisions"].as_array();
    let offers = |decision: &str| {
        offered.is_none_or(|offered| {
            offered.iter().any(|one| one == decision || one.get(decision).is_some())
        })
    };
    let amendment =
        params["proposedExecpolicyAmendment"].as_array().filter(|words| !words.is_empty());
    if let Some(words) = amendment.filter(|_| offers("acceptWithExecpolicyAmendment")) {
        let typed: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
        let decision =
            json!({ "acceptWithExecpolicyAmendment": { "execpolicy_amendment": words } });
        return Some((format!("Always allow {}", typed.join(" ")), decision));
    }
    let edits = params["kind"].is_null();
    let label = if edits { "Allow edits this session" } else { "Allow this session" };
    offers("acceptForSession").then(|| (label.to_owned(), json!("acceptForSession")))
}

/// The `nth` picture of what the person said in the row `row`, if `line` is
/// that row's line: one written into the rollout, or a file it names.
fn picture(line: &str, row: &str, nth: usize) -> Option<Picture> {
    let line: Value = line.contains(row).then(|| serde_json::from_str(line).ok())??;
    let item = &line["payload"]["item"];
    let content = item["content"].as_array().filter(|_| item["id"] == row)?;
    let part = content.iter().filter(|part| is_picture(part)).nth(nth)?;
    let address = part["image_url"].as_str().or(part["url"].as_str());
    if let Some((kind, data)) =
        address.and_then(|address| address.strip_prefix("data:")?.split_once(";base64,"))
    {
        return Some(Picture { kind: kind.to_owned(), data: data.to_owned() });
    }
    let path = PathBuf::from(path_of(&part["path"])?);
    let kind = crate::files::picture_kind(&path)?;
    Some(Picture { kind: kind.to_owned(), data: crate::files::base64(&std::fs::read(&path).ok()?) })
}

/// The turn before the one in which the person said the row `row`, which a
/// fork keeps up to, and none for the first, or with no row the last turn of
/// all, for a fork of the whole thread; and the model and effort the
/// thread last ran with, which a fork does not take by itself. Nothing where
/// `lines` hold no such turn.
fn fork_point<'a>(lines: impl Iterator<Item = &'a str>, row: &str) -> Option<Point> {
    #[derive(Deserialize)]
    struct Head<'a> {
        #[serde(rename = "type")]
        kind: Option<&'a str>,
        #[serde(borrow)]
        payload: Option<Inner<'a>>,
    }
    #[derive(Deserialize)]
    struct Inner<'a> {
        #[serde(rename = "type")]
        kind: Option<&'a str>,
        turn_id: Option<&'a str>,
        item: Option<Named<'a>>,
        model: Option<&'a str>,
        effort: Option<&'a str>,
    }
    #[derive(Deserialize)]
    struct Named<'a> {
        id: Option<&'a str>,
    }
    let (mut before, mut now, mut ran) = (None, None, Vec::new());
    for head in lines.filter_map(|line| serde_json::from_str::<Head>(line).ok()) {
        let Some(event) = head.payload else { continue };
        match (head.kind, event.kind) {
            (Some("turn_context"), _) => {
                let told = [("model", event.model), ("effort", event.effort)];
                let told = told.iter().filter_map(|(name, value)| Some((*name, (*value)?)));
                ran = told.map(|(name, value)| (name.to_owned(), value.to_owned())).collect();
            }
            (_, Some("task_started")) if event.turn_id != now => {
                before = std::mem::replace(&mut now, event.turn_id);
            }
            (_, Some("item_completed"))
                if !row.is_empty() && event.item.and_then(|item| item.id) == Some(row) =>
            {
                return Some(Point { last: before.map(str::to_owned), ran });
            }
            _ => {}
        }
    }
    // No row is the whole thread, through its last turn.
    (row.is_empty() && now.is_some()).then(|| Point { last: now.map(str::to_owned), ran })
}

/// The thread a rollout was forked from, and how far into that thread's
/// rollout its history runs, in bytes, where the fork keeps it there.
fn base(rollout: &Path) -> Result<Option<(String, u64)>> {
    let file = File::open(rollout).with_context(|| format!("Read {}", rollout.display()))?;
    let reader: Box<dyn Read> =
        if compressed(rollout) { Box::new(zstd::Decoder::new(file)?) } else { Box::new(file) };
    let mut first = String::new();
    BufReader::new(reader).read_line(&mut first)?;
    let meta: Value = serde_json::from_str(&first).unwrap_or_default();
    let base = &meta["payload"]["history_base"];
    Ok(base["thread_id"]
        .as_str()
        .zip(base["end_byte_offset"].as_u64())
        .map(|(id, end)| (id.to_owned(), end)))
}

/// A model the server offers, with the efforts it takes.
struct Model {
    offer: Offer,
    efforts: Vec<Offer>,
    effort: Option<String>,
}

/// Codex as its chat runs it, through its app server: the thread it works
/// in, the turn it takes, what it asks, and what it runs with.
struct Live {
    decoder: Decoder,
    /// The start of a line whose end is still to come.
    rest: String,
    /// The session's thread, once known, and the folder a new one starts in.
    thread: Option<String>,
    folder: PathBuf,
    /// Whether the thread is ready for turns, and what waits for it to be.
    ready: bool,
    waiting: Vec<(String, String, Value)>,
    /// Why the thread could not be opened, after which what is sent fails at once.
    unopened: Option<String>,
    /// Whether the thread is new, and its ID has yet to be handed on.
    new: bool,
    /// What a fork is to run with: what the thread it forks last ran with.
    kept: Vec<(String, String)>,
    /// The thread a new one forks, and the last turn it keeps of it.
    fork: Option<(String, Option<String>)>,
    /// The turn it is taking.
    turn: Option<String>,
    /// What it asked and nobody has answered, by the ask's ID: the request's
    /// own ID, its method and what it holds.
    asks: HashMap<String, (Value, String, Value)>,
    /// What it said of trouble.
    said: Said,
    models: Vec<Model>,
    /// The skills it offers, each with where it is kept.
    skills: Vec<(String, String)>,
    /// What it runs with, as far as it has said.
    model: Option<String>,
    effort: Option<String>,
    mode: Option<String>,
    /// The collaboration mode to give with each turn: Plan, or the default
    /// once, after Plan.
    collaborating: Option<&'static str>,
    /// What the person changed, given with the next turn.
    changed: serde_json::Map<String, Value>,
    /// Counts requests, so that each has its own ID.
    asked: u64,
}

impl Live {
    /// The chat of the session `id`, or of a new one in `folder`.
    #[must_use]
    fn new(id: Option<&str>, folder: &Path) -> Self {
        Self {
            decoder: Decoder::default(),
            rest: String::new(),
            thread: id.map(str::to_owned),
            folder: folder.to_owned(),
            ready: false,
            waiting: Vec::new(),
            unopened: None,
            new: id.is_none(),
            kept: Vec::new(),
            fork: None,
            turn: None,
            asks: HashMap::new(),
            said: Said::default(),
            models: Vec::new(),
            skills: Vec::new(),
            model: None,
            effort: None,
            mode: None,
            collaborating: None,
            changed: serde_json::Map::new(),
            asked: 0,
        }
    }

    /// The chat of a new thread in `folder` that forks the thread `parent`
    /// where [`fork_point`] found, running with what that thread ran with.
    #[must_use]
    fn fork(parent: &str, point: Point, folder: &Path) -> Self {
        let fork = Some((parent.to_owned(), point.last));
        Self { fork, kept: point.ran, ..Self::new(None, folder) }
    }

    /// The line that asks `method` with `params`, under an ID that names what
    /// it asks, as its answer names only the ID.
    fn request(&mut self, method: &str, name: &str, params: &Value) -> String {
        self.asked += 1;
        let request =
            json!({ "method": method, "id": format!("{name}:{}", self.asked), "params": params });
        line(&request)
    }

    /// The line that asks `method` of the thread, or nothing until the thread
    /// is ready, when it is asked.
    fn of_thread(&mut self, method: &str, name: &str, mut params: Value) -> String {
        let Some(thread) = self.thread.clone().filter(|_| self.ready) else {
            self.waiting.push((method.to_owned(), name.to_owned(), params));
            return String::new();
        };
        params["threadId"] = thread.into();
        self.request(method, name, &params)
    }

    /// What an answer, a request or a notification of the server tells of
    /// the agent, and what to tell it back.
    fn heard(&mut self, frame: &Value, events: &mut Vec<Event>) -> String {
        let method = frame["method"].as_str();
        let id = &frame["id"];
        match method {
            // A request: kept until answered, or refused when it is none Deck answers.
            Some(method) if !id.is_null() => {
                if events.iter().any(|event| matches!(event, Event::Ask(_))) {
                    self.asks.insert(
                        request_id(id),
                        (id.clone(), method.to_owned(), frame["params"].clone()),
                    );
                    return String::new();
                }
                let error = json!({ "code": -32601, "message": format!("Noema Deck does not answer {method}") });
                return line(&json!({ "id": id, "error": error }));
            }
            Some("turn/started") => {
                self.turn = frame["params"]["turn"]["id"].as_str().map(str::to_owned);
            }
            Some("turn/completed") => {
                self.turn = None;
                self.asks.clear();
            }
            Some("serverRequest/resolved") => {
                self.asks.remove(&request_id(&frame["params"]["requestId"]));
            }
            Some("error") if frame["params"]["willRetry"] != true => {
                self.said.keep(&word(&frame["params"]["error"], "message"));
            }
            Some(_) => {}
            None => return self.answered(frame, events),
        }
        String::new()
    }

    /// What the server answered one of Deck's requests tells.
    fn answered(&mut self, frame: &Value, events: &mut Vec<Event>) -> String {
        let name = frame["id"].as_str().and_then(|id| id.split(':').next()).unwrap_or_default();
        let result = &frame["result"];
        if let Some(error) = frame["error"]["message"].as_str() {
            self.said.keep(error);
            // A thread that could not be opened takes no turn: what waits for it is dropped.
            if name == "thread" {
                self.unopened = Some(error.to_owned());
                self.waiting.clear();
            }
            // A turn that could not start has ended.
            if matches!(name, "turn" | "thread") {
                events.extend(self.fails(error));
            }
            return String::new();
        }
        let mut facts = Facts::default();
        let mut back = String::new();
        match name {
            "thread" => {
                self.thread =
                    result["thread"]["id"].as_str().map(str::to_owned).or(self.thread.take());
                self.ready = true;
                self.model = result["model"].as_str().map(str::to_owned);
                self.effort = result["reasoningEffort"].as_str().map(str::to_owned);
                let (policy, sandbox) = (&result["approvalPolicy"], &result["sandbox"]["type"]);
                // `guardian_subagent` is the older name of `auto_review`.
                let reviewer = match result["approvalsReviewer"].as_str() {
                    Some("guardian_subagent") => "auto_review",
                    reviewer => reviewer.unwrap_or("user"),
                };
                let mode = MODES.iter().find(|(.., asks, kept, by)| {
                    policy == asks && sandbox == kept && reviewer == *by
                });
                self.mode = mode.map(|(mode, ..)| (*mode).to_owned());
                if result["collaborationMode"]["mode"] == "plan" {
                    self.mode = Some(PLAN.0.to_owned());
                    self.collaborating = Some("plan");
                }
                // Codex takes them with the first turn.
                for (name, value) in std::mem::take(&mut self.kept) {
                    let now = if name == "model" { &mut self.model } else { &mut self.effort };
                    *now = Some(value.clone());
                    self.changed.insert(name, value.into());
                }
                facts.settings = self.settings();
                for (method, name, params) in std::mem::take(&mut self.waiting) {
                    back += &self.of_thread(&method, &name, params);
                }
            }
            "models" => {
                let listed = result["data"].as_array().into_iter().flatten();
                self.models = listed.filter(|model| model["hidden"] != true).map(model).collect();
                facts.settings = self.settings();
            }
            "skills" => {
                let listed = result["data"].as_array().into_iter().flatten();
                let skills =
                    listed.flat_map(|found| found["skills"].as_array().into_iter().flatten());
                let skills: Vec<&Value> =
                    skills.filter(|skill| skill["enabled"] != false).collect();
                self.skills =
                    skills.iter().map(|skill| (word(skill, "name"), word(skill, "path"))).collect();
                let command = |name: &str, detail: &str| Command {
                    name: name.to_owned(),
                    hint: String::new(),
                    detail: detail.to_owned(),
                };
                let own = COMMANDS.iter().map(|(name, detail)| command(name, detail));
                let skills = skills.iter().map(|skill| {
                    let short = skill["shortDescription"].as_str();
                    command(
                        &word(skill, "name"),
                        short.unwrap_or(skill["description"].as_str().unwrap_or_default()),
                    )
                });
                facts.commands = Some(own.chain(skills).collect());
            }
            "turn" | "steer" => {
                self.turn = result["turn"]["id"]
                    .as_str()
                    .or(result["turnId"].as_str())
                    .map(str::to_owned)
                    .or(self.turn.take());
            }
            _ => {}
        }
        if facts != Facts::default() {
            events.push(Event::Facts(facts));
        }
        back
    }

    /// A turn that ends before it begins, with why in the agent's words.
    fn fails(&mut self, said: &str) -> Vec<Event> {
        self.asked += 1;
        let mut told = failed(&format!("failed:{}", self.asked), said);
        told.push(Event::Turn(Turn { failed: true }));
        told
    }

    /// What a person may change of the agent, with what each is now.
    fn settings(&self) -> Vec<Setting> {
        let runs = self.models.iter().find(|model| Some(&model.offer.value) == self.model.as_ref());
        let offered = self.models.iter().map(|m| m.offer.clone()).collect();
        let efforts = runs.map(|m| m.efforts.clone()).unwrap_or_default();
        let modes = (MODES.iter().map(|&(value, label, detail, ..)| (value, label, detail)))
            .chain([PLAN])
            .map(|(value, label, detail)| Offer::new(value, label, detail));
        vec![
            Setting::new("model", "Model", self.model.clone(), offered),
            Setting::new("effort", "Effort", self.effort.clone(), efforts),
            Setting::new("mode", "Mode", self.mode.clone(), modes.collect()),
        ]
    }

    /// What the person typed as the server takes it: a skill named after a
    /// `/` is given as one, before the words that follow it.
    fn input(&self, text: &str, pictures: &[Picture]) -> Value {
        let mut input = Vec::new();
        let mut text = text;
        if let Some((name, rest)) =
            text.strip_prefix('/').map(|named| named.split_once(' ').unwrap_or((named, "")))
            && let Some((name, path)) = self.skills.iter().find(|(skill, _)| skill == name)
        {
            input.push(json!({ "type": "skill", "name": name, "path": path }));
            text = rest;
        }
        if !text.trim().is_empty() {
            input.push(json!({ "type": "text", "text": text, "text_elements": [] }));
        }
        let pictures = pictures.iter().map(|picture| json!({ "type": "image", "url": format!("data:{};base64,{}", picture.kind, picture.data) }));
        input.extend(pictures);
        input.into()
    }
}

/// A model as the server lists it.
fn model(model: &Value) -> Model {
    let efforts = model["supportedReasoningEfforts"].as_array().into_iter().flatten();
    Model {
        offer: Offer::new(
            &word(model, "id"),
            &word(model, "displayName"),
            &word(model, "description"),
        ),
        efforts: efforts
            .map(|effort| {
                let level = word(effort, "reasoningEffort");
                Offer {
                    label: effort_label(&level),
                    detail: word(effort, "description"),
                    value: level,
                }
            })
            .collect(),
        effort: model["defaultReasoningEffort"].as_str().map(str::to_owned),
    }
}

impl Driver for Live {
    /// A server found running again was greeted before, and is asked only
    /// what it offers, as what it said then may be gone from what was kept.
    fn hello(&mut self) -> String {
        let offers = |live: &mut Self| {
            let folder = live.folder.display().to_string();
            live.request("model/list", "models", &json!({}))
                + &live.request("skills/list", "skills", &json!({ "cwds": [folder] }))
        };
        if self.ready {
            return offers(self);
        }
        let client = json!({ "name": "noema_deck", "title": "Noema Deck", "version": env!("CARGO_PKG_VERSION") });
        // Plan mode is of Codex's experimental interface.
        let can = json!({ "experimentalApi": true });
        let hello = json!({ "clientInfo": client, "capabilities": can });
        let mut hello = self.request("initialize", "hello", &hello);
        hello += &line(&json!({ "method": "initialized", "params": {} }));
        hello += &match (self.thread.clone(), self.fork.clone()) {
            (Some(thread), _) => self.request(
                "thread/resume",
                "thread",
                &in_auto(json!({ "threadId": thread, "excludeTurns": true })),
            ),
            (None, Some((parent, Some(last)))) => self.request(
                "thread/fork",
                "thread",
                &in_auto(json!({ "threadId": parent, "lastTurnId": last, "excludeTurns": true })),
            ),
            (None, _) => {
                self.request("thread/start", "thread", &in_auto(json!({ "cwd": self.folder })))
            }
        };
        hello + &offers(self)
    }

    fn take(&mut self, printed: &str) -> (Vec<Event>, String) {
        let (mut events, mut back) = (Vec::new(), String::new());
        for line in crate::chat::whole_lines(&mut self.rest, printed) {
            let mut told = self.decoder.read(&line);
            match serde_json::from_str::<Value>(&line) {
                Ok(frame) => back += &self.heard(&frame, &mut told),
                Err(_) if line.trim().is_empty() => {}
                Err(_) => self.said.keep(&line),
            }
            events.extend(told);
        }
        // What was asked and answered among these lines, as a keeper found again tells them, is asked no more.
        events
            .retain(|event| !matches!(event, Event::Ask(ask) if !self.asks.contains_key(&ask.id)));
        (events, back)
    }

    /// The server was greeted, and the thread opened, unless what was kept says otherwise.
    fn found(&mut self, kept: &str) -> Vec<Event> {
        let told = self.take(kept).0;
        self.ready = self.unopened.is_none();
        told
    }

    fn said(&self) -> Option<String> {
        self.said.told()
    }

    fn send(&mut self, text: &str, pictures: &[Picture]) -> (String, Vec<Event>) {
        if let Some(error) = self.unopened.clone() {
            return (String::new(), self.fails(&error));
        }
        let typed = text.trim();
        let line = if pictures.is_empty() && typed == "/compact" {
            self.of_thread("thread/compact/start", "compact", json!({}))
        } else if pictures.is_empty() && typed == "/review" {
            let target = json!({ "target": { "type": "uncommittedChanges" } });
            self.of_thread("review/start", "review", target)
        } else if let Some(turn) = self.turn.clone() {
            // What is sent while the agent works joins its turn.
            let params = json!({ "expectedTurnId": turn, "input": self.input(text, pictures) });
            self.of_thread("turn/steer", "steer", params)
        } else {
            let mut params = Value::Object(std::mem::take(&mut self.changed));
            params["input"] = self.input(text, pictures);
            // Plan is given with each turn, with the model it runs with, and
            // the default once after it.
            if let (Some(mode), Some(model)) = (self.collaborating, self.model.clone()) {
                let settings = json!({ "model": model, "reasoning_effort": self.effort });
                params["collaborationMode"] = json!({ "mode": mode, "settings": settings });
                self.collaborating = (mode == "plan").then_some(mode);
            }
            self.of_thread("turn/start", "turn", params)
        };
        (line, Vec::new())
    }

    /// Codex takes a setting with the next turn, so it is told at once.
    fn set(&mut self, name: &str, value: &str) -> Result<(String, Vec<Event>)> {
        match name {
            "model" => {
                let model = self.models.iter().find(|model| model.offer.value == value);
                let model = model.with_context(|| format!("Codex offers no model {value}"))?;
                // A model takes its own efforts, and its own when it takes not the one in use.
                let keeps =
                    model.efforts.iter().any(|effort| Some(&effort.value) == self.effort.as_ref());
                if !keeps && let Some(effort) = model.effort.clone() {
                    self.changed.insert("effort".into(), effort.clone().into());
                    self.effort = Some(effort);
                }
                self.changed.insert("model".into(), value.into());
                self.model = Some(value.to_owned());
            }
            "effort" => {
                self.changed.insert("effort".into(), value.into());
                self.effort = Some(value.to_owned());
            }
            "mode" if value == PLAN.0 => {
                self.collaborating = Some("plan");
                self.mode = Some(value.to_owned());
            }
            "mode" => {
                if self.collaborating.is_some() {
                    self.collaborating = Some("default");
                }
                let &(.., asks, sandbox, reviewer) = MODES
                    .iter()
                    .find(|(mode, ..)| *mode == value)
                    .with_context(|| format!("Codex has no mode {value}"))?;
                self.changed.insert("approvalPolicy".into(), asks.into());
                self.changed.insert("sandboxPolicy".into(), json!({ "type": sandbox }));
                self.changed.insert("approvalsReviewer".into(), reviewer.into());
                self.mode = Some(value.to_owned());
            }
            _ => bail!("Codex has no setting called {name}"),
        }
        let facts = Facts { settings: self.settings(), ..Facts::default() };
        Ok((String::new(), vec![Event::Facts(facts)]))
    }

    fn stop(&mut self) -> String {
        match self.turn.clone() {
            Some(turn) => self.of_thread("turn/interrupt", "stop", json!({ "turnId": turn })),
            None => String::new(),
        }
    }

    fn answer(&mut self, id: &str, answer: Answer) -> Result<(String, Vec<Event>)> {
        let (request, method, params) = self.asks.remove(id).context("That is no longer asked")?;
        let mut note = String::new();
        let mut told = Vec::new();
        let result = match (method.as_str(), answer) {
            // Codex tells no item for its questions, so the step is told here, answered.
            ("item/tool/requestUserInput", Answer::Choices { choices }) => {
                let asked = params["questions"].as_array().cloned().unwrap_or_default();
                let mut step =
                    questioning(&word(&params, "itemId"), &params["questions"], Some(now()));
                answer_step(&mut step, &choices);
                told.push(Event::Item(step));
                let answers: serde_json::Map<String, Value> = (asked.iter().zip(choices))
                    .map(|(question, chosen)| (word(question, "id"), json!({ "answers": chosen })))
                    .collect();
                json!({ "answers": answers })
            }
            ("item/tool/requestUserInput", _) => json!({ "answers": {} }),
            (_, Answer::Allow | Answer::Choices { .. }) => json!({ "decision": "accept" }),
            (_, Answer::Always) => {
                let (_, decision) =
                    always(&params).unwrap_or_else(|| (String::new(), json!("accept")));
                json!({ "decision": decision })
            }
            (_, Answer::Deny { note: said }) => {
                let offered = params["availableDecisions"].as_array();
                let declines =
                    offered.is_none_or(|offered| offered.iter().any(|one| one == "decline"));
                // What the person said goes to the agent after the refusal, which leaves its turn going.
                if declines {
                    note = said;
                }
                json!({ "decision": if declines { "decline" } else { "cancel" } })
            }
        };
        let mut back = line(&json!({ "id": request, "result": result }));
        if !note.trim().is_empty() {
            back += &self.send(&note, &[]).0;
        }
        Ok((back, told))
    }

    fn started(&mut self) -> Option<String> {
        let id = self.thread.clone().filter(|_| self.new && self.ready)?;
        self.new = false;
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};

    use super::*;
    use crate::chat::rows;

    /// One short real turn, kept twice: what the app server said and was
    /// told, and what Codex wrote to its rollout.
    const FRAMES: &str = include_str!("../../../../../scripts/stand-ins/chat/codex.jsonl");
    const RECORD: &str = include_str!("../../../../../scripts/stand-ins/chat/codex-record.jsonl");

    fn read<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<Event> {
        let mut decoder = Decoder::default();
        lines.flat_map(|line| decoder.read(line)).collect()
    }

    /// The kept lines that went `way`, "in" to the server or "out" of it.
    fn kept(way: &str) -> Result<Vec<Value>> {
        crate::chat::kept(FRAMES, way)
    }

    fn printed() -> Result<Vec<String>> {
        Ok(kept("out")?.iter().map(Value::to_string).collect())
    }

    fn steps(rows: &[Item]) -> Vec<&Step> {
        rows.iter()
            .filter_map(|row| match &row.row {
                Row::Step(step) => Some(step),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_rollout_and_the_server_tell_the_same_rows_of_one_turn() -> Result<()> {
        let printed = printed()?;
        let live = rows(&read(printed.iter().map(String::as_str)));
        let kept = rows(&read(RECORD.lines()));
        assert_eq!(live.len(), 5);
        assert_eq!(live, kept);
        Ok(())
    }

    #[test]
    fn a_turn_reads_as_what_was_said_and_done() -> Result<()> {
        let events = read(RECORD.lines());
        let rows = rows(&events);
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
        assert_eq!(kinds, ["you", "commandExecution", "apply_patch", "commandExecution", "agent"]);
        let steps = steps(&rows);
        let [read, edit, ran] = steps[..] else { bail!("three steps, not {}", steps.len()) };
        assert!(steps.iter().all(|step| step.state == State::Done && !step.cut));
        // A command that only reads a file is a reading of it, from where the command ran.
        assert_eq!(
            (read.does, read.title.as_str(), read.path.as_deref(), read.output.as_str()),
            (Does::Read, "/work/demo/notes.txt", Some("/work/demo/notes.txt"), "first line\n")
        );
        assert_eq!((edit.does, edit.path.as_deref()), (Does::Edit, Some("/work/demo/notes.txt")));
        assert_eq!(
            edit.hunks,
            [Hunk { old: 1, new: 1, lines: vec![" first line".into(), "+alpha".into()] }]
        );
        // A command is shown as it was typed, without the shell that ran it.
        assert_eq!(
            (ran.does, ran.title.as_str(), ran.input.as_str()),
            (Does::Run, "touch stamp.txt", "touch stamp.txt")
        );
        assert_eq!((read.took, edit.took, ran.took), (Some(43), Some(26), Some(69)));
        assert!(matches!(events.last(), Some(Event::Turn(Turn { failed: false }))));
        Ok(())
    }

    #[test]
    fn the_server_streams_what_is_written_asks_three_times_and_ends_the_turn() -> Result<()> {
        let printed = printed()?;
        let events = read(printed.iter().map(String::as_str));
        // What streamed into the reply adds up to the reply.
        let rows = rows(&events);
        let Some(Row::Said { by: By::Agent, text, .. }) = rows.last().map(|row| &row.row) else {
            bail!("the turn ends in a reply")
        };
        let streamed: String = (events.iter())
            .filter_map(|event| match event {
                Event::More { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(&streamed, text);
        // A step shows as running between its start and its end.
        let first = events.iter().find_map(|event| match event {
            Event::Item(Item { row: Row::Step(step), .. }) => Some(step.state),
            _ => None,
        });
        assert_eq!(first, Some(State::Running));

        let asks: Vec<&Ask> = (events.iter())
            .filter_map(|event| match event {
                Event::Ask(ask) => Some(ask),
                _ => None,
            })
            .collect();
        let [read, edit, run] = asks[..] else { bail!("three asks, not {}", asks.len()) };
        let always = Some("Always allow cat notes.txt".into());
        assert_eq!(
            read.about,
            About::Allow { tool: "Command".into(), what: "cat notes.txt".into(), always }
        );
        let always = Some("Allow edits this session".into());
        assert_eq!(
            edit.about,
            About::Allow { tool: "Edit".into(), what: "notes.txt".into(), always }
        );
        assert_eq!((read.id.as_str(), edit.id.as_str(), run.id.as_str()), ("0", "1", "2"));
        // Each ask names the step it is about.
        for ask in [read, edit, run] {
            let named = rows.iter().any(|row| Some(&row.id) == ask.step.as_ref());
            assert!(named, "the step of ask {}", ask.id);
        }
        assert_eq!(events.last(), Some(&Event::Turn(Turn { failed: false })));
        Ok(())
    }

    /// What `live` makes of `printed`, each line cut in two, answering each
    /// ask with `answer` as it comes, before the server tells it resolved:
    /// the events it told, and the lines it wrote back.
    fn drive(
        live: &mut Live,
        printed: &str,
        answer: impl Fn(&Ask) -> Answer,
    ) -> Result<(Vec<Event>, Vec<Value>)> {
        let (mut events, mut back) = (Vec::new(), String::new());
        let halves = printed.split_inclusive('\n').flat_map(|line| {
            let half = line.char_indices().nth(line.chars().count() / 2).map_or(0, |(at, _)| at);
            [&line[..half], &line[half..]]
        });
        for piece in halves {
            let (told, wrote) = live.take(piece);
            back += &wrote;
            for event in told {
                if let Event::Ask(ask) = &event {
                    back += &live.answer(&ask.id, answer(ask))?.0;
                    let again = live.answer(&ask.id, Answer::Allow);
                    assert!(again.is_err(), "an ask was answered twice");
                }
                events.push(event);
            }
        }
        Ok((events, lines(&back)?))
    }

    fn lines(text: &str) -> Result<Vec<Value>> {
        Ok(text.lines().map(serde_json::from_str).collect::<Result<_, _>>()?)
    }

    #[test]
    fn a_new_thread_is_started_where_asked_and_its_asks_answered_as_codex_was() -> Result<()> {
        let mut live = Live::new(None, Path::new("/work/demo"));
        let hello = lines(&live.hello())?;
        let methods: Vec<&str> = hello.iter().filter_map(|line| line["method"].as_str()).collect();
        assert_eq!(
            methods,
            ["initialize", "initialized", "thread/start", "model/list", "skills/list"]
        );
        // Deck opens every session in Auto mode, which Codex calls Approve for me.
        assert_eq!(
            hello[2]["params"],
            json!({ "cwd": "/work/demo", "approvalPolicy": "on-request",
                "sandbox": "workspace-write", "approvalsReviewer": "auto_review" })
        );
        // What is typed before the thread is ready waits for it.
        assert_eq!(live.send("Read notes.txt", &[]).0, "");
        assert_eq!(live.started(), None);

        let printed = printed()?.join("\n") + "\n";
        let (events, back) = drive(&mut live, &printed, |_| Answer::Allow)?;
        assert_eq!(rows(&events), rows(&read(printed.lines())));
        // The thread's ID is told once, and what waited goes to it.
        let thread = "01a23293-b104-7802-8ada-b65c3d4abbf4";
        assert_eq!(live.started().as_deref(), Some(thread));
        assert_eq!(live.started(), None);
        let [sent, answers @ ..] = &back[..] else { bail!("nothing was written back") };
        assert_eq!(
            (&sent["method"], &sent["params"]["threadId"]),
            (&json!("turn/start"), &json!(thread))
        );
        assert_eq!(sent["params"]["input"][0]["text"], "Read notes.txt");
        // The answers are the lines Codex was in fact given when this turn was kept.
        let given: Vec<Value> =
            kept("in")?.into_iter().filter(|line| line["result"].is_object()).collect();
        assert_eq!(answers, given);
        Ok(())
    }

    /// The models a server lists: two, and one hidden.
    fn models() -> String {
        let efforts = json!([
            { "reasoningEffort": "low", "description": "Fast" },
            { "reasoningEffort": "high", "description": "Deep" },
        ]);
        let deepest = json!([{ "reasoningEffort": "xhigh", "description": "Deepest" }]);
        let data = json!([
            { "id": "gpt-a", "displayName": "GPT A", "description": "Quick", "hidden": false,
              "supportedReasoningEfforts": efforts, "defaultReasoningEffort": "low" },
            { "id": "gpt-b", "displayName": "GPT B", "description": "Thorough", "hidden": false,
              "supportedReasoningEfforts": deepest, "defaultReasoningEffort": "xhigh" },
            { "id": "gpt-review", "displayName": "Review", "description": "", "hidden": true,
              "supportedReasoningEfforts": [] },
        ]);
        format!("{}\n", json!({ "id": "models:4", "result": { "data": data } }))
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
    fn a_resumed_thread_tells_what_it_offers_and_takes_changes_with_the_next_turn() -> Result<()> {
        let mut live = Live::new(Some("t1"), Path::new("/work/demo"));
        let hello = live.hello();
        assert!(
            hello.contains(r#""method":"thread/resume""#) && hello.contains(r#""threadId":"t1""#)
        );
        let thread = json!({ "id": "thread:3", "result": {
            "thread": { "id": "t1" }, "model": "gpt-a", "reasoningEffort": "low",
            "approvalPolicy": "on-request", "sandbox": { "type": "workspaceWrite" },
            "approvalsReviewer": "guardian_subagent",
        } });
        let skills = json!({ "id": "skills:5", "result": { "data": [{ "skills": [
            { "name": "notes", "path": "/skills/notes/SKILL.md", "description": "Long",
              "shortDescription": "Keep notes", "enabled": true },
            { "name": "off", "path": "/skills/off/SKILL.md", "description": "", "enabled": false },
        ] }] } });
        let (told, back) = live.take(&format!("{thread}\n{}{skills}\n", models()));
        assert_eq!(back, "");
        assert_eq!(live.started(), None, "a resumed thread was told as new");
        let mut modes = MODES.map(|(mode, ..)| mode.to_owned()).to_vec();
        modes.push("plan".into());
        assert_eq!(
            settings(&told),
            [
                ("model".into(), Some("gpt-a".into()), vec!["gpt-a".into(), "gpt-b".into()]),
                ("effort".into(), Some("low".into()), vec!["low".into(), "high".into()]),
                ("mode".into(), Some("auto".into()), modes),
            ]
        );
        let commands = told.iter().find_map(|event| match event {
            Event::Facts(Facts { commands: Some(commands), .. }) => Some(commands),
            _ => None,
        });
        let names: Vec<&str> =
            commands.into_iter().flatten().map(|command| command.name.as_str()).collect();
        assert_eq!(names, ["compact", "review", "notes"]);

        // A change is told at once, and a model without the effort in use takes its own.
        let (written, told) = live.set("model", "gpt-b")?;
        assert_eq!(written, "");
        assert_eq!(
            settings(&told)[1],
            ("effort".into(), Some("xhigh".into()), vec!["xhigh".into()])
        );
        live.set("mode", "full-access")?;
        assert!(live.set("mode", "anything").is_err() && live.set("speed", "fast").is_err());
        let started = lines(&live.send("/notes Tidy them", &[]).0)?;
        let params = &started[0]["params"];
        assert_eq!(started[0]["method"], "turn/start");
        assert_eq!(
            (
                &params["model"],
                &params["effort"],
                &params["approvalPolicy"],
                &params["sandboxPolicy"]
            ),
            (
                &json!("gpt-b"),
                &json!("xhigh"),
                &json!("never"),
                &json!({ "type": "dangerFullAccess" })
            )
        );
        assert_eq!(params["approvalsReviewer"], "user");
        assert!(params["collaborationMode"].is_null(), "no plan was asked for");
        // A skill named after a `/` is given as one.
        let skill = json!({ "type": "skill", "name": "notes", "path": "/skills/notes/SKILL.md" });
        let words = json!({ "type": "text", "text": "Tidy them", "text_elements": [] });
        assert_eq!(params["input"], json!([skill, words]));
        // Plan goes with every turn, with the model in use, and the default once after it.
        live.set("mode", "plan")?;
        let plan = |live: &mut Live| -> Result<Value> {
            let sent = lines(&live.send("Go on", &[]).0)?;
            live.take(&format!("{}\n", json!({ "method": "turn/completed", "params": { "turn": { "status": "completed" } } })));
            Ok(sent[0]["params"]["collaborationMode"].clone())
        };
        let planning = json!({ "mode": "plan", "settings": { "model": "gpt-b", "reasoning_effort": "xhigh" } });
        assert_eq!((plan(&mut live)?, plan(&mut live)?), (planning.clone(), planning));
        live.set("mode", "auto")?;
        assert_eq!(plan(&mut live)?["mode"], "default");
        assert!(plan(&mut live)?.is_null());

        // What is sent while a turn runs joins it, and the turn stops when asked.
        live.take("{\"method\":\"turn/started\",\"params\":{\"turn\":{\"id\":\"u1\"}}}\n");
        let steered = lines(&live.send("Also the dates", &[]).0)?;
        assert_eq!(
            (&steered[0]["method"], &steered[0]["params"]["expectedTurnId"]),
            (&json!("turn/steer"), &json!("u1"))
        );
        let stop = lines(&live.stop())?;
        assert_eq!(
            (&stop[0]["method"], &stop[0]["params"]),
            (&json!("turn/interrupt"), &json!({ "turnId": "u1", "threadId": "t1" }))
        );
        assert_eq!(lines(&live.send("/compact", &[]).0)?[0]["method"], "thread/compact/start");
        Ok(())
    }

    #[test]
    fn a_refusal_takes_what_was_typed_and_an_ask_deck_cannot_answer_is_refused() -> Result<()> {
        let mut live = Live::new(Some("t1"), Path::new("/work/demo"));
        live.hello();
        let ready = json!({ "id": "thread:3", "result": {
            "thread": { "id": "t1" }, "approvalPolicy": "on-request", "sandbox": { "type": "readOnly" },
        } });
        let turn = json!({ "method": "turn/started", "params": { "turn": { "id": "u1" } } });
        let edit = json!({ "method": "item/fileChange/requestApproval", "id": 7, "params": { "itemId": "e1" } });
        let question = json!({ "id": "word", "header": "Word", "question": "Which word?",
            "options": [{ "label": "alpha", "description": "First" }] });
        let asked = json!({ "method": "item/tool/requestUserInput", "id": "q",
            "params": { "itemId": "c1", "questions": [question] } });
        let elicit = json!({ "method": "mcpServer/elicitation/request", "id": 9, "params": {} });
        let (told, back) = live.take(&format!("{ready}\n{turn}\n{edit}\n{asked}\n{elicit}\n"));
        let back = lines(&back)?;
        assert_eq!((&back[0]["id"], back[0]["error"]["code"].as_i64()), (&json!(9), Some(-32601)));
        let asks: Vec<&Ask> = (told.iter())
            .filter_map(|event| match event {
                Event::Ask(ask) => Some(ask),
                _ => None,
            })
            .collect();
        let [_, question] = asks[..] else { bail!("two asks, not {}", asks.len()) };
        let About::Question { questions } = &question.about else {
            bail!("the second ask is a question")
        };
        assert_eq!(
            (questions[0].text.as_str(), questions[0].choices[0].label.as_str()),
            ("Which word?", "alpha")
        );

        // A refusal leaves the turn going, and what was typed goes to the agent after it.
        let denied = lines(&live.answer("7", Answer::Deny { note: "Edit the copy".into() })?.0)?;
        assert_eq!(denied[0], json!({ "id": 7, "result": { "decision": "decline" } }));
        assert_eq!(
            (&denied[1]["method"], &denied[1]["params"]["input"][0]["text"]),
            (&json!("turn/steer"), &json!("Edit the copy"))
        );
        let (chosen, told) =
            live.answer("q", Answer::Choices { choices: vec![vec!["alpha".into()]] })?;
        let answers = json!({ "word": { "answers": ["alpha"] } });
        assert_eq!(lines(&chosen)?[0], json!({ "id": "q", "result": { "answers": answers } }));
        // Codex tells no item for its questions, so the answered step is told at once.
        let [Event::Item(Item { row: Row::Step(step), .. })] = &told[..] else {
            panic!("{told:?}")
        };
        assert_eq!(
            (step.asked[0].answer.clone(), step.state),
            (vec!["alpha".to_owned()], State::Done)
        );
        // A turn that ends leaves nothing asked.
        let ask = json!({ "method": "item/commandExecution/requestApproval", "id": 8, "params": { "itemId": "x" } });
        let ended =
            json!({ "method": "turn/completed", "params": { "turn": { "status": "completed" } } });
        live.take(&format!("{ask}\n{ended}\n"));
        assert!(live.answer("8", Answer::Allow).is_err());
        Ok(())
    }

    #[test]
    fn a_thread_that_cannot_open_fails_what_is_sent_and_one_found_again_is_not_opened_again()
    -> Result<()> {
        let failed = |events: &[Event]| match events {
            [
                Event::Item(Item { row: Row::Note { note: Noted::Failed, text }, .. }),
                Event::Turn(Turn { failed: true }),
            ] => Some(text.clone()),
            _ => None,
        };
        // What waited for the thread is dropped, and what is sent then fails at once, in Codex's words.
        let mut live = Live::new(Some("gone"), Path::new("/work"));
        live.hello();
        assert_eq!(live.send("Hi", &[]).0, "");
        let said = "no rollout found for thread id gone";
        let refused = json!({ "id": "thread:2", "error": { "code": -32600, "message": said } });
        let (told, back) = live.take(&line(&refused));
        assert_eq!((failed(&told).as_deref(), back.as_str()), (Some(said), ""));
        let (back, told) = live.send("Again", &[]);
        assert_eq!((failed(&told).as_deref(), back.as_str()), (Some(said), ""));

        // A thread another app writes is noted as open there.
        let mut held = Live::new(Some("t2"), Path::new("/work"));
        held.hello();
        let said = "thread t2 already has an active writer";
        let refused = json!({ "id": "thread:2", "error": { "code": -32600, "message": said } });
        let (told, _) = held.take(&line(&refused));
        assert!(
            matches!(
                &told[..],
                [
                    Event::Item(Item { row: Row::Note { note: Noted::Elsewhere, .. }, .. }),
                    Event::Turn(_)
                ]
            ),
            "{told:?}"
        );

        // One found again had its thread opened, though what it answered then was not kept,
        // and what it asked and had answered is asked no more.
        let mut found = Live::new(Some("t1"), Path::new("/work"));
        let ask = json!({ "method": "item/commandExecution/requestApproval", "id": 8, "params": { "itemId": "x" } });
        let resolved = json!({ "method": "serverRequest/resolved", "params": { "requestId": 8 } });
        let told = found.found(&format!("{ask}\n{resolved}\n"));
        assert!(!told.iter().any(|event| matches!(event, Event::Ask(_))));
        let hello = lines(&found.hello())?;
        let methods: Vec<&str> = hello.iter().filter_map(|line| line["method"].as_str()).collect();
        assert_eq!(methods, ["model/list", "skills/list"]);
        let sent = lines(&found.send("Go on", &[]).0)?;
        assert_eq!(
            (&sent[0]["method"], &sent[0]["params"]["threadId"]),
            (&json!("turn/start"), &json!("t1"))
        );
        Ok(())
    }

    #[test]
    fn a_rollout_tells_a_stopped_turn_a_thought_and_nothing_of_what_is_no_item() {
        let lines = [
            r#"{"type":"session_meta","payload":{"id":"t1","cwd":"/work"}}"#,
            r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Hidden"}]}}"#,
            r#"{"type":"event_msg","payload":{"type":"token_count","info":null}}"#,
            r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"UserMessage","id":"u1","content":[{"type":"text","text":"Look"},{"type":"local_image","path":"/tmp/shot.png"}]}}}"#,
            r#"{"type":"event_msg","payload":{"type":"item_completed","started_at_ms":1000,"completed_at_ms":3500,"item":{"type":"Reasoning","id":"r1","summary_text":["Checking the file"],"raw_content":[]}}}"#,
            r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"CommandExecution","id":"c1","command":["/bin/zsh","-lc","false"],"cwd":"file:///work","parsed_cmd":[{"type":"unknown","cmd":"false"}],"status":"failed","aggregated_output":"","exit_code":1}}}"#,
            r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"FileChange","id":"f1","changes":{"/work/a.md":{"type":"add","unified_diff":"one\ntwo\n"},"/work/b.md":{"type":"update","unified_diff":"@@ -3,1 +3,1 @@\n-x\n+y\n"}},"status":"completed"}}}"#,
            r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"SubAgentActivity","id":"s1","kind":"started","agent_thread_id":"a1","agent_path":"/root/dfs_classics"}}}"#,
            r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"SubAgentActivity","id":"s2","kind":"completed","agent_thread_id":"a1","agent_path":"/root/dfs_classics"}}}"#,
            r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"Extension","id":"x1","kind":"clock.sleep","durationMs":20000}}}"#,
            r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"ContextCompaction","id":"k1"}}}"#,
            r#"{"type":"event_msg","payload":{"type":"turn_aborted","turn_id":"t9","reason":"interrupted","duration_ms":4249}}"#,
        ];
        let events = read(lines.into_iter());
        let rows = rows(&events);
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["u1", "r1", "c1", "f1", "f1:1", "s1", "s2", "x1", "k1", "t9:stopped"]);
        assert_eq!(rows[0].row, Row::Said { by: By::You, text: "Look".into(), pictures: 1 });
        assert_eq!(rows[1].row, Row::Thought { text: "Checking the file".into(), took: None });
        let steps = steps(&rows);
        assert_eq!((steps[0].title.as_str(), steps[0].state), ("false", State::Failed));
        let added = vec!["+one".to_owned(), "+two".into()];
        assert_eq!(steps[1].hunks, [Hunk { old: 1, new: 1, lines: added }]);
        assert_eq!(
            (steps[2].path.as_deref(), steps[2].hunks[0].old, &steps[2].hunks[0].lines),
            (Some("/work/b.md"), 3, &vec!["-x".to_owned(), "+y".into()])
        );
        // What a sub-agent did is a step of its own, and so is a wait by the clock.
        let named: Vec<(Does, &str)> =
            steps[3..].iter().map(|step| (step.does, step.title.as_str())).collect();
        assert_eq!(
            named,
            [
                (Does::Agent, "Started dfs_classics"),
                (Does::Agent, "dfs_classics finished"),
                (Does::Run, "sleep 20"),
            ]
        );
        assert_eq!(rows[8].row, Row::note(Noted::Compacted));
        assert_eq!(rows[9].row, Row::note(Noted::Stopped));
        assert_eq!(events.last(), Some(&Event::Turn(Turn { failed: false })));
    }

    #[test]
    fn a_thought_shows_once_its_words_come_and_not_when_it_has_none() {
        let message =
            |method: &str, params: Value| json!({ "method": method, "params": params }).to_string();
        let item = |method: &str, id: &str, summary: Value| {
            let item = json!({ "type": "reasoning", "id": id, "summary": summary, "content": [] });
            message(method, json!({ "item": item }))
        };
        let delta = |text: &str| {
            message("item/reasoning/summaryTextDelta", json!({ "itemId": "r1", "delta": text }))
        };
        let lines = [
            item("item/started", "r1", json!([])),
            delta("Reading"),
            delta(" the file"),
            message(
                "item/reasoning/summaryPartAdded",
                json!({ "itemId": "r1", "summaryIndex": 1 }),
            ),
            delta("Then edit"),
            item("item/completed", "r1", json!(["Reading the file", "Then edit"])),
            item("item/started", "r2", json!([])),
            item("item/completed", "r2", json!([])),
        ];
        let events = read(lines.iter().map(String::as_str));
        let thought = |text: &str| {
            let row = Row::Thought { text: text.into(), took: None };
            Event::Item(Item { id: "r1".into(), within: None, at: None, row })
        };
        let more = |text: &str| Event::More { id: "r1".into(), text: text.into() };
        assert_eq!(
            events,
            [
                thought("Reading"),
                more(" the file"),
                more("\n\n"),
                more("Then edit"),
                thought("Reading the file\n\nThen edit"),
            ]
        );
    }

    #[test]
    fn a_step_its_turn_was_stopped_in_is_cut_short() {
        let command = json!({ "type": "commandExecution", "id": "c1", "command": "/bin/zsh -lc 'sleep 20'",
            "commandActions": [{ "type": "unknown", "command": "sleep 20" }], "status": "inProgress" });
        let lines = [
            json!({ "method": "item/started", "params": { "item": command } }).to_string(),
            json!({ "method": "turn/completed", "params": { "turn": { "id": "u1", "status": "interrupted", "durationMs": 900 } } }).to_string(),
        ];
        let events = read(lines.iter().map(String::as_str));
        let rows = rows(&events);
        let states: Vec<_> = steps(&rows).iter().map(|step| step.state).collect();
        assert_eq!(states, [State::Failed]);
        assert_eq!(rows[1].row, Row::note(Noted::Stopped));
        assert_eq!(events.last(), Some(&Event::Turn(Turn { failed: false })));
    }

    #[test]
    fn a_command_is_read_without_its_shell() {
        assert_eq!(inner(&json!(r"/bin/zsh -lc 'echo '\''hi'\'''")), "echo 'hi'");
        assert_eq!(inner(&json!(r#"/bin/zsh -lc "rg -n \"a b\" \$HOME""#)), r#"rg -n "a b" $HOME"#);
        assert_eq!(inner(&json!(["/bin/zsh", "-lc", "ls"])), "ls");
        assert_eq!(inner(&json!("make test")), "make test");
    }

    #[test]
    fn a_plan_an_error_and_how_full_the_context_is_are_told() {
        let message =
            |method: &str, params: Value| json!({ "method": method, "params": params }).to_string();
        let told = [
            message("turn/plan/updated", json!({ "turnId": "u1", "plan": [
                { "step": "Read notes", "status": "completed" }, { "step": "Answer", "status": "inProgress" } ] })),
            message("error", json!({ "turnId": "u1", "willRetry": true, "error": { "message": "Reconnecting" } })),
            message("error", json!({ "turnId": "u1", "willRetry": false, "error": { "message": "You've hit your usage limit." } })),
            message("thread/tokenUsage/updated", json!({ "threadId": "t1", "turnId": "u1", "tokenUsage": {
                "total": { "totalTokens": 40385 }, "last": { "totalTokens": 20248 }, "modelContextWindow": 258_400 } })),
            // A rollout keeps the plan as the call that made it.
            json!({ "timestamp": "2026-12-01T18:57:00Z", "type": "response_item", "payload": { "type": "function_call",
                "name": "update_plan", "call_id": "call_1", "arguments": "{\"plan\":[{\"step\":\"Read notes\",\"status\":\"pending\"}]}" } }).to_string(),
            json!({ "timestamp": "2026-12-01T18:57:01Z", "type": "event_msg", "payload": { "type": "error", "message": "Stream disconnected" } }).to_string(),
        ];
        let events = read(told.iter().map(String::as_str));
        let fill = events.iter().find_map(|event| match event {
            Event::Facts(Facts { context: Some(fill), .. }) => Some((fill.used, fill.window)),
            _ => None,
        });
        assert_eq!(fill, Some((20248, 258_400)));
        let rows: Vec<_> = rows(&events).into_iter().map(|item| (item.id, item.row)).collect();
        let task = |text: &str, state| Task { text: text.into(), state };
        let failed = |text: &str| Row::Note { note: Noted::Failed, text: text.into() };
        assert_eq!(
            rows,
            [
                (
                    "plan:u1".into(),
                    Row::Tasks {
                        tasks: vec![
                            task("Read notes", State::Done),
                            task("Answer", State::Running)
                        ]
                    }
                ),
                ("error:u1".into(), failed("You've hit your usage limit.")),
                ("call_1".into(), Row::Tasks { tasks: vec![task("Read notes", State::Pending)] }),
                ("error:2026-12-01T18:57:01Z".into(), failed("Stream disconnected")),
            ]
        );
    }

    #[test]
    fn a_fork_keeps_the_turn_before_the_row_and_names_the_rollout_it_continues() -> Result<()> {
        let started = |turn: &str| {
            json!({ "type": "event_msg", "payload": { "type": "task_started", "turn_id": turn } })
                .to_string()
        };
        let said = |turn: &str, id: &str| {
            json!({ "type": "event_msg", "payload": { "type": "item_completed", "turn_id": turn,
            "item": { "type": "UserMessage", "id": id, "content": [{ "type": "text", "text": "Hi" }] } } }).to_string()
        };
        let rollout = [started("t1"), said("t1", "m1"), started("t2"), said("t2", "m2")];
        let last = |row: &str| fork_point(rollout.iter().map(String::as_str), row).map(|p| p.last);
        assert_eq!((last("m2"), last("m1")), (Some(Some("t1".into())), Some(None)));
        assert_eq!(last("m9"), None);
        // No row forks the whole thread, through its last turn.
        assert_eq!(last(""), Some(Some("t2".into())));
        assert!(fork_point(std::iter::empty(), "").is_none());

        let point = Point { last: Some("t1".into()), ran: vec![("effort".into(), "low".into())] };
        let mut fork = Live::fork("p1", point, Path::new("/work"));
        let hello = lines(&fork.hello())?;
        assert_eq!(hello[2]["method"], "thread/fork");
        assert_eq!(hello[2]["params"]["approvalsReviewer"], "auto_review");
        assert_eq!(
            (&hello[2]["params"]["threadId"], &hello[2]["params"]["lastTurnId"]),
            (&json!("p1"), &json!("t1"))
        );
        // Codex starts a fork on its own defaults; the fork runs with what its thread ran with.
        let answer = json!({ "id": "thread:2", "result": { "thread": { "id": "f1" }, "model": "gpt-6.2-astra",
            "reasoningEffort": "max", "approvalPolicy": "on-request", "sandbox": { "type": "readOnly" } } });
        fork.take(&format!("{answer}\n"));
        assert_eq!(lines(&fork.send("Hi", &[]).0)?[0]["params"]["effort"], "low");
        // Nothing before the first message is kept, so that fork is a new thread.
        let hello = lines(&Live::fork("p1", Point::default(), Path::new("/work")).hello())?;
        assert_eq!(hello[2]["method"], "thread/start");

        let dir = tempfile::TempDir::new()?;
        let kept = dir.path().join("rollout.jsonl");
        let meta = json!({ "type": "session_meta", "payload": { "id": "f1",
            "history_base": { "thread_id": "p1", "end_ordinal_exclusive": 4, "end_byte_offset": 120 } } });
        std::fs::write(&kept, format!("{meta}\n{}\n", started("t3")))?;
        assert_eq!(base(&kept)?, Some(("p1".into(), 120)));
        std::fs::write(&kept, format!("{}\n", started("t3")))?;
        assert_eq!(base(&kept)?, None);
        Ok(())
    }

    #[test]
    fn a_rollout_keeps_questions_with_their_answers() {
        // As Codex 0.172.0 kept a question asked in Plan mode.
        let lines = [
            r#"{"timestamp":"2026-12-07T03:56:42.749Z","type":"response_item","payload":{"type":"function_call","name":"request_user_input","arguments":"{\"questions\":[{\"header\":\"Colour\",\"id\":\"colour\",\"question\":\"Which colour do you prefer?\",\"options\":[{\"label\":\"Red\",\"description\":\"Choose red.\"},{\"label\":\"Blue\",\"description\":\"Choose blue.\"}]}]}","call_id":"call_b1"}}"#,
            r#"{"timestamp":"2026-12-07T03:56:43.554Z","type":"response_item","payload":{"type":"function_call_output","call_id":"call_b1","output":"{\"answers\":{\"colour\":{\"answers\":[\"Blue\"]}}}"}}"#,
        ];
        let mut decoder = Decoder::default();
        let events: Vec<Event> = lines.iter().flat_map(|line| decoder.read(line)).collect();
        let rows = rows(&events);
        let [Item { row: Row::Step(step), .. }] = &rows[..] else { panic!("{rows:?}") };
        assert_eq!(step.title, "Which colour do you prefer?");
        assert_eq!(
            (step.asked[0].answer.clone(), step.state),
            (vec!["Blue".to_owned()], State::Done)
        );
    }
}

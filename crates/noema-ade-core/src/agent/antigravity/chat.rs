//! Antigravity as a chat, from its transcript. `agy` keeps a conversation's
//! steps one to a line in `brain/<id>/.system_generated/logs/transcript_full.jsonl`;
//! as it runs, it speaks ACP, which [`acp`](crate::agent::acp) reads.
//!
//! | Step | Becomes |
//! | --- | --- |
//! | `USER_INPUT` | What the person said: what its `<USER_REQUEST>` holds |
//! | `PLANNER_RESPONSE` | What the agent thought and said, and a step for each tool it called |
//! | `GENERIC` | What the oldest call still unanswered answered |
//! | `ERROR_MESSAGE`, `CHECKPOINT` | A note |
//!
//! A call of `update_steps` is the agent's task list. No step names the call
//! it answers, so the calls of a response are answered in order. Read from
//! `agy` 1.5.21; the transcript is undocumented, so only these fields are read.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};

use chrono::DateTime;
use serde_json::Value;

use super::Antigravity;
use crate::{
    agent::{Agent, acp},
    chat::{
        By, Chat, Decode, Does, Driver, Event, Hunk, Item, Noted, Row, State, Step, Task, asked,
        clipped, diff, millis, word,
    },
    files::written,
};

impl Chat for Antigravity {
    fn decoder(&self) -> Box<dyn Decode> {
        Box::<Decoder>::default()
    }

    /// It runs as a chat over ACP.
    fn driver(&self, id: Option<&str>, folder: &Path) -> Box<dyn Driver> {
        Box::new(acp::Live::new(Agent::Antigravity, id, folder))
    }

    /// The steps that call a tool that writes a file.
    fn written(&self, record: &Path) -> Vec<PathBuf> {
        written::read(record, &written::quoted(&EDITS), |record, found| {
            written::calls(record, &EDITS, "args", &PATHS, found);
        })
    }
}

/// The tools that write a file, by name, and the keys their arguments name it by.
const EDITS: [&str; 6] = [
    "write_file",
    "edit_file",
    "write_to_file",
    "replace_file_content",
    "multi_replace_file_content",
    "create_file",
];
const PATHS: [&str; 5] = ["Path", "TargetFile", "AbsolutePath", "FilePath", "path"];

/// Reads a transcript's steps in order, remembering the calls still to be answered.
#[derive(Default)]
struct Decoder {
    /// Each call made and not yet answered, as the row it is, or none for a
    /// call that is no step.
    calls: VecDeque<Option<Item>>,
}

impl Decode for Decoder {
    fn read(&mut self, line: &str) -> Vec<Event> {
        Self::read(self, line)
    }
}

impl Decoder {
    /// What one line of a transcript tells.
    fn read(&mut self, line: &str) -> Vec<Event> {
        let Ok(step) = serde_json::from_str::<Value>(line) else { return Vec::new() };
        let Some(index) = step["step_index"].as_u64() else { return Vec::new() };
        let at = millis(&step["created_at"]);
        let item = |id: String, row: Row| Event::Item(Item { id, within: None, at, row });
        match step["type"].as_str().unwrap_or_default() {
            "USER_INPUT" => {
                self.calls.clear();
                let text = request(step["content"].as_str().unwrap_or_default());
                vec![item(index.to_string(), Row::Said { by: By::You, text, pictures: 0 })]
            }
            "PLANNER_RESPONSE" => {
                let mut told = Vec::new();
                if let Some(text) = step["thinking"].as_str().filter(|text| !text.trim().is_empty())
                {
                    let row = Row::Thought { text: text.trim().to_owned(), took: None };
                    told.push(item(format!("{index}:thought"), row));
                }
                if let Some(text) = step["content"].as_str().filter(|text| !text.trim().is_empty())
                {
                    let row = Row::Said { by: By::Agent, text: text.to_owned(), pictures: 0 };
                    told.push(item(format!("{index}:said"), row));
                }
                let calls = step["tool_calls"].as_array().into_iter().flatten();
                for (nth, call) in calls.enumerate() {
                    let id = format!("{index}:{nth}");
                    let (name, args) = (call["name"].as_str().unwrap_or_default(), &call["args"]);
                    let row = tasks(name, args).unwrap_or_else(|| Row::Step(step_of(name, args)));
                    let made = Item { id, within: None, at, row };
                    self.calls.push_back(matches!(made.row, Row::Step(_)).then(|| made.clone()));
                    told.push(Event::Item(made));
                }
                // A response that only thought, as Gemini may end with, ends the turn without a word.
                if told.iter().all(|event| {
                    matches!(event, Event::Item(Item { row: Row::Thought { .. }, .. }))
                }) {
                    let row = Row::Note {
                        note: Noted::Failed,
                        text: "The agent ended its turn without a word".into(),
                    };
                    told.push(item(format!("{index}:note"), row));
                }
                told
            }
            "GENERIC" => {
                let Some(Some(mut made)) = self.calls.pop_front() else { return Vec::new() };
                if let Row::Step(step_made) = &mut made.row {
                    let text =
                        step["content"].as_str().or(step["error"].as_str()).unwrap_or_default();
                    answered(step_made, text, step["status"] == "ERROR");
                }
                vec![Event::Item(made)]
            }
            "ERROR_MESSAGE" => {
                let text = step["error"].as_str().unwrap_or_default().to_owned();
                vec![item(index.to_string(), Row::Note { note: Noted::Failed, text })]
            }
            // What came before was summed up to make room, and the calls it
            // left unanswered are no longer answered.
            "CHECKPOINT" => {
                self.calls.clear();
                let text = step["content"].as_str().unwrap_or_default().to_owned();
                vec![item(index.to_string(), Row::Note { note: Noted::Compacted, text })]
            }
            _ => Vec::new(),
        }
    }
}

/// What the person typed: what `agy` wrapped as their request, without what
/// it adds for itself.
fn request(content: &str) -> String {
    let inner = content
        .split_once("<USER_REQUEST>")
        .and_then(|(_, rest)| rest.split_once("</USER_REQUEST>"));
    inner.map_or(content, |(request, _)| request).trim().to_owned()
}

/// The task list a call of `update_steps` gives.
pub(crate) fn tasks(name: &str, args: &Value) -> Option<Row> {
    let steps = args["steps"].as_array().filter(|_| name == "update_steps")?;
    let task = |step: &Value| Task {
        text: word(step, "title"),
        state: match step["status"].as_str() {
            Some("done" | "completed") => State::Done,
            Some("in_progress") => State::Running,
            _ => State::Pending,
        },
    };
    Some(Row::Tasks { tasks: steps.iter().map(task).collect() })
}

/// A call of `name` with `args` as a step: what kind of work it is, and what names it.
pub(crate) fn step_of(name: &str, args: &Value) -> Step {
    let given = |key: &str| args[key].as_str().map(str::to_owned);
    let path = PATHS.iter().find_map(|key| given(key));
    // What it was given, in the agent's own words where it has them: a
    // command, a message, or the questions it asks.
    let given_as = |key: &str| given(key).map(|text| (line_of(&text), text));
    let said = match name {
        "invoke_subagent" => given("Prompt").map(|text| {
            (given("Role").or_else(|| given("TypeName")).unwrap_or_else(|| line_of(&text)), text)
        }),
        "send_message" => given_as("Message"),
        _ => given_as("CommandLine"),
    };
    let told = || said.as_ref().map(|(told, _)| told.clone());
    let (does, title) = match name {
        "run_command" | "command_status" | "send_command_input" => (Does::Run, told()),
        _ if EDITS.contains(&name) => (Does::Edit, path.clone()),
        _ if name.starts_with("read_") && name != "read_url_content" => (Does::Read, path.clone()),
        "view_file" | "list_dir" | "view_code_item" | "view_file_outline" => {
            (Does::Read, path.clone().or_else(|| given("DirectoryPath")))
        }
        "search_web" => (Does::Search, given("query")),
        "grep_search" | "find_by_name" | "codebase_search" => {
            (Does::Search, given("Query").or_else(|| given("Pattern")))
        }
        "read_url_content" => (Does::Fetch, given("Url")),
        _ if name.starts_with("browser_") => (Does::Fetch, given("Url")),
        "invoke_subagent" | "send_message" => (Does::Agent, told()),
        "ask_question" => {
            (Does::Other, args["questions"][0]["question"].as_str().map(str::to_owned))
        }
        // A tool of its own, or one of an MCP server, which it sums up itself.
        _ => (Does::Other, told().or_else(|| given("toolSummary"))),
    };
    let asked = if name == "ask_question" { asked(&args["questions"]) } else { Vec::new() };
    Step {
        does,
        title: title.unwrap_or_else(|| name.to_owned()),
        input: said.map_or_else(|| args.to_string(), |(_, given)| given),
        path,
        line: args["StartLine"].as_u64(),
        hunks: edits(args),
        asked,
        ..Step::running(name)
    }
}

/// The first line of what the agent was given, which names the call.
fn line_of(text: &str) -> String {
    text.lines().next().unwrap_or_default().to_owned()
}

/// What an edit's arguments change: a target replaced, replacements in
/// chunks, or a file written whole.
fn edits(args: &Value) -> Vec<Hunk> {
    if let Some(chunks) = args["ReplacementChunks"].as_array() {
        let chunk =
            |chunk: &Value| diff(&word(chunk, "TargetContent"), &word(chunk, "ReplacementContent"));
        return chunks.iter().flat_map(chunk).collect();
    }
    let pairs = [("Target", "Replacement"), ("TargetContent", "ReplacementContent")];
    if let Some((old, new)) = pairs.iter().find(|(old, _)| args[old].is_string()) {
        return diff(&word(args, old), &word(args, new));
    }
    ["Content", "CodeContent"]
        .iter()
        .find_map(|key| args[key].as_str())
        .map_or_else(Vec::new, |written| diff("", written))
}

/// Ends `step` with what its call answered, which `agy` heads with when it
/// began and ended; a command that exited with another code than 0 failed.
pub(crate) fn answered(step: &mut Step, text: &str, failed: bool) {
    let mut times = Vec::new();
    let mut rest = text;
    while let Some((head, after)) = rest.split_once('\n') {
        let Some(at) =
            head.strip_prefix("Created At: ").or_else(|| head.strip_prefix("Completed At: "))
        else {
            break;
        };
        times.extend(DateTime::parse_from_rfc3339(at.trim()).ok());
        rest = after;
    }
    if let [begun, ended, ..] = times[..] {
        step.took = u64::try_from((ended - begun).num_milliseconds()).ok();
    }
    let mut failed = failed;
    if let Some(after) = rest.strip_prefix("Command exited with code ") {
        let (code, printed) = after.split_once('.').unwrap_or((after, ""));
        failed |= code.trim() != "0";
        rest = printed
            .trim_start()
            .strip_prefix("Command output:")
            .unwrap_or(printed)
            .trim_start_matches('\n');
    }
    let rest = rest.replace("\r\n", "\n");
    // Questions are answered a line each, `A1: …`, in the order they were asked.
    for (nth, said) in rest.lines().filter_map(|line| line.strip_prefix('A')?.split_once(": ")) {
        let nth = nth.parse::<usize>().ok().and_then(|nth| nth.checked_sub(1));
        if let Some(asked) = nth.and_then(|nth| step.asked.get_mut(nth)) {
            asked.answer = vec![said.trim().to_owned()];
        }
    }
    if step.asked.iter().all(|asked| asked.answer.is_empty()) {
        (step.output, step.cut) = clipped(&rest);
    }
    step.state = if failed { State::Failed } else { State::Done };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::rows;

    const RECORD: &str = include_str!("../../../../../scripts/stand-ins/chat/agy-record.jsonl");

    #[test]
    fn a_transcript_reads_as_what_was_said_thought_and_done() {
        let mut decoder = Decoder::default();
        let events: Vec<Event> = RECORD.lines().flat_map(|line| decoder.read(line)).collect();
        let rows = rows(&events);
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["0", "1:thought", "1:0", "3:0", "5:0", "7:said"]);
        let Row::Said { by: By::You, text, .. } = &rows[0].row else { panic!("{:?}", rows[0]) };
        assert!(
            text.starts_with("Append the word alpha") && text.ends_with("what it shows."),
            "{text}"
        );
        let steps: Vec<&Step> = rows
            .iter()
            .filter_map(|row| if let Row::Step(step) = &row.row { Some(step) } else { None })
            .collect();
        let kinds: Vec<(Does, State, &str)> =
            steps.iter().map(|step| (step.does, step.state, step.title.as_str())).collect();
        assert_eq!(
            kinds,
            [
                (Does::Read, State::Done, "/work/demo/notes.txt"),
                (Does::Edit, State::Done, "/work/demo/notes.txt"),
                (Does::Run, State::Done, "cat notes.txt"),
            ]
        );
        assert_eq!(steps[0].output, "Showing lines 1-1 of 1\n1: first line");
        assert_eq!(steps[1].hunks[0].lines, [" first line", "+alpha"]);
        assert_eq!(steps[1].took, Some(2000));
        assert_eq!(
            (steps[2].input.as_str(), steps[2].output.as_str()),
            ("cat notes.txt", "first line\nalpha\n")
        );
        assert!(
            matches!(&rows[5].row, Row::Said { by: By::Agent, text, .. } if text.ends_with("followed by `alpha`."))
        );
    }

    #[test]
    fn a_task_list_a_failed_command_and_an_error_read_as_rows() {
        let lines = [
            r#"{"step_index":0,"type":"USER_INPUT","content":"<USER_REQUEST>\nGo\n</USER_REQUEST>"}"#,
            r#"{"step_index":1,"type":"PLANNER_RESPONSE","tool_calls":[{"name":"update_steps","args":{"steps":[{"status":"done","title":"Look"},{"status":"in_progress","title":"Fix"}]}},{"name":"run_command","args":{"CommandLine":"false"}}]}"#,
            r#"{"step_index":2,"type":"GENERIC","status":"DONE","content":"OK"}"#,
            r#"{"step_index":3,"type":"GENERIC","status":"DONE","content":"Command exited with code 1.\n\nCommand output:\nno\r\n"}"#,
            r#"{"step_index":4,"type":"ERROR_MESSAGE","error":"API error: unexpected EOF"}"#,
            r#"{"step_index":5,"type":"PLANNER_RESPONSE","content":"\n","thinking":"Hmm"}"#,
        ];
        let mut decoder = Decoder::default();
        let events: Vec<Event> = lines.iter().flat_map(|line| decoder.read(line)).collect();
        let rows = rows(&events);
        let Row::Tasks { tasks } = &rows[1].row else { panic!("{:?}", rows[1]) };
        assert_eq!(
            tasks.iter().map(|task| task.state).collect::<Vec<_>>(),
            [State::Done, State::Running]
        );
        let Row::Step(step) = &rows[2].row else { panic!("{:?}", rows[2]) };
        assert_eq!((step.state, step.output.as_str()), (State::Failed, "no\n"));
        assert_eq!(
            rows[3].row,
            Row::Note { note: Noted::Failed, text: "API error: unexpected EOF".into() }
        );
        assert_eq!(
            rows[5].row,
            Row::Note {
                note: Noted::Failed,
                text: "The agent ended its turn without a word".into()
            }
        );
    }

    #[test]
    fn questions_sub_agents_and_a_summary_read_as_what_they_are() {
        let lines = [
            r#"{"step_index":0,"type":"PLANNER_RESPONSE","tool_calls":[{"name":"ask_question","args":{"questions":[{"question":"Which parts?","is_multi_select":true,"options":["The write path","The master"]},{"question":"How?","is_multi_select":false,"options":["In chat"]}]}}]}"#,
            r#"{"step_index":1,"type":"GENERIC","status":"DONE","content":"A1: The master\nA2: In chat"}"#,
            r#"{"step_index":2,"type":"PLANNER_RESPONSE","tool_calls":[{"name":"invoke_subagent","args":{"Role":"Paper downloader","TypeName":"browser","Prompt":"Open the page\nand download"}},{"name":"mcp_chrome_devtools_click","args":{"uid":"4_64","toolSummary":"Click the PDF button"}}]}"#,
            r##"{"step_index":3,"type":"CHECKPOINT","content":"# Resuming from a compaction"}"##,
        ];
        let mut decoder = Decoder::default();
        let events: Vec<Event> = lines.iter().flat_map(|line| decoder.read(line)).collect();
        let rows = rows(&events);
        let step = |at: usize| {
            let Row::Step(step) = &rows[at].row else { panic!("{:?}", rows[at]) };
            step
        };
        // The first question names the call, and each is kept with its answer.
        let asked = step(0);
        assert_eq!((asked.does, asked.title.as_str()), (Does::Other, "Which parts?"));
        let answered: Vec<_> = asked
            .asked
            .iter()
            .map(|asked| (asked.question.as_str(), asked.answer.clone()))
            .collect();
        assert_eq!(
            answered,
            [("Which parts?", vec!["The master".to_owned()]), ("How?", vec!["In chat".to_owned()])]
        );
        assert_eq!((asked.state, asked.output.as_str()), (State::Done, ""));
        let sub = step(1);
        assert_eq!((sub.does, sub.title.as_str()), (Does::Agent, "Paper downloader"));
        assert_eq!(sub.input, "Open the page\nand download");
        // A tool of an MCP server is named by the agent's own word on the call.
        assert_eq!(step(2).title, "Click the PDF button");
        assert_eq!(
            rows[3].row,
            Row::Note { note: Noted::Compacted, text: "# Resuming from a compaction".into() }
        );
    }
}

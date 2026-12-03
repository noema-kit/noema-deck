//! Antigravity as a chat, from its transcript. `agy` keeps a conversation's
//! steps one to a line in `brain/<id>/.system_generated/logs/transcript_full.jsonl`;
//! as it runs, it speaks ACP, which [`super::acp`] reads.
//!
//! | Step | Becomes |
//! | --- | --- |
//! | `USER_INPUT` | What the person said: what its `<USER_REQUEST>` holds |
//! | `PLANNER_RESPONSE` | What the agent thought and said, and a step for each tool it called |
//! | `GENERIC` | What the oldest call still unanswered answered |
//! | `ERROR_MESSAGE` | A note |
//!
//! A call of `update_steps` is the agent's task list. No step names the call
//! it answers, so the calls of a response are answered in order. Read from
//! `agy` 1.5.21; the transcript is undocumented, so only these fields are read.

use std::collections::VecDeque;

use chrono::DateTime;
use serde_json::Value;

use super::{By, Does, Event, Item, Noted, Row, State, Step, Task, clipped, diff};
use crate::files::written::{ANTIGRAVITY_KEYS, ANTIGRAVITY_TOOLS};

/// Reads a transcript's steps in order, remembering the calls still to be answered.
#[derive(Default)]
pub struct Decoder {
    /// Each call made and not yet answered, as the row it is, or none for a
    /// call that is no step.
    calls: VecDeque<Option<Item>>,
}

impl Decoder {
    /// What one line of a transcript tells.
    pub fn read(&mut self, line: &str) -> Vec<Event> {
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

/// When a step was written, in milliseconds since 1970.
fn millis(at: &Value) -> Option<u64> {
    let at = DateTime::parse_from_rfc3339(at.as_str()?).ok()?;
    u64::try_from(at.timestamp_millis()).ok()
}

/// The task list a call of `update_steps` gives.
pub(super) fn tasks(name: &str, args: &Value) -> Option<Row> {
    let steps = args["steps"].as_array().filter(|_| name == "update_steps")?;
    let task = |step: &Value| Task {
        text: step["title"].as_str().unwrap_or_default().to_owned(),
        state: match step["status"].as_str() {
            Some("done" | "completed") => State::Done,
            Some("in_progress") => State::Running,
            _ => State::Pending,
        },
    };
    Some(Row::Tasks { tasks: steps.iter().map(task).collect() })
}

/// A call of `name` with `args` as a step: what kind of work it is, and what names it.
pub(super) fn step_of(name: &str, args: &Value) -> Step {
    let given = |key: &str| args[key].as_str().map(str::to_owned);
    let path = ANTIGRAVITY_KEYS.iter().find_map(|key| given(key));
    let (does, title) = match name {
        "run_command" | "command_status" | "send_command_input" => {
            (Does::Run, given("CommandLine"))
        }
        _ if ANTIGRAVITY_TOOLS.contains(&name) => (Does::Edit, path.clone()),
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
        _ => (Does::Other, None),
    };
    Step {
        tool: name.to_owned(),
        does,
        title: title.unwrap_or_else(|| name.to_owned()),
        state: State::Running,
        took: None,
        input: given("CommandLine").unwrap_or_else(|| args.to_string()),
        output: String::new(),
        cut: false,
        path,
        line: args["StartLine"].as_u64(),
        hunks: edits(args),
        agent: None,
        pictures: 0,
    }
}

/// What an edit's arguments change: a target replaced, replacements in
/// chunks, or a file written whole.
fn edits(args: &Value) -> Vec<super::Hunk> {
    let text = |value: &Value, key: &str| value[key].as_str().unwrap_or_default().to_owned();
    if let Some(chunks) = args["ReplacementChunks"].as_array() {
        let chunk =
            |chunk: &Value| diff(&text(chunk, "TargetContent"), &text(chunk, "ReplacementContent"));
        return chunks.iter().flat_map(chunk).collect();
    }
    if args["Target"].is_string() || args["TargetContent"].is_string() {
        let (old, new) = if args["Target"].is_string() {
            (text(args, "Target"), text(args, "Replacement"))
        } else {
            (text(args, "TargetContent"), text(args, "ReplacementContent"))
        };
        return diff(&old, &new);
    }
    ["Content", "CodeContent"]
        .iter()
        .find_map(|key| args[key].as_str())
        .map_or_else(Vec::new, |written| diff("", written))
}

/// Ends `step` with what its call answered, which `agy` heads with when it
/// began and ended; a command that exited with another code than 0 failed.
pub(super) fn answered(step: &mut Step, text: &str, failed: bool) {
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
    (step.output, step.cut) = clipped(&rest.replace("\r\n", "\n"));
    step.state = if failed { State::Failed } else { State::Done };
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORD: &str = include_str!("../../../../scripts/stand-ins/chat/agy-record.jsonl");

    pub(crate) fn rows(events: &[Event]) -> Vec<Item> {
        let mut rows: Vec<Item> = Vec::new();
        for event in events {
            let Event::Item(item) = event else { continue };
            match rows.iter_mut().find(|row| row.id == item.id) {
                Some(row) => *row = item.clone(),
                None => rows.push(item.clone()),
            }
        }
        rows
    }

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
}

//! The events a chat is told, whichever agent tells them: rows under IDs,
//! text added to a row, asks, turns' ends and what the agent says of itself.

use serde::{Deserialize, Serialize};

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
            asked: Vec::new(),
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
    /// Another app runs the session, so this one cannot go on until it lets go.
    Elsewhere,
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
    /// The questions it put to the person, with what they answered once known.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub asked: Vec<Asked>,
    /// How many pictures it answered with, such as a screenshot, which
    /// [`picture`](super::picture) reads from the record under the step's ID.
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
    /// Whether an answer of the person's own words is taken besides the choices.
    pub other: bool,
}

/// A question the agent put to the person, and what they answered: nothing
/// while it waits, or where they gave no answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Asked {
    pub question: String,
    pub answer: Vec<String>,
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
            asked: Vec::new(),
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
}

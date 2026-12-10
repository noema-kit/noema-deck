//! Antigravity.
//!
//! The Antigravity CLI, `agy`, keeps a summary of each conversation, with its
//! first message as a preview, in `<home>/conversation_summaries.db`, the
//! title a conversation was given in `<home>/annotations/<id>.pbtxt`, and the
//! prompts typed, with the folder each was typed in, in `<home>/history.jsonl`.
//! None of these is documented, so only the few fields read here are relied
//! on. What a conversation's transcript tells as a chat is in `chat`, the
//! tokens it counts in `usage`, and what was said in `search`.

pub(crate) mod chat;
mod search;
mod usage;

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use chrono::DateTime;
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;

use super::{
    Agent, Launch, Lister, Runs, Sessions, clean_title, entries, has_option, is_uuid,
    light_or_dark, opens_interface, option, require_folder, session_folder, tail,
};
use crate::{
    model::{Session, SessionKey, folder, session::unix_seconds},
    pane::link::file_path,
};

/// Antigravity, as Deck runs and reads it.
pub struct Antigravity;

impl Sessions for Antigravity {
    /// It keeps everything it lists itself, so Deck remembers nothing.
    fn listing(&self) -> Option<Box<dyn Lister>> {
        Some(Box::new(Self))
    }

    /// Every transcript of the CLI and the editor.
    fn records(&self, home: &Path, _: bool) -> Result<Vec<PathBuf>> {
        transcripts(home)
    }

    fn open(&self, session: &Session) -> Result<Launch> {
        let id = session.key.id.as_str();
        Ok(Launch {
            folder: session_folder(session)?,
            program: program(),
            args: ["--conversation", id].into_iter().chain(MODE).map(String::from).collect(),
            env: Vec::new(),
        })
    }

    /// `agy` chooses the conversation's ID itself and lists it once it has a
    /// first step.
    fn start(&self, _: &str, folder: &Path, _: Option<&str>) -> Result<Launch> {
        require_folder(folder)?;
        let args = MODE.map(String::from).to_vec();
        Ok(Launch { folder: folder.into(), program: program(), args, env: Vec::new() })
    }

    fn program(&self) -> Option<String> {
        Some(program())
    }

    /// The conversation `agy` last names in the log it writes as it runs,
    /// `log/cli-<time>.log`, which it holds open.
    fn running(&self, home: &Path, processes: &[u32]) -> Option<String> {
        let logs = home.join("log");
        let log = processes.iter().find_map(|process| {
            let open = crate::system::open_files(*process).into_iter();
            open.filter(|path| path.parent() == Some(logs.as_path())).find(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("cli-"))
            })
        })?;
        last_conversation(&String::from_utf8_lossy(&tail(&log, 1 << 20).ok()?))
    }

    /// By its colour scheme, whose last word says which.
    fn draws_light(&self) -> Option<bool> {
        let chosen = color_scheme(&home().ok()?.join("settings.json"))?;
        light_or_dark(&chosen, |name, word| name.ends_with(word))
    }

    /// Its interface, unless printing one answer or naming itself; on the
    /// conversation `--conversation` names.
    fn typed(&self, args: &[String]) -> Runs {
        if !opens_interface(args)
            || has_option(args, &["-p", "--print", "--prompt", "-h", "--help"])
        {
            return Runs::Other;
        }
        Runs::Session(option(args, &["-r", "--resume", "--conversation"]))
    }

    /// `agy` speaking ACP, which is told which session to resume or start
    /// once it runs.
    fn as_chat(&self, launch: Launch) -> Launch {
        Launch { args: vec!["acp".into()], ..launch }
    }

    /// Gives `launch` the colour scheme matching the one chosen in `agy`'s
    /// settings for a light or a dark terminal, when the chosen one is of the
    /// other kind, for this run only.
    fn for_pane(&self, mut launch: Launch, light: bool) -> Launch {
        let chosen = home().ok().and_then(|home| color_scheme(&home.join("settings.json")));
        if let Some(scheme) = chosen.and_then(|chosen| counterpart(&chosen, light)) {
            let settings = serde_json::json!({ "colorScheme": scheme });
            launch.args.extend(["--settings".into(), settings.to_string()]);
        }
        launch
    }
}

impl Lister for Antigravity {
    fn sessions(&mut self, home: &Path) -> Result<Vec<Session>> {
        sessions(home)
    }

    /// The transcript of the conversation, kept by the CLI or the editor.
    fn records_of(&self, home: &Path, id: &str) -> Result<Vec<PathBuf>> {
        Ok(transcript(home, id).into_iter().collect())
    }

    fn rename(&self, home: &Path, id: &str, title: &str) -> Result<String> {
        rename(home, id, title)
    }
}

/// The conversation summaries `agy` keeps.
const SUMMARIES: &str = "conversation_summaries.db";
/// Where a conversation's folder under `brain` keeps what was said, a step to
/// a line.
const TRANSCRIPT: &str = ".system_generated/logs/transcript_full.jsonl";

/// Every transcript of the CLI whose folder is `home`, and of the editor,
/// which keeps its folder beside it.
fn transcripts(home: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for app in apps(home) {
        for conversation in entries(&app.join("brain"))? {
            let transcript = conversation.join(TRANSCRIPT);
            if transcript.is_file() {
                found.push(transcript);
            }
        }
    }
    Ok(found)
}

/// The transcript of the conversation `id`, kept by the CLI or the editor.
fn transcript(home: &Path, id: &str) -> Option<PathBuf> {
    if id.is_empty() || id.starts_with('.') || id.contains(['/', '\\']) {
        return None;
    }
    apps(home)
        .into_iter()
        .map(|app| app.join("brain").join(id).join(TRANSCRIPT))
        .find(|path| path.is_file())
}

/// The summary the last compaction of the conversation `id` left in its
/// transcript, if any.
pub(crate) fn last_summary(id: &str) -> Option<String> {
    let text = fs::read_to_string(transcript(&home().ok()?, id)?).ok()?;
    text.lines().rev().find_map(|line| {
        let step = serde_json::from_str::<serde_json::Value>(line).ok()?;
        (step["type"] == "CHECKPOINT")
            .then(|| step["content"].as_str().unwrap_or_default().to_owned())
    })
}

/// The folders of the CLI, `home`, and of the editor, which keeps its own beside it.
fn apps(home: &Path) -> Vec<PathBuf> {
    let editor = home.with_file_name("antigravity");
    if editor == home { vec![editor] } else { vec![home.to_owned(), editor] }
}

/// The Antigravity CLI's own folder: `$NOEMA_DECK_ANTIGRAVITY_HOME`, else
/// `~/.gemini/antigravity-cli`. `agy` itself always uses the latter.
pub fn home() -> Result<PathBuf> {
    folder::from_env("NOEMA_DECK_ANTIGRAVITY_HOME", ".gemini/antigravity-cli")
}

/// Every conversation under the folder `home` that `agy` offers to resume, in
/// no order. A machine where `agy` has never run has none.
fn sessions(home: &Path) -> Result<Vec<Session>> {
    let summaries = home.join(SUMMARIES);
    if !summaries.is_file() {
        return Ok(Vec::new());
    }
    let titles = titles(&home.join("annotations"))?;
    let typed_in = typed_in(&home.join("history.jsonl"));
    let mut sessions = Vec::new();
    for summary in read_summaries(&summaries)? {
        let Summary { id, title, folder, modified } = summary;
        // A conversation deleted from `agy` leaves its summary for a while.
        let Ok(metadata) = fs::metadata(home.join(format!("conversations/{id}.db"))) else {
            continue;
        };
        let Some(title) = titles.get(&id).cloned().or(title) else { continue };
        let folder = folder.or_else(|| typed_in.get(&id).cloned());
        let written = unix_seconds(metadata.modified()?);
        let key = SessionKey { agent: Agent::Antigravity, id };
        sessions.push(Session {
            key,
            title,
            folder,
            updated: written.max(modified),
            host: None,
            acp: None,
        });
    }
    Ok(sessions)
}

/// Names a conversation the way `agy` does, in its annotations, which `agy`
/// shows and copies into its summaries. Answers with the name as stored.
fn rename(home: &Path, id: &str, title: &str) -> Result<String> {
    // Text format would need control characters escaped, and no name needs them.
    let title: String = title.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let title = super::title(&title)?;
    ensure!(is_uuid(id), "Session {id} is not an Antigravity conversation");
    let dir = home.join("annotations");
    fs::create_dir_all(&dir).with_context(|| format!("Create {}", dir.display()))?;
    let file = dir.join(format!("{id}.pbtxt"));
    // A file that cannot be read is left alone rather than written over
    // without the other annotations it holds.
    let text = match fs::read_to_string(&file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        read => read.with_context(|| format!("Read {}", file.display()))?,
    };
    // Written beside and moved into place, so `agy` never reads half a file.
    let fresh = dir.join(format!(".{id}.pbtxt.new"));
    fs::write(&fresh, with_title(&text, &title))
        .with_context(|| format!("Write {}", fresh.display()))?;
    fs::rename(&fresh, &file).with_context(|| format!("Write {}", file.display()))?;
    Ok(title)
}

/// The mode a conversation Deck opens runs in: Auto, which asks only before
/// what cannot be undone. The person changes it in the chat, or with ⇧⇥ in a
/// terminal.
const MODE: [&str; 2] = ["--mode", "auto"];

/// The executable: `$NOEMA_DECK_ANTIGRAVITY` when set, else `agy` wherever
/// the `PATH` finds it.
pub(crate) fn program() -> String {
    super::program("NOEMA_DECK_ANTIGRAVITY", "agy")
}

/// What a summary says about its conversation.
struct Summary {
    id: String,
    /// The title `agy` gave it, else the first line of its first message.
    /// A new conversation has only the message, which must be enough for
    /// Deck to recognise the session it started.
    title: Option<String>,
    folder: Option<PathBuf>,
    /// When it last changed, in seconds since the epoch, or 0 if unknown.
    modified: i64,
}

/// The summaries of conversations a person had: those with at least one step,
/// and not a sub-agent's.
fn read_summaries(file: &Path) -> Result<Vec<Summary>> {
    let unread = || format!("Read {}", file.display());
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(file, flags).with_context(unread)?;
    connection.busy_timeout(Duration::from_millis(500))?;
    let mut statement = connection
        .prepare(
            "SELECT conversation_id, title, preview, workspace_uris, CAST(last_modified_time AS TEXT)
             FROM conversation_summaries
             WHERE step_count > 0 AND parent_conversation_id = '' AND nesting_depth = 0",
        )
        .with_context(unread)?;
    let rows = statement.query_map([], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?))
    })?;
    let mut summaries = Vec::new();
    for row in rows {
        let (id, title, preview, folders, modified): (String, String, String, String, String) =
            row.with_context(unread)?;
        let title = clean_title(&title).or_else(|| preview.lines().find_map(clean_title));
        let folder = serde_json::from_str::<Vec<String>>(&folders)
            .ok()
            .and_then(|uris| uris.iter().find_map(|uri| file_path(uri)).map(PathBuf::from));
        let modified = DateTime::parse_from_str(&modified, "%Y-%m-%d %H:%M:%S%.f%:z")
            .map_or(0, |time| time.timestamp().max(0));
        summaries.push(Summary { id, title, folder, modified });
    }
    Ok(summaries)
}

/// The title each annotated conversation was given, by conversation.
fn titles(annotations: &Path) -> Result<HashMap<String, String>> {
    let mut titles = HashMap::new();
    for file in entries(annotations)? {
        let Some(id) = file.file_name().and_then(|name| name.to_str()?.strip_suffix(".pbtxt"))
        else {
            continue;
        };
        let Ok(text) = fs::read_to_string(&file) else { continue };
        if let Some(title) = title_field(&text).and_then(|(_, title)| clean_title(&title)) {
            titles.insert(id.to_owned(), title);
        }
    }
    Ok(titles)
}

/// The folder each conversation's prompts were last typed in, by
/// conversation. A summary can lose its folder when an `agy` started in
/// another folder writes it again, while every prompt after the first is
/// recorded with its conversation and folder.
fn typed_in(history: &Path) -> HashMap<String, PathBuf> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Typed {
        conversation_id: Option<String>,
        workspace: Option<PathBuf>,
    }
    let text = fs::read_to_string(history).unwrap_or_default();
    let typed = text.lines().filter_map(|line| serde_json::from_str::<Typed>(line).ok());
    typed.filter_map(|typed| Some((typed.conversation_id?, typed.workspace?))).collect()
}

/// The span and value of the top-level `title` field of a text-format
/// protocol buffer message.
fn title_field(text: &str) -> Option<(std::ops::Range<usize>, String)> {
    let bytes = text.as_bytes();
    let mut depth = 0_usize;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'"' | b'\'' => index = quoted(bytes, index)?.0,
            b'{' | b'<' => {
                depth += 1;
                index += 1;
            }
            b'}' | b'>' => {
                depth = depth.saturating_sub(1);
                index += 1;
            }
            byte if byte.is_ascii_alphabetic() || byte == b'_' => {
                let start = index;
                while index < bytes.len()
                    && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
                {
                    index += 1;
                }
                if depth > 0 || &text[start..index] != "title" {
                    continue;
                }
                let mut value = index;
                while bytes.get(value).is_some_and(u8::is_ascii_whitespace) {
                    value += 1;
                }
                if bytes.get(value) != Some(&b':') {
                    continue;
                }
                value += 1;
                while bytes.get(value).is_some_and(u8::is_ascii_whitespace) {
                    value += 1;
                }
                if matches!(bytes.get(value), Some(b'"' | b'\'')) {
                    let (end, title) = quoted(bytes, value)?;
                    return Some((start..end, title));
                }
            }
            _ => index += 1,
        }
    }
    None
}

/// Reads the quoted string starting at `start`, answering with the index just
/// past it and its value.
fn quoted(bytes: &[u8], start: usize) -> Option<(usize, String)> {
    let quote = bytes[start];
    let mut value = Vec::new();
    let mut index = start + 1;
    loop {
        let byte = *bytes.get(index)?;
        index += 1;
        if byte == quote {
            return Some((index, String::from_utf8_lossy(&value).into_owned()));
        }
        if byte != b'\\' {
            value.push(byte);
            continue;
        }
        let escape = *bytes.get(index)?;
        index += 1;
        let digits = |index: usize, radix: u32, most: usize| {
            let run = bytes[index..]
                .iter()
                .take(most)
                .take_while(|byte| char::from(**byte).is_digit(radix))
                .count();
            let text = std::str::from_utf8(&bytes[index..index + run]).ok()?;
            Some((u8::from_str_radix(text, radix).ok()?, run))
        };
        match escape {
            b'n' => value.push(b'\n'),
            b't' => value.push(b'\t'),
            b'r' => value.push(b'\r'),
            b'x' => {
                let (byte, run) = digits(index, 16, 2)?;
                value.push(byte);
                index += run;
            }
            b'0'..=b'7' => {
                let (byte, run) = digits(index - 1, 8, 3)?;
                value.push(byte);
                index += run - 1;
            }
            other => value.push(other),
        }
    }
}

/// `text` with its top-level `title` field set to `title`.
fn with_title(text: &str, title: &str) -> String {
    let mut field = String::from("title:\"");
    for character in title.chars() {
        match character {
            '"' => field.push_str("\\\""),
            '\\' => field.push_str("\\\\"),
            other => field.push(other),
        }
    }
    field.push('"');
    match title_field(text) {
        Some((span, _)) => format!("{}{field}{}", &text[..span.start], &text[span.end..]),
        None if text.trim().is_empty() => field,
        None => format!("{field}\n{text}"),
    }
}

/// The colour scheme an `agy` settings file names, if it can be read and has one.
fn color_scheme(settings: &Path) -> Option<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Settings {
        color_scheme: String,
    }
    let text = fs::read_to_string(settings).ok()?;
    Some(serde_json::from_str::<Settings>(&text).ok()?.color_scheme)
}

/// The conversation a log of `agy`'s names last, as `conversation <id>`.
fn last_conversation(log: &str) -> Option<String> {
    let said = log
        .match_indices("conversation ")
        .filter_map(|(at, word)| log.get(at + word.len()..at + word.len() + 36));
    said.filter(|id| is_uuid(id)).last().map(String::from)
}

/// The light or dark counterpart of the scheme `chosen`, named by its last
/// word, when `chosen` is of the other kind.
fn counterpart(chosen: &str, light: bool) -> Option<String> {
    let (from, to) = if light { ("dark", "light") } else { ("light", "dark") };
    let base = chosen.strip_suffix(from)?;
    (base.is_empty() || base.ends_with(' ')).then(|| format!("{base}{to}"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const FIRST: &str = "92f0283a-29bf-4aa6-b88a-9d60c0e6d99e";
    const SECOND: &str = "2240b10a-706d-4df9-a89f-26cc426d9a52";
    const EMPTY: &str = "6b4c3a20-0000-4000-8000-000000000000";
    const AGENT: &str = "7c5d4b30-0000-4000-8000-000000000000";
    const LOST: &str = "8d6e5c40-0000-4000-8000-000000000000";

    /// A summaries table with the columns Deck reads, and the rest as `agy` has them.
    fn summaries(home: &Path, rows: &[(&str, &str, &str, &str, i64, &str, &str)]) -> Result<()> {
        let connection = Connection::open(home.join(SUMMARIES))?;
        connection.execute_batch(
            "CREATE TABLE conversation_summaries (conversation_id text, title text NOT NULL DEFAULT '',
             preview text NOT NULL DEFAULT '', step_count integer NOT NULL DEFAULT 0,
             last_modified_time datetime NOT NULL,
             workspace_uris text NOT NULL, parent_conversation_id text NOT NULL DEFAULT '',
             nesting_depth integer NOT NULL DEFAULT 0, PRIMARY KEY (conversation_id))",
        )?;
        for (id, title, preview, folder, steps, time, parent) in rows {
            connection.execute(
                "INSERT INTO conversation_summaries VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                rusqlite::params![
                    id,
                    title,
                    preview,
                    steps,
                    time,
                    if folder.is_empty() {
                        String::new()
                    } else {
                        json!([format!("file://{folder}")]).to_string()
                    },
                    parent,
                    i64::from(!parent.is_empty()),
                ],
            )?;
            fs::create_dir_all(home.join("conversations"))?;
            fs::write(home.join(format!("conversations/{id}.db")), "")?;
        }
        Ok(())
    }

    #[test]
    fn lists_conversations_people_had_by_their_titles() -> Result<()> {
        let home = tempfile::tempdir()?;
        let late = "2100-01-01 00:00:00.5+00:00";
        summaries(
            home.path(),
            &[
                (FIRST, "Quick Status Check", "Hello", "/Work%20Space", 1, late, ""),
                // A new conversation has no title yet, only its first message.
                (
                    SECOND,
                    "",
                    "\n  Check the account\nplease",
                    "/work",
                    2,
                    "0001-01-01 00:00:00+00:00",
                    "",
                ),
                (EMPTY, "", "", "/work", 0, late, ""),
                (AGENT, "Helper", "Help", "/work", 3, late, FIRST),
                // A summary another `agy` wrote again without its folder.
                (LOST, "Lost folder", "Hi", "", 1, "2000-01-01 00:00:00+00:00", ""),
            ],
        )?;
        let history = [
            json!({ "display": "Hi", "timestamp": 1, "workspace": "/first" }),
            json!({ "display": "/model", "timestamp": 2, "workspace": "/old", "conversationId": LOST, "type": "slash_command" }),
            json!({ "display": "Again", "timestamp": 3, "workspace": "/typed", "conversationId": LOST }),
        ];
        let lines: Vec<_> = history.iter().map(ToString::to_string).collect();
        fs::write(home.path().join("history.jsonl"), lines.join("\n"))?;

        let mut sessions = sessions(home.path())?;
        sessions.sort_by_key(|session| std::cmp::Reverse(session.updated));

        let seen: Vec<_> = sessions
            .iter()
            .map(|session| (session.key.id.as_str(), session.title.as_str()))
            .collect();
        assert_eq!(
            seen,
            [(FIRST, "Quick Status Check"), (SECOND, "Check the account"), (LOST, "Lost folder")]
        );
        assert_eq!(sessions[2].folder.as_deref(), Some(Path::new("/typed")));
        assert_eq!(sessions[0].key.agent, Agent::Antigravity);
        assert_eq!(sessions[0].folder.as_deref(), Some(Path::new("/Work Space")));
        assert_eq!(sessions[0].updated, 4_102_444_800);
        assert!(sessions[1].updated > 0);
        Ok(())
    }

    #[test]
    fn renaming_annotates_the_conversation() -> Result<()> {
        let home = tempfile::tempdir()?;
        summaries(
            home.path(),
            &[(FIRST, "Generated", "Hello", "/work", 1, "2026-11-27 13:43:08+00:00", "")],
        )?;
        let annotation = home.path().join(format!("annotations/{FIRST}.pbtxt"));
        assert_eq!(rename(home.path(), FIRST, "  Deck\n \"rename\"\u{7} ")?, "Deck \"rename\"");
        assert_eq!(fs::read_to_string(&annotation)?, r#"title:"Deck \"rename\"""#);
        assert_eq!(sessions(home.path())?[0].title, "Deck \"rename\"");

        fs::write(
            &annotation,
            "last_user_view_time:  {seconds:  5}\ntitle:  \"Old \\303\\251\"  starred: true",
        )?;
        assert_eq!(sessions(home.path())?[0].title, "Old é");
        rename(home.path(), FIRST, "New")?;
        assert_eq!(
            fs::read_to_string(&annotation)?,
            "last_user_view_time:  {seconds:  5}\ntitle:\"New\"  starred: true"
        );
        assert!(rename(home.path(), FIRST, " ").is_err());
        assert!(rename(home.path(), "../escape", "Name").is_err());
        Ok(())
    }

    #[test]
    fn a_nested_title_is_not_the_conversations() {
        let text = "group: { title: \"Group\" } title: 'Own'";
        assert_eq!(title_field(text).map(|(_, title)| title).as_deref(), Some("Own"));
        assert_eq!(
            with_title("group: { title: \"G\" }", "N"),
            "title:\"N\"\ngroup: { title: \"G\" }"
        );
    }

    #[test]
    fn opening_resumes_and_starting_lets_agy_choose_the_id() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let key = SessionKey { agent: Agent::Antigravity, id: FIRST.into() };
        let session = Session {
            key,
            title: "Any".into(),
            folder: Some(folder.path().into()),
            updated: 0,
            host: None,
            acp: None,
        };

        let launch = Antigravity.open(&session)?;

        assert_eq!(
            (launch.program.as_str(), launch.args.as_slice()),
            ("agy", ["--conversation", FIRST, "--mode", "auto"].map(String::from).as_slice())
        );
        // A conversation Deck opens runs in Auto mode.
        assert_eq!(Antigravity.start("", folder.path(), None)?.args, ["--mode", "auto"]);
        assert!(Antigravity.start("", &folder.path().join("gone"), None).is_err());
        Ok(())
    }

    #[test]
    fn a_pane_of_the_other_kind_gets_the_counterpart_scheme() {
        assert_eq!(
            counterpart("colorblind-friendly dark", true).as_deref(),
            Some("colorblind-friendly light")
        );
        assert_eq!(counterpart("light", false).as_deref(), Some("dark"));
        assert_eq!(counterpart("colorblind-friendly dark", false), None);
        assert_eq!(counterpart("terminal", true), None);
        assert_eq!(counterpart("moonlight", false), None);
    }

    #[test]
    fn the_conversation_agy_runs_is_the_last_its_log_names() {
        let log = format!(
            "server.go] Starting language server\nserver.go] GetConversationDetail: found conversation {FIRST} (active=false)\nmanager.go] Streaming conversation {SECOND}\nmanager.go] conversation saved\n"
        );
        assert_eq!(last_conversation(&log).as_deref(), Some(SECOND));
        assert_eq!(last_conversation("nothing open yet"), None);
    }
}

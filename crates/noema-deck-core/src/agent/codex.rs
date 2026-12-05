//! Codex.
//!
//! Codex keeps one rollout per session at
//! `<home>/sessions/<year>/<month>/<day>/rollout-<time>-<id>.jsonl`, which it
//! compresses with zstd once the session is idle, and the names sessions are
//! given in `<home>/session_index.jsonl`. Neither format is documented, so
//! only the few fields read here are relied on. What a rollout tells as a
//! chat is in `chat`, the tokens it counts in `usage`, and what was said
//! in `search`.

mod chat;
mod search;
mod usage;

use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use chrono::{SecondsFormat, Utc};
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;

use super::{
    Agent, Launch, Lister, Runs, Sessions, append, clean_title, has_option, is_uuid, listed,
    opens_interface, require_folder, session_folder,
};
use crate::{
    agent::records::{self, Kept},
    model::{Session, SessionKey, folder, session::unix_seconds},
};

/// Where Codex keeps the names sessions were given, by session.
const INDEX: &str = "session_index.jsonl";

/// The sources of sessions a person can resume: the terminal interface, and
/// the editor and desktop apps. Sub-agents and non-interactive runs are left
/// out, as Codex's own `resume` does.
pub(crate) const INTERACTIVE: [&str; 2] = ["cli", "vscode"];

/// Codex, as Deck runs and reads it.
pub struct Codex;

impl Sessions for Codex {
    fn listing(&self) -> Option<Box<dyn Lister>> {
        Some(Box::<Listing>::default())
    }

    /// Every rollout, archived or not.
    fn records(&self, home: &Path, _: bool) -> Result<Vec<PathBuf>> {
        every_rollout(home)
    }

    fn open(&self, session: &Session) -> Result<Launch> {
        Ok(Launch {
            folder: session_folder(session)?,
            program: program(),
            args: vec!["resume".into(), session.key.id.clone(), MODE.into()],
            env: Vec::new(),
        })
    }

    /// Codex chooses the session's ID itself and stores it once it has begun.
    fn start(&self, _: &str, folder: &Path, _: Option<&str>) -> Result<Launch> {
        require_folder(folder)?;
        let args = vec![MODE.into()];
        Ok(Launch { folder: folder.into(), program: program(), args, env: Vec::new() })
    }

    fn program(&self) -> Option<String> {
        Some(program())
    }

    /// The thread Codex last logs for one of `processes`, in `logs_2.sqlite`,
    /// whose rows name the process as `pid:<number>:`. Only the latest rows
    /// are looked through, as the log grows to gigabytes.
    fn running(&self, home: &Path, processes: &[u32]) -> Option<String> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let logs = Connection::open_with_flags(home.join("logs_2.sqlite"), flags).ok()?;
        let latest = "SELECT thread_id FROM logs WHERE id > (SELECT max(id) FROM logs) - 200000
             AND process_uuid LIKE ?1 AND thread_id IS NOT NULL ORDER BY id DESC LIMIT 1";
        processes.iter().find_map(|process| {
            logs.query_row(latest, [format!("pid:{process}:%")], |row| row.get(0)).ok()
        })
    }

    /// Its interface, as `resume` with or without a session, `fork`, or a
    /// prompt; not a subcommand that runs without it, as `exec`.
    fn typed(&self, args: &[String]) -> Runs {
        if has_option(args, &["-h", "--help", "-V", "--version"]) {
            return Runs::Other;
        }
        match args.first().map(String::as_str) {
            Some("resume") => Runs::Session(args.get(1).filter(|id| !id.starts_with('-')).cloned()),
            Some("fork") => Runs::Session(None),
            _ if opens_interface(args) => Runs::Session(None),
            _ => Runs::Other,
        }
    }

    /// Codex's app server, which is told which session to resume or start
    /// once it runs.
    fn as_chat(&self, launch: Launch) -> Launch {
        Launch { args: vec!["app-server".into()], ..launch }
    }
}

/// Codex's own folder: `$CODEX_HOME`, else `~/.codex`.
pub fn home() -> Result<PathBuf> {
    folder::from_env("CODEX_HOME", ".codex")
}

/// Remembers each rollout as last read, as Claude Code's listing does.
#[derive(Default)]
struct Listing {
    /// Each rollout, or `None` for one that is not a session a person can resume.
    read: Kept<Option<Rollout>>,
}

/// What a rollout says about its session.
#[derive(Clone)]
struct Rollout {
    id: String,
    folder: Option<PathBuf>,
    /// The first prompt typed, which names a session nobody named.
    prompt: Option<String>,
}

impl Lister for Listing {
    /// Every session a person can resume. A machine where Codex has never run
    /// has none.
    fn sessions(&mut self, home: &Path) -> Result<Vec<Session>> {
        let names = names(&home.join(INDEX))?;
        let rollouts = rollouts(&home.join("sessions"))?;
        // Codex replaces a rollout with its compressed copy, so one listed a
        // moment ago may be gone, and is passed over.
        let rollouts: Vec<_> = rollouts.into_iter().map(|path| (Agent::Codex, path)).collect();
        self.read.refresh(&rollouts, |_, path| read_rollout(path))?;
        let sessions = self.read.iter().filter_map(|(_, modified, rollout)| {
            let Rollout { id, folder, prompt } = rollout.clone()?;
            // A session nobody typed in or named is empty, and Codex does not offer it.
            let title = names.get(&id).cloned().or(prompt)?;
            let key = SessionKey { agent: Agent::Codex, id };
            Some(Session {
                key,
                title,
                folder,
                updated: unix_seconds(modified),
                host: None,
                acp: None,
            })
        });
        // A rollout being compressed is briefly there twice.
        Ok(latest(sessions))
    }

    /// Each rollout of it, archived or not: those listed last, and any Codex
    /// archived, whose names hold the ID. One begun since the sessions were
    /// last read, such as a new thread's or a fork's, is found by its name.
    fn records_of(&self, home: &Path, id: &str) -> Result<Vec<PathBuf>> {
        let named = |path: &PathBuf| {
            path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.contains(id))
        };
        let listed = self
            .read
            .iter()
            .filter(|(_, _, rollout)| rollout.as_ref().is_some_and(|rollout| rollout.id == id));
        let listed: Vec<PathBuf> = listed.map(|(path, ..)| path.to_owned()).collect();
        let found = if listed.is_empty() {
            rollouts(&home.join("sessions"))?.into_iter().filter(named).collect()
        } else {
            listed
        };
        let archived = rollouts_in(&home.join("archived_sessions"))?;
        Ok(found.into_iter().chain(archived.into_iter().filter(named)).collect())
    }

    /// Names it the way Codex does, by adding its name to the index, where
    /// `codex resume` also finds sessions by name.
    fn rename(&self, home: &Path, id: &str, title: &str) -> Result<String> {
        let title = super::title(title)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true);
        let record = serde_json::json!({ "id": id, "thread_name": title, "updated_at": now });
        append(&home.join(INDEX), &record)?;
        Ok(title)
    }
}

/// The mode a session Deck opens runs in: Auto, which Codex calls Approve
/// for me, and which asks only for what looks risky. The person changes it
/// in the chat, or with `/permissions` in a terminal.
const MODE: &str = "--approve-for-me";

/// The Codex executable: `$NOEMA_DECK_CODEX` when set, else `codex` wherever
/// the `PATH` finds it.
fn program() -> String {
    super::program("NOEMA_DECK_CODEX", "codex")
}

/// Keeps the most recent of several sessions found under one ID.
fn latest(sessions: impl IntoIterator<Item = Session>) -> Vec<Session> {
    let mut by_id = HashMap::<String, Session>::new();
    for session in sessions {
        match by_id.get(&session.key.id) {
            Some(known) if known.updated >= session.updated => {}
            _ => {
                by_id.insert(session.key.id.clone(), session);
            }
        }
    }
    by_id.into_values().collect()
}

/// The latest name of each session in the index. Later lines rename.
fn names(index: &Path) -> Result<HashMap<String, String>> {
    #[derive(Deserialize)]
    struct Named {
        id: String,
        thread_name: String,
    }
    let Ok(file) = File::open(index) else { return Ok(HashMap::new()) };
    let mut names = HashMap::new();
    for line in BufReader::new(file).lines() {
        let line = line.with_context(|| format!("Read {}", index.display()))?;
        if let Ok(named) = serde_json::from_str::<Named>(&line)
            && let Some(name) = clean_title(&named.thread_name)
        {
            names.insert(named.id, name);
        }
    }
    Ok(names)
}

/// Every rollout under `sessions`, which holds a folder per year, month and
/// day, in the order of their paths.
fn rollouts(sessions: &Path) -> Result<Vec<PathBuf>> {
    let folders = |dir: &Path| -> Result<Vec<PathBuf>> {
        let listed = listed(dir)?.into_iter().filter(|(_, kind)| kind.is_dir());
        Ok(listed.map(|(path, _)| path).collect())
    };
    let mut found = Vec::new();
    for year in folders(sessions)? {
        for month in folders(&year)? {
            for day in folders(&month)? {
                found.extend(rollouts_in(&day)?);
            }
        }
    }
    Ok(found)
}

/// The rollouts in the folder `dir` itself, in the order of their names.
fn rollouts_in(dir: &Path) -> Result<Vec<PathBuf>> {
    let listed = listed(dir)?.into_iter();
    Ok(listed
        .filter(|(path, kind)| kind.is_file() && is_rollout(path))
        .map(|(path, _)| path)
        .collect())
}

/// Every rollout under the Codex folder `home`, archived ones in
/// `<home>/archived_sessions` included, in the order of their paths.
fn every_rollout(home: &Path) -> Result<Vec<PathBuf>> {
    let mut found = rollouts_in(&home.join("archived_sessions"))?;
    found.extend(rollouts(&home.join("sessions"))?);
    Ok(found)
}

/// Whether `path` is named as a rollout, `rollout-<time>-<uuid>.jsonl`,
/// compressed or not.
fn is_rollout(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else { return false };
    let stem = name.strip_suffix(".jsonl").or_else(|| name.strip_suffix(".jsonl.zst"));
    let id = stem
        .filter(|stem| stem.starts_with("rollout-"))
        .and_then(|stem| stem.len().checked_sub(36).and_then(|start| stem.get(start..)));
    id.is_some_and(is_uuid)
}

/// The first record of a rollout.
#[derive(Deserialize)]
struct First {
    #[serde(rename = "type")]
    kind: String,
    payload: Meta,
}

#[derive(Deserialize)]
struct Meta {
    id: String,
    cwd: Option<PathBuf>,
    /// A name such as `cli`, or for a sub-agent a record saying whose it is.
    source: serde_json::Value,
}

/// A record holding a message, of which only a person's prompts are read.
#[derive(Deserialize)]
struct Item {
    #[serde(rename = "type")]
    kind: String,
    payload: Message,
}

#[derive(Deserialize)]
struct Message {
    #[serde(rename = "type")]
    kind: String,
    role: Option<String>,
    #[serde(default)]
    content: Vec<Content>,
}

#[derive(Deserialize)]
struct Content {
    text: Option<String>,
}

/// Reads what Deck needs from a rollout, or `None` when it is not a session
/// a person can resume, or cannot be read.
fn read_rollout(path: &Path) -> Option<Rollout> {
    let mut reader = BufReader::new(records::open(path)?);
    let mut line = Vec::new();
    reader.read_until(b'\n', &mut line).ok()?;
    let first: First = serde_json::from_slice(&line).ok()?;
    let interactive =
        first.payload.source.as_str().is_some_and(|source| INTERACTIVE.contains(&source));
    if first.kind != "session_meta" || !interactive {
        return None;
    }
    let mut prompt = None;
    // Lines run to megabytes, so parse only those that can hold a prompt, and
    // stop at the first one.
    while prompt.is_none() {
        line.clear();
        if reader.read_until(b'\n', &mut line).unwrap_or(0) == 0 {
            break;
        }
        let Ok(text) = std::str::from_utf8(&line) else { continue };
        if !text.contains("\"role\":\"user\"") {
            continue;
        }
        let Ok(item) = serde_json::from_str::<Item>(text) else { continue };
        let message = item.payload;
        if item.kind != "response_item"
            || message.kind != "message"
            || message.role.as_deref() != Some("user")
        {
            continue;
        }
        prompt = message
            .content
            .into_iter()
            .filter_map(|content| content.text)
            .find_map(|text| typed(&text));
    }
    Some(Rollout { id: first.payload.id, folder: first.payload.cwd, prompt })
}

/// The first line of a prompt a person typed. Codex sends its context and
/// instructions as messages from the person too, in tags or under a heading.
fn typed(text: &str) -> Option<String> {
    is_typed(text)
        .then(|| text.lines().map(str::trim).find(|line| !line.is_empty()).map(String::from))?
}

/// Whether a message from the person is one they typed.
pub(crate) fn is_typed(text: &str) -> bool {
    let text = text.trim_start();
    !(text.starts_with('<') || text.starts_with("# AGENTS.md"))
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        time::{Duration, SystemTime},
    };

    use serde_json::{Value, json};

    use super::*;

    const FIRST: &str = "01a1fcb0-7894-7840-8ee2-fbb77112253b";
    const SECOND: &str = "01a2168a-b66b-7a93-9f0c-0994edc8ba9b";
    const AGENT: &str = "01a2167c-bd4a-7d50-ac32-77a78ca5647d";

    fn meta(id: &str, source: &Value) -> Value {
        json!({ "type": "session_meta", "payload": { "id": id, "cwd": "/work", "source": source } })
    }

    fn said(role: &str, text: &str) -> Value {
        json!({ "type": "response_item", "payload": {
            "type": "message", "role": role, "content": [{ "type": "input_text", "text": text }],
        } })
    }

    /// Writes a rollout for `id`, compressed if `zst`, last changed at `modified`.
    fn rollout(home: &Path, id: &str, lines: &[Value], zst: bool, modified: u64) -> Result<()> {
        let day = home.join("sessions/2026/11/26");
        fs::create_dir_all(&day)?;
        let text = lines.iter().map(|line| format!("{line}\n")).collect::<Vec<_>>().concat();
        let name = format!("rollout-2026-11-26T14-28-39-{id}.jsonl");
        let (path, bytes) = if zst {
            (day.join(format!("{name}.zst")), zstd::encode_all(text.as_bytes(), 1)?)
        } else {
            (day.join(name), text.into_bytes())
        };
        fs::write(&path, bytes)?;
        File::options()
            .write(true)
            .open(path)?
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(modified))?;
        Ok(())
    }

    #[test]
    fn lists_sessions_people_can_resume_compressed_or_not() -> Result<()> {
        const EMPTY: &str = "01a20000-0000-7000-8000-000000000000";
        let home = tempfile::tempdir()?;
        let context = said("user", "<environment_context>\n  <cwd>/work</cwd>");
        let rules = said("user", "# AGENTS.md instructions for /work\n\nBe brief.");
        let lines = [
            meta(FIRST, &json!("cli")),
            said("developer", "You are Codex"),
            context,
            rules,
            said("user", "\n  Count the tokens\nfor a month"),
        ];
        rollout(home.path(), FIRST, &lines, true, 100)?;
        let lines = [meta(SECOND, &json!("vscode")), said("user", "Plan the week")];
        rollout(home.path(), SECOND, &lines, false, 200)?;
        rollout(home.path(), EMPTY, &[meta(EMPTY, &json!("cli"))], false, 250)?;
        let guardian = json!({ "subagent": { "other": "guardian" } });
        rollout(home.path(), AGENT, &[meta(AGENT, &guardian), said("user", "Review")], false, 300)?;
        fs::write(home.path().join("sessions/2026/11/26/notes.jsonl"), "")?;

        let mut sessions = Listing::default().sessions(home.path())?;
        sessions.sort_by_key(|session| session.updated);

        let seen: Vec<_> = sessions
            .iter()
            .map(|session| (session.key.id.as_str(), session.title.as_str(), session.updated))
            .collect();
        assert_eq!(seen, [(FIRST, "Count the tokens", 100), (SECOND, "Plan the week", 200)]);
        assert_eq!(sessions[0].key.agent, Agent::Codex);
        assert_eq!(sessions[0].folder.as_deref(), Some(Path::new("/work")));
        Ok(())
    }

    #[test]
    fn a_name_in_the_index_titles_a_session_and_renaming_adds_one() -> Result<()> {
        let home = tempfile::tempdir()?;
        rollout(
            home.path(),
            FIRST,
            &[meta(FIRST, &json!("cli")), said("user", "Prompt")],
            false,
            100,
        )?;
        let index = home.path().join(INDEX);
        let named =
            json!({ "id": FIRST, "thread_name": "Named", "updated_at": "2026-11-26T06:13:23Z" });
        fs::write(&index, format!("{named}"))?;
        let mut listing = Listing::default();
        assert_eq!(listing.sessions(home.path())?[0].title, "Named");

        assert_eq!(listing.rename(home.path(), FIRST, "  Deck\n rename ")?, "Deck rename");

        let sessions = listing.sessions(home.path())?;
        assert_eq!((sessions[0].title.as_str(), sessions[0].updated), ("Deck rename", 100));
        let text = fs::read_to_string(&index)?;
        assert!(text.ends_with('\n') && text.lines().count() == 2);
        let last: Value = serde_json::from_str(text.lines().last().context("line")?)?;
        assert!(last["updated_at"].as_str().is_some_and(|time| time.ends_with('Z')));
        assert!(listing.rename(home.path(), FIRST, " ").is_err());
        Ok(())
    }

    #[test]
    fn opening_resumes_and_starting_lets_codex_choose_the_id() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let key = SessionKey { agent: Agent::Codex, id: FIRST.into() };
        let session = Session {
            key,
            title: "Any".into(),
            folder: Some(folder.path().into()),
            updated: 0,
            host: None,
            acp: None,
        };

        let launch = Codex.open(&session)?;

        assert_eq!(
            (launch.program.as_str(), launch.args.as_slice()),
            ("codex", ["resume", FIRST, "--approve-for-me"].map(String::from).as_slice())
        );
        assert_eq!(launch.folder, folder.path());
        // A session Deck opens runs in Auto mode, which Codex calls Approve for me.
        assert_eq!(Codex.start("", folder.path(), None)?.args, ["--approve-for-me"]);
        assert!(Codex.start("", &folder.path().join("gone"), None).is_err());
        Ok(())
    }

    #[test]
    fn the_thread_codex_runs_is_the_last_its_log_names_for_its_process() -> Result<()> {
        let home = tempfile::tempdir()?;
        let logs = rusqlite::Connection::open(home.path().join("logs_2.sqlite"))?;
        logs.execute_batch(
            "CREATE TABLE logs (id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, thread_id TEXT, process_uuid TEXT);
             INSERT INTO logs (ts, thread_id, process_uuid) VALUES
               (1, 'old', 'pid:77:a'), (2, NULL, 'pid:77:a'), (3, 'resumed', 'pid:77:a'), (4, 'other', 'pid:78:b');",
        )?;
        // Its own program runs under `node`, which logs nothing.
        assert_eq!(Codex.running(home.path(), &[76, 77]).as_deref(), Some("resumed"));
        assert_eq!(Codex.running(home.path(), &[76]), None);
        Ok(())
    }
}

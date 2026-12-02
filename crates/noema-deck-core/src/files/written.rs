//! The files a session's agent wrote, as its own records tell of them.
//!
//! | Agent | Writes recorded as |
//! | --- | --- |
//! | Claude Code | `tool_use` blocks named `Edit`, `MultiEdit`, `Write` or `NotebookEdit`, with the file's path in their input |
//! | Codex | `FileChange` items keyed by path, and the `*** Update File:` headers of patches it applied through a tool |
//! | Antigravity | Steps calling `write_file`, `edit_file` or the editor's file tools, with the path in their arguments |
//!
//! What a shell command wrote, such as a `sed -i`, leaves no such record and
//! is not found.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use anyhow::Result;
use serde_json::Value;

use crate::{
    agent::{Agent, codex},
    records::{Kept, lines},
    session::SessionKey,
};

/// The tools that write a file, by name, and the keys their input names it by.
pub(crate) const CLAUDE_TOOLS: [&str; 4] = ["Edit", "MultiEdit", "Write", "NotebookEdit"];
pub(crate) const CLAUDE_KEYS: [&str; 2] = ["file_path", "notebook_path"];
pub(crate) const ANTIGRAVITY_TOOLS: [&str; 6] = [
    "write_file",
    "edit_file",
    "write_to_file",
    "replace_file_content",
    "multi_replace_file_content",
    "create_file",
];
pub(crate) const ANTIGRAVITY_KEYS: [&str; 5] =
    ["Path", "TargetFile", "AbsolutePath", "FilePath", "path"];
/// The headers of a patch that name a file it writes.
const PATCH_HEADERS: [&str; 4] =
    ["*** Add File: ", "*** Update File: ", "*** Delete File: ", "*** Move to: "];

/// The files each session's records say its agent wrote, as last read, so
/// moving between sessions reads nothing again. A record is read again only
/// when it changes.
#[derive(Default)]
pub(crate) struct Written {
    read: HashMap<SessionKey, Kept<Vec<PathBuf>>>,
}

impl Written {
    /// The files written in `records`, the session's records. A path given
    /// from where the agent worked is taken from `folder`.
    pub(crate) fn files(
        &mut self,
        session: &SessionKey,
        records: &[PathBuf],
        folder: Option<&Path>,
    ) -> Result<Vec<PathBuf>> {
        let listed: Vec<_> = records.iter().map(|path| (session.agent, path.clone())).collect();
        let kept = self.read.entry(session.clone()).or_default();
        kept.refresh(&listed, read)?;
        let mut found: Vec<PathBuf> = records
            .iter()
            .filter_map(|record| kept.get(record))
            .flatten()
            .map(|path| match folder {
                Some(folder) if path.is_relative() => folder.join(path),
                _ => path.clone(),
            })
            .collect();
        found.sort();
        found.dedup();
        Ok(found)
    }
}

/// The files one record says were written, as the record names them.
fn read(agent: Agent, path: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut take = |line: &str| {
        let Ok(record) = serde_json::from_str::<Value>(line) else { return };
        match agent {
            Agent::Claude => claude(&record, &mut found),
            Agent::Codex => codex(&record, &mut found),
            Agent::Antigravity => {
                calls(&record, &ANTIGRAVITY_TOOLS, "args", &ANTIGRAVITY_KEYS, &mut found);
            }
            Agent::Acp => {}
        }
    };
    // Only lines naming a tool that writes are parsed: a session's record
    // grows while its agent works, and is read again each time it does.
    let quoted =
        |tools: &[&str]| tools.iter().map(|tool| format!("\"{tool}\"")).collect::<Vec<_>>();
    let (source, marks): (Option<Box<dyn std::io::Read>>, Vec<String>) = match agent {
        Agent::Claude => (open(path), quoted(&CLAUDE_TOOLS)),
        Agent::Codex => {
            (codex::open_rollout(path), vec!["FileChange".into(), "apply_patch".into()])
        }
        Agent::Antigravity => (open(path), quoted(&ANTIGRAVITY_TOOLS)),
        // An agent named in Settings keeps no record Deck reads.
        Agent::Acp => (None, Vec::new()),
    };
    if let Some(source) = source {
        lines(source, usize::MAX, &marks.iter().map(String::as_str).collect::<Vec<_>>(), &mut take);
    }
    found
}

fn open(path: &Path) -> Option<Box<dyn std::io::Read>> {
    Some(Box::new(std::fs::File::open(path).ok()?))
}

/// The files written by Claude Code's tools in one record.
fn claude(record: &Value, found: &mut Vec<PathBuf>) {
    let Some(blocks) = record.pointer("/message/content").and_then(Value::as_array) else { return };
    for block in blocks.iter().filter(|block| block["type"] == "tool_use") {
        calls(block, &CLAUDE_TOOLS, "input", &CLAUDE_KEYS, found);
    }
}

/// The files written in one Codex record: the paths of a `FileChange` item,
/// or the headers of a patch applied through a tool.
fn codex(record: &Value, found: &mut Vec<PathBuf>) {
    let payload = &record["payload"];
    if payload["item"]["type"] == "FileChange" {
        if let Some(changes) = payload["item"]["changes"].as_object() {
            found.extend(changes.keys().map(PathBuf::from));
        }
        return;
    }
    for field in ["input", "arguments"] {
        if let Some(text) = payload[field].as_str() {
            found.extend(patched(text));
        }
    }
}

/// Paths named by a call to one of `tools` anywhere in `value`, under one of
/// `keys` of its `field`.
fn calls(value: &Value, tools: &[&str], field: &str, keys: &[&str], found: &mut Vec<PathBuf>) {
    match value {
        Value::Object(object) => {
            let named = object
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| tools.contains(&name));
            let input = object.get(field).and_then(Value::as_object).filter(|_| named);
            if let Some(path) =
                input.and_then(|input| keys.iter().find_map(|key| input.get(*key)?.as_str()))
            {
                found.push(PathBuf::from(path));
            }
            for value in object.values() {
                calls(value, tools, field, keys, found);
            }
        }
        Value::Array(items) => {
            for value in items {
                calls(value, tools, field, keys, found);
            }
        }
        _ => {}
    }
}

/// The files a patch's headers name. The patch may sit in code that applies
/// it, where its line breaks are written `\n`.
fn patched(text: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for header in PATCH_HEADERS {
        for (at, _) in text.match_indices(header) {
            let rest = &text[at + header.len()..];
            let end = ["\n", "\\n", "\""]
                .iter()
                .filter_map(|mark| rest.find(mark))
                .min()
                .unwrap_or(rest.len());
            let path = rest[..end].trim();
            if !path.is_empty() {
                found.push(PathBuf::from(path));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn each_agents_records_name_the_files_it_wrote() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let base = folder.path();
        let claude = base.join("claude.jsonl");
        fs::write(
            &claude,
            concat!(
                r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"/repo/a.rs","old_string":"x"}},{"type":"tool_use","name":"Read","input":{"file_path":"/repo/b.rs"}}]}}"#,
                "\n",
                r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Write","input":{"file_path":"/repo/c.md"}}]}}"#,
                "\n",
            ),
        )?;
        let codex = base.join("codex.jsonl");
        fs::write(
            &codex,
            concat!(
                r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"FileChange","changes":{"/repo/d.rs":{"type":"update"}}}}}"#,
                "\n",
                r#"{"type":"response_item","payload":{"type":"custom_tool_call","name":"exec","input":"await tools.apply_patch(\"*** Begin Patch\\n*** Update File: src/e.rs\\n@@\\n*** End Patch\")"}}"#,
                "\n",
                r#"{"type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","input":"*** Begin Patch\n*** Add File: /repo/f.md\n+hi\n*** End Patch"}}"#,
                "\n",
            ),
        )?;
        let antigravity = base.join("transcript_full.jsonl");
        fs::write(
            &antigravity,
            concat!(
                r#"{"steps":[{"name":"write_file","args":{"Path":"/repo/g.md","ArtifactMetadata":{}}},{"name":"read_file","args":{"Path":"/repo/h.md"}}]}"#,
                "\n"
            ),
        )?;

        let mut written = Written::default();
        let mut files = |agent, records: &[PathBuf], folder| -> Result<Vec<String>> {
            let session = SessionKey { agent, id: "a".into() };
            let found = written.files(&session, records, folder)?;
            Ok(found.iter().map(|path| path.display().to_string()).collect())
        };
        assert_eq!(files(Agent::Claude, &[claude], None)?, ["/repo/a.rs", "/repo/c.md"]);
        assert_eq!(
            files(Agent::Codex, &[codex], Some(Path::new("/repo")))?,
            ["/repo/d.rs", "/repo/f.md", "/repo/src/e.rs"]
        );
        assert_eq!(files(Agent::Antigravity, &[antigravity], None)?, ["/repo/g.md"]);
        Ok(())
    }
}

//! The files a session's agent wrote, as its own records tell of them. Each
//! agent finds them in its records through its [`Chat`](crate::chat::Chat).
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
    agent::records::{self, Kept, lines},
    model::SessionKey,
};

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
        kept.refresh(&listed, |agent, path| agent.behaviour().written(path))?;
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

/// The files `take` finds written in the lines of `record` that hold one of
/// `marks`. Only those lines are parsed: a session's record grows while its
/// agent works, and is read again each time it does.
pub(crate) fn read(
    record: &Path,
    marks: &[String],
    take: impl Fn(&Value, &mut Vec<PathBuf>),
) -> Vec<PathBuf> {
    let marks: Vec<_> = marks.iter().map(String::as_str).collect();
    let mut found = Vec::new();
    if let Some(source) = records::open(record) {
        lines(source, usize::MAX, &marks, |line| {
            if let Ok(record) = serde_json::from_str::<Value>(line) {
                take(&record, &mut found);
            }
        });
    }
    found
}

/// `tools`' names quoted, as a record names a tool it calls.
pub(crate) fn quoted(tools: &[&str]) -> Vec<String> {
    tools.iter().map(|tool| format!("\"{tool}\"")).collect()
}

/// Paths named by a call to one of `tools` anywhere in `value`, under one of
/// `keys` of its `field`.
pub(crate) fn calls(
    value: &Value,
    tools: &[&str],
    field: &str,
    keys: &[&str],
    found: &mut Vec<PathBuf>,
) {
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
pub(crate) fn patched(text: &str) -> Vec<PathBuf> {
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
    use crate::agent::Agent;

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

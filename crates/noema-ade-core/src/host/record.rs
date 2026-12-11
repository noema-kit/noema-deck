//! A Claude Code record on a host, read a stretch at a time through the
//! shared connection, and the title a session there was given.

use std::time::Duration;

use anyhow::{Context, Result, ensure};

use super::{
    Host,
    ssh::{ANSWER, ask, ask_bytes, program, quoted},
};
use crate::{agent::claude, chat};

/// How long a stretch of a record may take to come.
const READ: Duration = Duration::from_secs(30);

/// The title Claude Code keeps on the host for the session `id`: the last
/// name the person gave it there, else the last Claude Code gave. None while
/// it has neither.
pub fn claude_title(host: &Host, id: &str) -> Result<Option<String>> {
    let script =
        for_transcript(id, r#"grep -a -E '"type":"(custom-title|ai-title)"' "$f" | tail -n 20"#)?;
    Ok(claude::title_in(&ask(host, &script, Duration::from_secs(10))?))
}

/// A script that runs `each` for the transcript of Claude Code's session
/// `id` on a host, as `$f`, if there is one.
fn for_transcript(id: &str, each: &str) -> Result<String> {
    // An ID is all that goes into the script, and it is letters, digits and hyphens.
    ensure!(
        id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
        "`{id}` is not a session's ID"
    );
    Ok(format!(
        r#"for f in "${{CLAUDE_CONFIG_DIR:-$HOME/.claude}}"/projects/*/{id}.jsonl; do
  [ -f "$f" ] && {each}
done; true"#
    ))
}

/// Claude Code's record of a session on a host, read a stretch at a time
/// over the host's shared connection, as `tail` and `head` print it there.
pub struct Record {
    ssh: String,
    host: Host,
    path: String,
    len: u64,
}

impl Record {
    /// The record of the session `id` on `host`, as long as it is now, or
    /// none while Claude Code keeps none there.
    pub fn open(host: &Host, id: &str) -> Result<Option<Self>> {
        let script = for_transcript(id, r#"{ wc -c < "$f"; printf '%s\n' "$f"; break; }"#)?;
        let ssh = program();
        let found = String::from_utf8_lossy(&ask_bytes(&ssh, host, &script, ANSWER)?).into_owned();
        let mut lines = found.lines();
        let (Some(len), Some(path)) = (lines.next(), lines.next()) else { return Ok(None) };
        let len = len.trim().parse().context("The host did not say how long the record is")?;
        Ok(Some(Self { ssh, host: host.clone(), path: path.to_owned(), len }))
    }
}

impl chat::Stretches for Record {
    fn end(&self) -> u64 {
        self.len
    }

    fn bytes(&mut self, from: u64, to: u64) -> Result<Vec<u8>> {
        let count = to.saturating_sub(from);
        if count == 0 {
            return Ok(Vec::new());
        }
        let script = format!("tail -c +{} {} | head -c {count}", from + 1, quoted(&self.path));
        ask_bytes(&self.ssh, &self.host, &script, READ)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::{
        agent::Agent,
        host::{
            chatting,
            tests::{lab, stand_in},
        },
    };

    #[test]
    fn a_chat_on_a_host_runs_with_no_terminal_and_its_record_reads_as_one_here() -> Result<()> {
        let dir = TempDir::new()?;
        let ssh = stand_in(dir.path())?;
        let command = claude::chat_on_host(claude::resume_args("abc"));
        assert_eq!(command[..2], ["env", "CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING=true"]);
        let launch = chatting(&lab(), "~/work", &command)?;
        assert!(
            launch.args.iter().any(|arg| arg == "-T") && !launch.args.iter().any(|arg| arg == "-t")
        );
        assert!(
            launch
                .args
                .last()
                .is_some_and(|line| line.contains("stream-json") && line.contains("--resume"))
        );

        // Read a stretch at a time over `ssh`, the record tells what it tells read here.
        let path = dir.path().join("session.jsonl");
        fs::write(&path, include_str!("../../../../scripts/stand-ins/chat/claude-record.jsonl"))?;
        let len = fs::metadata(&path)?.len();
        let mut record = Record { ssh, host: lab(), path: path.display().to_string(), len };
        let there = chat::read_in(Agent::Claude, &mut record, None, None, 0)?;
        let here = chat::read(Agent::Claude, &chat::Source::from(path.as_path()), None, None, 0)?;
        assert!(!there.events.is_empty());
        assert_eq!(there, here);
        let since = chat::read_in(Agent::Claude, &mut record, Some(there.turn), None, len)?;
        assert!(since.events.is_empty() && since.to == len);
        Ok(())
    }
}

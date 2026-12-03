//! Claude Code's usage: every reply in a transcript carries the `usage` the
//! API reported. A reply in several parts is written once per part, and a
//! session resumed in a new transcript copies the replies before it, so a
//! reply counts once by its message ID: its last part, which has the most
//! output, is kept. Sub-agents keep transcripts of their own inside the
//! session's folder, under the session's ID.
//!
//! Claude Code answers `claude -p /usage` itself without a model, keeping
//! the answer in its state file as `cachedUsageUtilization`, which Deck reads.

use std::{
    fs::{self, File},
    path::Path,
};

use serde::Deserialize;
use serde_json::Value;

use super::{Claude, program, state_file};
use crate::{
    agent::Agent,
    records::lines,
    usage::{Limit, Plan, Records, Reply, Tokens, Usage, limits::run, seconds},
};

impl Usage for Claude {
    fn usage(&self, transcript: &Path) -> Records {
        read(transcript)
    }

    /// It answers its `/usage` itself, in a second or two, and keeps the
    /// answer, which [`Usage::kept_limits`] reads.
    fn ask_limits(&self, _: &Path) -> Option<Vec<Limit>> {
        // Settings, tools and servers are left out, so only Claude Code
        // itself answers, and no session is kept.
        let args = [
            "-p",
            "/usage",
            "--output-format",
            "json",
            "--tools",
            "",
            "--strict-mcp-config",
            "--setting-sources",
            "",
            "--no-session-persistence",
        ];
        let quiet = [
            ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", Some("1")),
            ("DISABLE_TELEMETRY", Some("1")),
            ("DISABLE_ERROR_REPORTING", Some("1")),
            ("DISABLE_AUTOUPDATER", Some("1")),
            // With this set, `/usage` would only repeat what it last heard.
            ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", None),
        ];
        let _ = run(&program(), &args, &quiet);
        None
    }

    fn kept_limits(&self) -> Option<Plan> {
        plan(&state_file().ok()?)
    }
}

/// Claude Code's last answer to `/usage`, kept in its state file, if it was
/// for the account signed in now.
fn plan(state: &Path) -> Option<Plan> {
    let state: Value = serde_json::from_slice(&fs::read(state).ok()?).ok()?;
    let cached = &state["cachedUsageUtilization"];
    let account = state["oauthAccount"]["accountUuid"].as_str();
    if cached.is_null() || account.is_some() && cached["accountUuid"].as_str() != account {
        return None;
    }
    let listed = cached["utilization"]["limits"].as_array().into_iter().flatten();
    let limits = listed.filter_map(|item| {
        let name = match item["kind"].as_str()? {
            "session" => "5-hour".into(),
            "weekly_all" => "Weekly · All models".into(),
            "weekly_scoped" => {
                format!("Weekly · {}", item["scope"]["model"]["display_name"].as_str()?)
            }
            _ => return None,
        };
        let resets = item["resets_at"].as_str().and_then(seconds);
        Some(Limit { name, used: item["percent"].as_f64()?, resets })
    });
    let checked = cached["fetchedAtMs"].as_i64().map(|at| at / 1000);
    Some(Plan { agent: Agent::Claude, limits: limits.collect(), checked })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    session_id: Option<String>,
    timestamp: Option<String>,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    stop_reason: Option<String>,
    usage: Option<Counted>,
}

#[derive(Deserialize)]
#[expect(clippy::struct_field_names, reason = "The names Claude Code writes")]
struct Counted {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
}

fn read(path: &Path) -> Records {
    let mut records = Records::default();
    let Ok(file) = File::open(path) else { return records };
    let own = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default().to_owned();
    lines(file, usize::MAX, &["\"usage\""], |text| {
        let Ok(line) = serde_json::from_str::<Line>(text) else { return };
        let Some(message) = line.message.filter(|_| line.kind == "assistant") else { return };
        let (Some(id), Some(usage)) = (message.id, message.usage) else { return };
        let tokens = Tokens {
            input: usage.input_tokens,
            cached: usage.cache_read_input_tokens,
            written: usage.cache_creation_input_tokens,
            output: usage.output_tokens,
            replies: 1,
        };
        let model = message.model.unwrap_or_default();
        if tokens.is_empty() || model.starts_with('<') {
            return;
        }
        records.replies.push(Reply {
            key: id,
            // A finished reply ranks above its parts, then the one with more output.
            rank: u64::from(message.stop_reason.is_some()) << 48 | usage.output_tokens,
            session: line.session_id.unwrap_or_else(|| own.clone()),
            model,
            at: line.timestamp.as_deref().and_then(seconds).unwrap_or(0),
            tokens,
        });
    });
    records
}

#[cfg(test)]
mod tests {
    use std::fs;

    use anyhow::{Context, Result};
    use serde_json::json;

    use super::*;

    #[test]
    fn counts_each_reply_once_by_its_last_part() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("s.jsonl");
        let line = |output: u64, stop: &str| {
            format!(
                r#"{{"type":"assistant","sessionId":"s","timestamp":"2026-11-27T10:00:00Z","message":{{"id":"m","model":"claude-opus-5-5","stop_reason":{stop},"usage":{{"input_tokens":3,"cache_read_input_tokens":100,"cache_creation_input_tokens":20,"output_tokens":{output}}}}}}}"#
            )
        };
        let synthetic = r#"{"type":"assistant","message":{"id":"x","model":"<synthetic>","usage":{"input_tokens":0,"output_tokens":0}}}"#;
        fs::write(&path, [line(1, "null"), line(40, "\"end_turn\""), synthetic.into()].join("\n"))?;
        let mut replies = read(&path).replies;
        replies.sort_by_key(|reply| reply.rank);
        let last = replies.last().expect("a reply");
        assert_eq!(replies.len(), 2, "both parts are kept until every file is read");
        assert_eq!((last.key.as_str(), last.session.as_str()), ("m", "s"));
        assert_eq!(
            last.tokens,
            Tokens { input: 3, cached: 100, written: 20, output: 40, replies: 1 }
        );
        Ok(())
    }

    #[test]
    fn its_own_answer_counts_for_the_account_signed_in() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let state = dir.path().join(".claude.json");
        let cache = |account: &str| {
            json!({
                "oauthAccount": { "accountUuid": "a" },
                "cachedUsageUtilization": {
                    "accountUuid": account,
                    "fetchedAtMs": 1_800_000_000_000_i64,
                    "utilization": { "limits": [
                        { "kind": "session", "percent": 8, "resets_at": "2026-11-27T20:10:00+00:00" },
                        { "kind": "weekly_scoped", "percent": 39, "resets_at": null,
                          "scope": { "model": { "display_name": "Fable" } } },
                    ] },
                },
            })
        };
        fs::write(&state, cache("a").to_string())?;
        let kept = plan(&state).context("plan")?;
        let names: Vec<_> =
            kept.limits.iter().map(|limit| (limit.name.as_str(), limit.used)).collect();
        assert_eq!(names, [("5-hour", 8.0), ("Weekly · Fable", 39.0)]);
        assert_eq!(kept.checked, Some(1_800_000_000));
        fs::write(&state, cache("someone else").to_string())?;
        assert!(plan(&state).is_none());
        Ok(())
    }
}

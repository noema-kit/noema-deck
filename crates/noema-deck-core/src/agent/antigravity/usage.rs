//! Antigravity's usage: each conversation's transcript, at
//! `brain/<id>/.system_generated/logs/transcript_full.jsonl`, holds a step
//! per line, and a finished `PLANNER_RESPONSE` step carries the tokens of its
//! reply. A step may name its model; otherwise it runs the model last chosen,
//! which the transcript records as a change to `Model Selection`. The CLI and
//! the editor, which keeps its folder beside the CLI's, are both read.
//!
//! Antigravity counts input apart from cached input.
//!
//! `agy --print /usage --output-format json` answers how much of the plan is
//! used without a model; Deck keeps the answer, which `agy` does not.

use std::{fs::File, path::Path};

use serde::Deserialize;
use serde_json::Value;

use super::{Antigravity, program};
use crate::{
    agent::records::lines,
    usage::{Limit, Records, Reply, Tokens, Usage, limits::run, seconds},
};

impl Usage for Antigravity {
    fn usage(&self, transcript: &Path) -> Records {
        read(transcript)
    }

    /// It answers its `/usage` in about five seconds. A machine where `agy`
    /// never ran has nothing to ask.
    fn ask_limits(&self, home: &Path) -> Option<Vec<Limit>> {
        if !home.exists() {
            return None;
        }
        let answer = run(&program(), &["--print", "/usage", "--output-format", "json"], &[])?;
        limits(&answer)
    }
}

/// The limits in `agy`'s answer to `/usage`: for each group of models, the
/// five-hour window, then the weekly one.
fn limits(answer: &[u8]) -> Option<Vec<Limit>> {
    let answer: Value = serde_json::from_slice(answer).ok()?;
    if answer["status"].as_str() != Some("SUCCESS") {
        return None;
    }
    let mut limits = Vec::new();
    for group in answer["command"]["data"]["groups"].as_array()? {
        let name = group["name"].as_str().unwrap_or("Models");
        let name = name.trim_end_matches(" Models").trim_end_matches(" models");
        let mut buckets: Vec<_> = group["buckets"].as_array().into_iter().flatten().collect();
        buckets.sort_by_key(|bucket| bucket["window"].as_str() != Some("5h"));
        for bucket in buckets {
            let Some(left) = bucket["remaining_fraction"].as_f64() else { continue };
            let window = match bucket["window"].as_str() {
                Some("5h") => "5-hour",
                Some("weekly") => "Weekly",
                Some(other) => other,
                None => continue,
            };
            // A window that has not started gives the first moment there is.
            let resets = bucket["reset_time"].as_str().and_then(seconds).filter(|at| *at > 0);
            limits.push(Limit {
                name: format!("{window} · {name}"),
                used: (1.0 - left).clamp(0.0, 1.0) * 100.0,
                resets,
            });
        }
    }
    Some(limits)
}

#[derive(Deserialize)]
#[expect(clippy::struct_field_names, reason = "The names Antigravity writes")]
struct Step {
    step_index: Option<u64>,
    #[serde(rename = "type")]
    kind: Option<String>,
    status: Option<String>,
    created_at: Option<String>,
    content: Option<String>,
    model: Option<String>,
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    cache_read_tokens: u64,
    #[serde(default)]
    cache_write_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
}

fn read(path: &Path) -> Records {
    let mut records = Records::default();
    // The conversation's folder, three up from the transcript, is its ID.
    let session = path.ancestors().nth(3).and_then(Path::file_name).and_then(|name| name.to_str());
    let (Some(session), Ok(file)) = (session, File::open(path)) else { return records };
    let mut chosen = String::from("unknown");
    lines(file, usize::MAX, &["\"PLANNER_RESPONSE\"", "Model Selection"], |text| {
        let Ok(step) = serde_json::from_str::<Step>(text) else { return };
        if let Some(model) = step.content.as_deref().and_then(model_chosen) {
            chosen = model;
        }
        let done = step.kind.as_deref() == Some("PLANNER_RESPONSE")
            && step.status.as_deref() == Some("DONE");
        let tokens = Tokens {
            input: step.input_tokens,
            cached: step.cache_read_tokens,
            written: step.cache_write_tokens,
            output: step.output_tokens,
            replies: 1,
        };
        let Some(index) = step.step_index.filter(|_| done && !tokens.is_empty()) else { return };
        records.replies.push(Reply {
            key: format!("{session}/{index}"),
            rank: 0,
            session: session.into(),
            model: step.model.filter(|model| !model.is_empty()).unwrap_or_else(|| chosen.clone()),
            at: step.created_at.as_deref().and_then(seconds).unwrap_or(0),
            tokens,
        });
    });
    records
}

/// The model a note such as "changed setting `Model Selection` from None to
/// Gemini 4 Neon (High). …" chose. A model's name holds dots of its own, so
/// only a dot and a space end it.
fn model_chosen(content: &str) -> Option<String> {
    let rest = &content[content.find("Model Selection")?..];
    let rest = &rest[rest.find(" to ")? + 4..];
    let end = rest.find(". ").or_else(|| rest.find('\n')).unwrap_or(rest.len());
    let model = rest[..end].trim().trim_end_matches('.');
    (!model.is_empty() && !model.eq_ignore_ascii_case("none")).then(|| model.to_owned())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use anyhow::Result;
    use serde_json::json;

    use super::*;
    use crate::agent::antigravity::{TRANSCRIPT, transcripts};

    #[test]
    fn counts_finished_replies_with_the_model_chosen() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let logs = dir.path().join("brain/c1").join(TRANSCRIPT);
        fs::create_dir_all(logs.parent().expect("a folder"))?;
        let lines = [
            r#"{"step_index":0,"type":"USER_INPUT","status":"DONE","content":"The user changed setting `Model Selection` from None to Gemini 4.5 Neon (High). No need"}"#,
            r#"{"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-11-27T13:43:10Z","input_tokens":100,"cache_read_tokens":50,"output_tokens":7}"#,
            r#"{"step_index":2,"type":"PLANNER_RESPONSE","status":"RUNNING","input_tokens":9}"#,
            r#"{"step_index":3,"type":"PLANNER_RESPONSE","status":"DONE","model":"gemini-4-argon","output_tokens":3}"#,
        ];
        fs::write(&logs, lines.join("\n"))?;
        assert_eq!(transcripts(dir.path())?, std::slice::from_ref(&logs));
        let replies: Vec<_> = read(&logs)
            .replies
            .into_iter()
            .map(|reply| (reply.key, reply.model, reply.tokens.input))
            .collect();
        assert_eq!(
            replies,
            [
                ("c1/1".into(), "Gemini 4.5 Neon (High)".into(), 100),
                ("c1/3".into(), "gemini-4-argon".into(), 0)
            ]
        );
        Ok(())
    }

    #[test]
    fn each_group_has_five_hours_then_a_week() {
        let answer = json!({ "status": "SUCCESS", "command": { "data": { "groups": [{
            "name": "Gemini Models",
            "buckets": [
                { "window": "weekly", "remaining_fraction": 0.75, "reset_time": "2026-12-04T13:43:11Z" },
                { "window": "5h", "remaining_fraction": 1, "reset_time": "1970-01-01T00:00:00Z" },
            ],
        }] } } });
        let limits = limits(answer.to_string().as_bytes()).expect("limits");
        let limits: Vec<_> = limits
            .iter()
            .map(|limit| (limit.name.as_str(), limit.used, limit.resets.is_some()))
            .collect();
        assert_eq!(limits, [("5-hour · Gemini", 0.0, false), ("Weekly · Gemini", 25.0, true)]);
        assert!(super::limits(br#"{"status":"ERROR"}"#).is_none());
    }
}

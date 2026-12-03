//! The tokens the agents used, read from the records each keeps of its
//! sessions.
//!
//! Every agent writes down how many tokens each reply of a model took. Deck
//! reads those records where the agent left them, remembers each file as last
//! read, and adds the replies up by day, model and session. It stores nothing
//! of its own. [`limits`] says how much of each agent's plan is used. Each
//! agent reads its records through its `Usage`, in its own `usage.rs`.
//!
//! | Agent | Reads |
//! | --- | --- |
//! | Claude Code | `usage` of each reply in the transcripts, sub-agents' included |
//! | Codex | `token_count` events in the rollouts, archived ones included |
//! | Antigravity | Token counts of each `PLANNER_RESPONSE` in `brain/<id>/…/transcript_full.jsonl` |

pub mod limits;

pub use self::limits::{Asker, Limit, LimitsRequest, Plan};

use std::{
    collections::{BTreeMap, HashMap},
    ops::AddAssign,
    path::{Path, PathBuf},
};

use anyhow::Result;
use chrono::{DateTime, Local, NaiveDate, TimeZone};
use serde::Serialize;

use crate::{
    agent::{
        Agent, Homes,
        records::{self, Kept},
    },
    model::SessionKey,
};

/// Counts of tokens, and of the replies that took them. `input` is what the
/// model read afresh; `cached` it read from the prompt cache, and `written`
/// went into that cache.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Tokens {
    pub input: u64,
    pub cached: u64,
    pub written: u64,
    pub output: u64,
    pub replies: u64,
}

impl Tokens {
    /// Every token, of whatever kind.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.input + self.cached + self.written + self.output
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.total() == 0
    }
}

impl AddAssign for Tokens {
    fn add_assign(&mut self, other: Self) {
        self.input += other.input;
        self.cached += other.cached;
        self.written += other.written;
        self.output += other.output;
        self.replies += other.replies;
    }
}

/// What the interface draws: every reply, added up two ways.
#[derive(Debug, Default, Serialize)]
pub struct Report {
    /// Tokens by day, agent and model, oldest first.
    pub days: Vec<DayUse>,
    /// Tokens by session and day.
    pub sessions: Vec<SessionUse>,
}

#[derive(Debug, Serialize)]
pub struct DayUse {
    /// The local date, as `2026-11-28`.
    pub day: String,
    pub agent: Agent,
    pub model: String,
    #[serde(flatten)]
    pub tokens: Tokens,
}

#[derive(Debug, Serialize)]
pub struct SessionUse {
    pub day: String,
    #[serde(flatten)]
    pub key: SessionKey,
    #[serde(flatten)]
    pub tokens: Tokens,
}

/// How an agent's records count its tokens, and how much of its plan it
/// has used.
pub(crate) trait Usage {
    /// The replies and windows one of its records tells of.
    fn usage(&self, _record: &Path) -> Records {
        Records::default()
    }
    /// Whether its records also tell how much of its plan is used, in
    /// windows, rather than the agent being asked.
    fn limits_recorded(&self) -> bool {
        false
    }
    /// Asks the agent how much of its plan is used, which it answers itself
    /// in some seconds: the limits, unless it keeps them itself or gave none.
    fn ask_limits(&self, _home: &Path) -> Option<Vec<Limit>> {
        None
    }
    /// The limits the agent kept from when it was last asked, by Deck or by
    /// the person.
    fn kept_limits(&self) -> Option<Plan> {
        None
    }
}

/// One window of an agent's allowance, as a record gave it.
#[derive(Debug)]
pub(crate) struct Window {
    /// The window's length.
    pub minutes: u64,
    /// The share used, in percent.
    pub used: f64,
    /// When the window starts again, in Unix seconds.
    pub resets: i64,
    /// When the agent recorded this, in Unix seconds.
    pub seen: i64,
}

/// One reply of a model as an agent recorded it.
#[derive(Debug)]
pub(crate) struct Reply {
    /// Names the reply wherever the agent recorded it, so it counts once.
    pub key: String,
    /// Of two records of one reply, the one ranked higher counts, or the
    /// first read when they rank the same.
    pub rank: u64,
    pub session: String,
    pub model: String,
    /// Unix seconds.
    pub at: i64,
    pub tokens: Tokens,
}

/// What one file says.
#[derive(Default)]
pub(crate) struct Records {
    pub replies: Vec<Reply>,
    pub windows: Vec<Window>,
}

/// Every agent's records, as last read.
#[derive(Default)]
pub struct Ledger {
    /// Every file, in the order read.
    files: Vec<(Agent, PathBuf)>,
    read: Kept<Records>,
}

impl Ledger {
    /// Reads whatever changed since last time and adds up every reply.
    pub fn report(&mut self, homes: &Homes) -> Result<Report> {
        self.read(homes)?;
        let mut kept: HashMap<(Agent, &str), &Reply> = HashMap::new();
        for (agent, records) in self.records() {
            for reply in &records.replies {
                kept.entry((agent, &reply.key))
                    .and_modify(|known| {
                        if reply.rank > known.rank {
                            *known = reply;
                        }
                    })
                    .or_insert(reply);
            }
        }
        Ok(add_up(kept.into_iter().map(|((agent, _), reply)| (agent, reply))))
    }

    /// `agent`'s plan limits, as its records last told them.
    pub fn plan(&mut self, homes: &Homes, agent: Agent) -> Result<Plan> {
        self.read(homes)?;
        let windows = self.records().filter(|(each, _)| *each == agent);
        Ok(limits::recorded(agent, windows.flat_map(|(_, records)| &records.windows)))
    }

    /// Each file's records, in the order read.
    fn records(&self) -> impl Iterator<Item = (Agent, &Records)> {
        self.files.iter().filter_map(|(agent, path)| Some((*agent, self.read.get(path)?)))
    }

    /// Reads the files that changed since last time. Sub-agents' transcripts
    /// lie deeper in Claude Code's folders, and their replies count too.
    fn read(&mut self, homes: &Homes) -> Result<()> {
        let files = records::files(homes, true)?;
        self.read.refresh(&files, |agent, path| agent.behaviour().usage(path))?;
        self.files = files;
        Ok(())
    }
}

/// Adds up `replies` by day.
fn add_up<'a>(replies: impl Iterator<Item = (Agent, &'a Reply)>) -> Report {
    let mut days = BTreeMap::<(Option<NaiveDate>, Agent, &str), Tokens>::new();
    let mut sessions = BTreeMap::<(Option<NaiveDate>, Agent, &str), Tokens>::new();
    // Every offset from UTC in use, and every change of one, falls on a
    // quarter hour, so the moments of a quarter hour share a date, found once.
    let mut dates = HashMap::new();
    for (agent, reply) in replies {
        let day = *dates.entry(reply.at.div_euclid(QUARTER_HOUR)).or_insert_with(|| date(reply.at));
        *days.entry((day, agent, &reply.model)).or_default() += reply.tokens;
        *sessions.entry((day, agent, &reply.session)).or_default() += reply.tokens;
    }
    let text = |day: Option<NaiveDate>| day.map_or_else(String::new, |day| day.to_string());
    let days = days
        .into_iter()
        .map(|((day, agent, model), tokens)| DayUse {
            day: text(day),
            agent,
            model: model.into(),
            tokens,
        })
        .collect();
    let sessions = sessions
        .into_iter()
        .map(|((day, agent, id), tokens)| SessionUse {
            day: text(day),
            key: SessionKey { agent, id: id.into() },
            tokens,
        })
        .collect();
    Report { days, sessions }
}

/// A quarter of an hour, in seconds.
const QUARTER_HOUR: i64 = 15 * 60;

/// The local date of a moment in Unix seconds.
fn date(at: i64) -> Option<NaiveDate> {
    Local.timestamp_opt(at, 0).single().map(|at| at.date_naive())
}

/// A moment written as RFC 3339, in Unix seconds.
pub(crate) fn seconds(at: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(at).ok().map(|at| at.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(key: &str, session: &str, output: u64) -> Reply {
        Reply {
            key: key.into(),
            rank: 0,
            session: session.into(),
            model: "model".into(),
            at: Local.with_ymd_and_hms(2026, 11, 27, 12, 0, 0).unwrap().timestamp(),
            tokens: Tokens { output, replies: 1, ..Tokens::default() },
        }
    }

    #[test]
    fn adds_replies_up_by_day_model_and_session() {
        let (first, second) = (reply("a", "one", 5), reply("b", "two", 7));
        let report = add_up([(Agent::Codex, &first), (Agent::Codex, &second)].into_iter());
        assert_eq!(report.days.len(), 1);
        assert_eq!(report.days[0].day, "2026-11-27");
        assert_eq!(report.days[0].tokens, Tokens { output: 12, replies: 2, ..Tokens::default() });
        let sessions: Vec<_> =
            report.sessions.iter().map(|used| (used.key.id.as_str(), used.tokens.output)).collect();
        assert_eq!(sessions, [("one", 5), ("two", 7)]);
    }
}
